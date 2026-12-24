//! Turso source (Milestone 17): the in-process Rust rewrite of SQLite
//! (`turso` crate, beta; async I/O, MVCC). Same file format and dialect as
//! SQLite, so the lifting mirrors [`crate::sqlite`]:
//!
//! - Ids: `turso:<absolute path>`; nodes derived from `""` (database),
//!   `"table:<name>"`, `"column:<table>.<name>"`.
//! - `Children(database)` → tables and views; `Children(table)` → columns.
//! - `Query::Text` runs read statements only (`Source::classify`, the shared rules in `moonkale_core::source::risk`), capped at
//!   [`ROW_CAP`] rows. `Query::All` → the schema graph.
//! - Opened by extension (`*.turso`): a Turso file *is* a SQLite file, and
//!   `.db`/`.sqlite` keep opening with SQLite.
//! - Read-only for now, like SQLite: writes are the next step.

use moonkale_core::{
    async_trait, Applied, Capabilities, Edge, Node, NodeId, NodeKind, Query, QueryResult, Source,
    SourceDescriptor, SourceError, SourceFamily, SourceId, Table, TextDialect, Transaction, Value,
    Version,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// The most rows one text query returns. The table editor's grid is
/// virtualised, so the cap guards memory and transfer, not drawing.
pub const ROW_CAP: usize = 50_000;
/// The first word of `sql` after leading comments.
fn first_word(sql: &str) -> &str {
    let mut s = sql.trim_start();
    loop {
        if let Some(rest) = s.strip_prefix("--") {
            s = rest
                .split_once('\n')
                .map(|(_, r)| r)
                .unwrap_or("")
                .trim_start();
        } else if let Some(rest) = s.strip_prefix("/*") {
            s = rest
                .split_once("*/")
                .map(|(_, r)| r)
                .unwrap_or("")
                .trim_start();
        } else {
            break;
        }
    }
    let end = s
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(s.len());
    &s[..end]
}

pub struct TursoSource {
    id: SourceId,
    path: PathBuf,
    db: turso::Database,
    known: RwLock<HashMap<NodeId, String>>,
}

fn err(e: impl std::fmt::Display) -> SourceError {
    SourceError::Invalid(e.to_string())
}

impl TursoSource {
    /// Open an existing Turso/SQLite file (never creates one).
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, SourceError> {
        let path = std::fs::canonicalize(path)?;
        if path.to_str().is_none() {
            return Err(SourceError::Invalid(
                "database paths require an unambiguous UTF-8 source identity".into(),
            ));
        }
        let db = turso::Builder::new_local(&path.to_string_lossy())
            .experimental_generated_columns(true)
            .build()
            .await
            .map_err(|e| SourceError::Io(e.to_string()))?;
        let id = SourceId::new(format!("turso:{}", path.display()));
        let mut known = HashMap::new();
        known.insert(NodeId::derive(&id, ""), String::new());
        Ok(Self {
            id,
            path,
            db,
            known: RwLock::new(known),
        })
    }

    pub fn root_id(&self) -> NodeId {
        NodeId::derive(&self.id, "")
    }

    fn node_id(&self, key: &str) -> NodeId {
        let id = NodeId::derive(&self.id, key);
        self.known
            .write()
            .unwrap()
            .entry(id)
            .or_insert_with(|| key.to_string());
        id
    }

    fn key_of(&self, id: NodeId) -> Result<String, SourceError> {
        self.known
            .read()
            .unwrap()
            .get(&id)
            .cloned()
            .ok_or(SourceError::NotFound)
    }

    fn make(&self, key: &str, kind: NodeKind, label: String) -> Node {
        Node {
            props: Default::default(),
            id: self.node_id(key),
            source: self.id.clone(),
            kind,
            label,
            native_key: key.to_string(),
            content: None,
            version: Version::default(),
        }
    }

    fn database_node(&self) -> Node {
        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "database".into());
        self.make("", NodeKind::Database, name)
    }

    /// A connection on which the engine refuses `INSERT`, `UPDATE`, DDL and
    /// `VACUUM`, whatever the text gate made of them (#47). Typed row writes
    /// use an ordinary connection.
    async fn reader(&self) -> Result<turso::Connection, SourceError> {
        let conn = self.db.connect().map_err(err)?;
        conn.pragma_update("query_only", 1).await.map_err(err)?;
        Ok(conn)
    }

    /// Refuse a statement the engine would run in a write transaction.
    /// `query_only` goes by the kind of statement, and `SELECT setval(…)` or
    /// `nextval(…)` writes too. The `turso` crate keeps its
    /// `Statement::is_readonly` private, so this reads the compiled program.
    async fn refuse_writes(&self, sql: &str) -> Result<(), SourceError> {
        if first_word(sql).eq_ignore_ascii_case("EXPLAIN") {
            return Ok(()); // lists the program, does not run it
        }
        // Columns: addr, opcode, p1, p2 (for `Transaction`: 0 none, 1 read), …
        let program = self.rows(&format!("EXPLAIN {sql}"), usize::MAX).await?;
        let writes = program.rows.iter().any(|row| {
            matches!(&row[1], Value::Text(op) if op == "Transaction")
                && !matches!(row[3], Value::Int(0 | 1))
        });
        if writes {
            return Err(SourceError::Unsupported(
                "this statement writes; the source runs only reads".into(),
            ));
        }
        Ok(())
    }

    /// Run a reading statement, at most `cap` rows.
    async fn rows(&self, sql: &str, cap: usize) -> Result<Table, SourceError> {
        let conn = self.reader().await?;
        let mut statement = conn.prepare(sql).await.map_err(err)?;
        let declared: Vec<_> = statement
            .columns()
            .iter()
            .map(|c| c.decl_type().map(str::to_owned))
            .collect();
        let mut rows = statement.query(()).await.map_err(err)?;
        let columns = rows.column_names();
        let n = columns.len();
        let mut out = Vec::new();
        let mut truncated = false;
        while let Some(row) = rows.next().await.map_err(err)? {
            if out.len() >= cap {
                truncated = true;
                break;
            }
            let mut r = Vec::with_capacity(n);
            for (i, declared_type) in declared.iter().enumerate().take(n) {
                r.push(match row.get_value(i).map_err(err)? {
                    turso::Value::Null => Value::Null,
                    turso::Value::Integer(i) => Value::Int(i),
                    turso::Value::Real(f) => Value::Float(f),
                    turso::Value::Text(t) => crate::typed_text(t, declared_type.as_deref()),
                    turso::Value::Blob(b) => Value::Bytes {
                        len: b.len() as u64,
                    },
                });
            }
            out.push(r);
        }
        Ok(Table {
            columns,
            rows: out,
            truncated,
        })
    }

    fn text_at(t: &Table, row: usize, col: usize) -> String {
        match t.rows.get(row).and_then(|r| r.get(col)) {
            Some(Value::Text(s)) => s.clone(),
            _ => String::new(),
        }
    }

    async fn table_names(&self) -> Result<Vec<(String, String)>, SourceError> {
        let t = self
            .rows(
                "SELECT name, type FROM sqlite_schema WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY name",
                100_000,
            )
            .await?;
        Ok((0..t.rows.len())
            .map(|i| (Self::text_at(&t, i, 0), Self::text_at(&t, i, 1)))
            .collect())
    }

    async fn columns(&self, table: &str) -> Result<Vec<(String, String)>, SourceError> {
        let t = self
            .rows(
                &format!("PRAGMA table_info(\"{}\")", table.replace('"', "\"\"")),
                100_000,
            )
            .await?;
        Ok((0..t.rows.len())
            .map(|i| (Self::text_at(&t, i, 1), Self::text_at(&t, i, 2)))
            .collect())
    }

    fn table_node(&self, name: &str, ty: &str) -> Node {
        self.make(
            &format!("table:{name}"),
            NodeKind::Table,
            if ty == "view" {
                format!("{name} (view)")
            } else {
                name.to_string()
            },
        )
    }

    fn column_node(&self, table: &str, col: &str, ty: &str) -> Node {
        self.make(
            &format!("column:{table}.{col}"),
            NodeKind::Column,
            if ty.is_empty() {
                col.to_string()
            } else {
                format!("{col}: {ty}")
            },
        )
    }
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl Source for TursoSource {
    fn id(&self) -> SourceId {
        self.id.clone()
    }

    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor {
            truth: Default::default(),
            id: self.id.clone(),
            display_name: self.database_node().label,
            family: SourceFamily::Sql,
            capabilities: Capabilities {
                table_query: moonkale_core::TableCapabilities::SQL,
                read: true,
                write: true,
                watch: false,
                text_query: Some(TextDialect::Sql),
                extra_text_query: None,
                atomic_text: false,
                atomic_rows: true,
            },
            root: self.root_id(),
        }
    }

    async fn query(&self, query: Query) -> Result<QueryResult, SourceError> {
        match query {
            Query::Coarse { .. } => Err(moonkale_core::SourceError::Unsupported(
                "hierarchy coarsening".into(),
            )),
            Query::Node(id) => {
                let key = self.key_of(id)?;
                let node = if key.is_empty() {
                    self.database_node()
                } else if let Some(t) = key.strip_prefix("table:") {
                    self.make(&key, NodeKind::Table, t.to_string())
                } else if let Some(c) = key.strip_prefix("column:") {
                    self.make(
                        &key,
                        NodeKind::Column,
                        c.rsplit('.').next().unwrap_or(c).to_string(),
                    )
                } else {
                    return Err(SourceError::NotFound);
                };
                Ok(QueryResult::single(node))
            }
            Query::Children(id) | Query::Neighbours { node: id, .. } => {
                let key = self.key_of(id)?;
                let mut res = QueryResult::default();
                if key.is_empty() {
                    for (name, ty) in self.table_names().await? {
                        let t = self.table_node(&name, &ty);
                        res.edges.push(Edge::contains(&self.id, id, t.id));
                        res.nodes.push(t);
                    }
                } else if let Some(table) = key.strip_prefix("table:") {
                    for (col, ty) in self.columns(table).await? {
                        let c = self.column_node(table, &col, &ty);
                        res.edges.push(Edge::contains(&self.id, id, c.id));
                        res.nodes.push(c);
                    }
                }
                Ok(res)
            }
            Query::All { limit, .. } => {
                let db = self.database_node();
                let mut res = QueryResult::single(db.clone());
                for (name, ty) in self.table_names().await? {
                    let t = self.table_node(&name, &ty);
                    res.edges.push(Edge::contains(&self.id, db.id, t.id));
                    for (col, cty) in self.columns(&name).await? {
                        let c = self.column_node(&name, &col, &cty);
                        res.edges.push(Edge::contains(&self.id, t.id, c.id));
                        res.nodes.push(c);
                    }
                    res.nodes.push(t);
                }
                if res.nodes.len() > limit {
                    res.nodes.truncate(limit);
                    res.truncated = true;
                }
                Ok(res)
            }
            Query::Text { dialect, text } => {
                if dialect != "sql" {
                    return Err(SourceError::Unsupported(format!(
                        "dialect {dialect}; this source speaks sql"
                    )));
                }
                match self.classify("sql", &text) {
                    moonkale_core::Risk::Read => {}
                    other => {
                        return Err(SourceError::Unsupported(format!(
                            "{other:?} statements are not allowed on a read-only source"
                        )))
                    }
                }
                // No pragmas at all: `query_only` does not cover them, and
                // their read and assign forms are told apart only by syntax
                // (review 2026-11-10, M-7: `PRAGMA application_id(1234)`
                // wrote the header).
                if first_word(&text).eq_ignore_ascii_case("PRAGMA") {
                    return Err(SourceError::Unsupported(
                        "pragmas are not run as text queries on a Turso source".into(),
                    ));
                }
                // No time bound yet: the `turso` crate keeps its
                // connection's `set_query_timeout` and `interrupt` private,
                // and its step loop does not yield to a tokio timeout.
                self.refuse_writes(&text).await?;
                let table = self.rows(&text, ROW_CAP).await?;
                let truncated = table.truncated;
                Ok(QueryResult {
                    table: Some(table),
                    truncated,
                    ..Default::default()
                })
            }
        }
    }

    async fn fetch_text(&self, _node: NodeId) -> Result<(String, Version), SourceError> {
        Err(SourceError::Unsupported(
            "database nodes have no text; open the table".into(),
        ))
    }

    /// Changes on disk (PLT-09): the file and its log, see `crate::stamp`.
    async fn changes_since(
        &self,
        since: u64,
    ) -> Result<Option<moonkale_core::Changes>, SourceError> {
        let files = crate::stamp::with_suffixes(&self.path, &["-wal"]);
        Ok(Some(crate::stamp::changes(&files, since)))
    }

    async fn read_rows(
        &self,
        table: String,
        limit: usize,
    ) -> Result<moonkale_core::RowPage, SourceError> {
        self.query_rows(
            table,
            moonkale_core::TableQuery {
                limit: limit.clamp(1, 1000),
                ..Default::default()
            },
        )
        .await
    }

    async fn query_rows(
        &self,
        table: String,
        query: moonkale_core::TableQuery,
    ) -> Result<moonkale_core::RowPage, SourceError> {
        crate::rows::query(&mut RowDb(self.db.connect().map_err(err)?), table, query).await
    }
    async fn aggregate_rows(
        &self,
        table: String,
        agg: moonkale_core::TableAggregate,
    ) -> Result<moonkale_core::TableAggregateResult, SourceError> {
        crate::rows::aggregate(&mut RowDb(self.db.connect().map_err(err)?), table, agg).await
    }
    async fn preview_rows(&self, batch: moonkale_core::RowBatch) -> Result<(), SourceError> {
        crate::rows::batch(&mut RowDb(self.db.connect().map_err(err)?), batch, true)
            .await
            .map(|_| ())
    }
    async fn apply_rows(
        &self,
        batch: moonkale_core::RowBatch,
    ) -> Result<Vec<Option<moonkale_core::RowSnapshot>>, SourceError> {
        crate::rows::batch(&mut RowDb(self.db.connect().map_err(err)?), batch, false).await
    }

    async fn apply(&self, _tx: Transaction) -> Result<Applied, SourceError> {
        Err(SourceError::Unsupported(
            "SQL writes require typed row operations".into(),
        ))
    }
}

struct RowDb(turso::Connection);

fn bind_row_value(v: Value) -> Result<turso::Value, SourceError> {
    use turso::Value as D;
    Ok(match v {
        Value::Null => D::Null,
        Value::Int(n) => D::Integer(n),
        Value::Float(n) if n.is_finite() => D::Real(n),
        Value::Bool(b) => D::Integer(i64::from(b)),
        Value::Text(s) => D::Text(s),
        Value::DateTime(d) => D::Text(d.source_text().ok_or_else(|| {
            SourceError::Unsupported("date offset cannot be represented losslessly".into())
        })?),
        _ => {
            return Err(SourceError::Unsupported(
                "this cell type cannot be written".into(),
            ))
        }
    })
}

#[async_trait]
impl crate::rows::Db for RowDb {
    async fn query(
        &mut self,
        sql: &str,
        params: Vec<Value>,
    ) -> Result<Vec<Vec<Value>>, SourceError> {
        let params = params
            .into_iter()
            .map(bind_row_value)
            .collect::<Result<Vec<_>, _>>()?;
        let mut statement = self.0.prepare(sql).await.map_err(err)?;
        let declared: Vec<_> = statement
            .columns()
            .iter()
            .map(|c| c.decl_type().map(str::to_owned))
            .collect();
        let mut rows = statement.query(params).await.map_err(err)?;
        let n = rows.column_names().len();
        let mut out = Vec::new();
        let mut bytes = 0usize;
        while let Some(row) = rows.next().await.map_err(err)? {
            if out.len() > 4096 {
                return Err(err("row/catalog budget exceeded"));
            }
            let mut values = Vec::new();
            for (i, declared_type) in declared.iter().enumerate().take(n) {
                let value = match row.get_value(i).map_err(err)? {
                    turso::Value::Null => Value::Null,
                    turso::Value::Integer(n) => Value::Int(n),
                    turso::Value::Real(n) if n.is_finite() => Value::Float(n),
                    turso::Value::Text(s) => crate::typed_text(s, declared_type.as_deref()),
                    _ => {
                        return Err(SourceError::Unsupported(
                            "lossless row versions for this cell type are unavailable".into(),
                        ))
                    }
                };
                crate::rows::budget(&mut bytes, &value)?;
                values.push(value);
            }
            out.push(values);
        }
        Ok(out)
    }
    async fn execute(&mut self, sql: &str, params: Vec<Value>) -> Result<(), SourceError> {
        let params = params
            .into_iter()
            .map(bind_row_value)
            .collect::<Result<Vec<_>, _>>()?;
        self.0.execute(sql, params).await.map_err(err)?;
        Ok(())
    }
    async fn schema(&mut self, table: &str) -> Result<crate::rows::Schema, SourceError> {
        crate::rows::sqlite_schema(self, table).await
    }
}

#[cfg(test)]
mod typed_tests {
    use super::*;
    #[tokio::test]
    async fn declared_dates_are_typed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dates.sqlite");
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch("CREATE TABLE dates(d DATETIME); INSERT INTO dates VALUES('2026-10-23');")
            .unwrap();
        drop(c);
        let source = TursoSource::open(&path).await.unwrap();
        let table = source.rows("SELECT * FROM dates", 10).await.unwrap();
        assert!(matches!(&table.rows[0][0], Value::DateTime(_)));
    }
}

#[cfg(test)]
mod review_2026_11_10 {
    use super::*;

    async fn text(src: &TursoSource, sql: &str) -> Result<QueryResult, SourceError> {
        src.query(Query::Text {
            dialect: "sql".into(),
            text: sql.into(),
        })
        .await
    }

    #[tokio::test]
    async fn pragmas_do_not_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE t(a INTEGER); INSERT INTO t VALUES (1);")
            .unwrap();
        let src = TursoSource::open(&path).await.unwrap();
        for sql in [
            "PRAGMA application_id(1234)",
            "/* x */ pragma application_id = 1234",
            "PRAGMA application_id",
        ] {
            assert!(text(&src, sql).await.is_err(), "{sql}");
        }
        let id: i64 = rusqlite::Connection::open(&path)
            .unwrap()
            .query_row("PRAGMA application_id", [], |r| r.get(0))
            .unwrap();
        assert_eq!(id, 0);
        let ok = text(&src, "SELECT count(*) FROM t").await.unwrap();
        assert_eq!(ok.table.unwrap().rows[0][0], Value::Int(1));
    }
}

/// Issue #47: writes hidden from the text gate, and the engine's own refusal
/// for whatever the gate misses.
#[cfg(test)]
mod read_only {
    use super::*;

    async fn fixture() -> (tempfile::TempDir, TursoSource) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.turso");
        let db = turso::Builder::new_local(&path.to_string_lossy())
            .build()
            .await
            .unwrap();
        let c = db.connect().unwrap();
        for sql in [
            "CREATE TABLE t(a INTEGER)",
            "INSERT INTO t VALUES (1)",
            "CREATE SEQUENCE s",
        ] {
            c.execute(sql, ()).await.unwrap();
        }
        drop((c, db));
        let src = TursoSource::open(&path).await.unwrap();
        (dir, src)
    }

    async fn text(src: &TursoSource, sql: &str) -> Result<QueryResult, SourceError> {
        src.query(Query::Text {
            dialect: "sql".into(),
            text: sql.into(),
        })
        .await
    }

    async fn contents(src: &TursoSource) -> Vec<Vec<Value>> {
        let t = text(src, "SELECT a FROM t").await.unwrap();
        t.table.unwrap().rows
    }

    #[tokio::test]
    async fn writes_behind_comments_are_refused() {
        let (_dir, src) = fixture().await;
        for sql in [
            "WITH z AS (SELECT 1) INSERT INTO t VALUES (2)",
            "WITH z AS (SELECT 1) /* ' */ INSERT INTO t VALUES (3) /* ' */",
            "WITH z AS (SELECT 1) /* ' */ DELETE FROM t WHERE a=1 /* ' */",
            "WITH z AS (SELECT 1) -- '\n INSERT INTO t VALUES (3) -- '",
        ] {
            let refused = text(&src, sql).await;
            assert!(
                matches!(refused, Err(SourceError::Unsupported(_))),
                "{sql}: {refused:?}"
            );
        }
        assert_eq!(contents(&src).await, [[Value::Int(1)]]);
        let read = text(&src, "/* ' */ SELECT a FROM t -- it's fine").await;
        assert_eq!(read.unwrap().table.unwrap().rows, [[Value::Int(1)]]);
    }

    /// Past the gate: straight to the connection text queries run on.
    #[tokio::test]
    async fn the_engine_refuses_writes_too() {
        let (_dir, src) = fixture().await;
        for sql in [
            "INSERT INTO t VALUES (2)",
            "WITH z AS (SELECT 1) INSERT INTO t VALUES (2)",
            "UPDATE t SET a = 2",
            "DELETE FROM t",
            "DROP TABLE t",
            "CREATE TABLE u(a)",
            "CREATE INDEX i ON t(a)",
            "ALTER TABLE t ADD COLUMN b",
        ] {
            let refused = src.rows(sql, 10).await;
            assert!(
                matches!(&refused, Err(e) if e.to_string().contains("query_only")),
                "{sql}: {refused:?}"
            );
        }
        assert_eq!(contents(&src).await, [[Value::Int(1)]]);
    }

    /// These are `SELECT`s to the gate and to `query_only`.
    #[tokio::test]
    async fn sequence_functions_are_refused() {
        let (_dir, src) = fixture().await;
        for sql in [
            "SELECT nextval('s')",
            "SELECT setval('s', 40)",
            "/* x */ SELECT a FROM t WHERE a < nextval('s')",
            "WITH z AS (SELECT nextval('s') AS n) SELECT n FROM z",
        ] {
            let refused = text(&src, sql).await;
            assert!(
                matches!(refused, Err(SourceError::Unsupported(_))),
                "{sql}: {refused:?}"
            );
        }
        // Lists the program at most; the check below shows it did not run.
        let _ = text(&src, "EXPLAIN SELECT nextval('s')").await;
        let _ = text(&src, "EXPLAIN ANALYZE SELECT nextval('s')").await;
        // Still at its start: nothing above advanced it.
        let c = src.db.connect().unwrap();
        let mut rows = c.query("SELECT nextval('s')", ()).await.unwrap();
        let first = rows.next().await.unwrap().unwrap();
        assert_eq!(first.get_value(0).unwrap(), turso::Value::Integer(1));
    }

    #[tokio::test]
    async fn explain_still_reads() {
        let (_dir, src) = fixture().await;
        for sql in [
            "EXPLAIN SELECT a FROM t",
            "EXPLAIN QUERY PLAN SELECT a FROM t",
        ] {
            let r = text(&src, sql).await.unwrap();
            assert!(!r.table.unwrap().rows.is_empty(), "{sql}");
        }
    }
}
