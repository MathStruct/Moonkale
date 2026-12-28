//! Datalog queries over any source's graph (WP-20, ADR-0038): the source's
//! answer to `Query::All` becomes the facts of the schema [`SCHEMA`], and
//! `sophia-datalog` runs the query over them. The rows come back as a table
//! whose node columns are references, with the subgraph of the nodes they
//! name.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use moonkale_core::{Query, QueryResult, Source, SourceError, Table, Value};
use sophia_datalog::eval::{self, Exec, Limits};
use sophia_datalog::ir::{Literal, Output, Val};
use sophia_datalog::{check, magic, syntax};

mod facts;

use facts::Facts;
pub use facts::Graph;

/// The dialect `Query::Text` names.
pub const DIALECT: &str = "datalog";
/// The schema's name and version, which a saved query carries.
pub const SCHEMA: &str = "graph@1";
/// The most nodes a query reads.
pub const MAX_NODES: usize = 100_000;

/// The bounds of one query.
pub fn limits() -> Limits {
    Limits {
        max_rows: 10_000,
        max_steps_k: 100_000,
        max_derived: 1_000_000,
        max_bytes: 256 << 20,
        deadline: Some(Duration::from_secs(10)),
    }
}

/// Asks `source` for its whole graph and runs `text` over it.
pub async fn query_source(
    source: &dyn Source,
    text: &str,
    limits: Limits,
    cancel: Option<&AtomicBool>,
) -> Result<QueryResult, SourceError> {
    let graph = source
        .query(Query::All {
            limit: MAX_NODES,
            kinds: None,
        })
        .await?;
    answer(&graph, text, limits, cancel)
}

/// Runs `text` over a graph. Over a part of a graph (`graph.truncated`, or
/// more than [`MAX_NODES`] nodes) a query with `!` or `count` is refused,
/// since its answer would be wrong and not only short, and every other answer
/// is marked truncated.
pub fn answer(
    graph: &QueryResult,
    text: &str,
    limits: Limits,
    cancel: Option<&AtomicBool>,
) -> Result<QueryResult, SourceError> {
    let (query, names) = syntax::parse::<Graph>(text).map_err(error)?;
    let checked = check::check(&query, &names).map_err(error)?;

    let partial = graph.truncated || graph.nodes.len() > MAX_NODES;
    let needs_all = query
        .rules
        .iter()
        .flat_map(|r| &r.body)
        .chain(&query.select.body)
        .any(|l| matches!(l, Literal::Neg(_)))
        || query
            .select
            .outputs
            .iter()
            .any(|o| matches!(o, Output::Count(_)));
    if partial && needs_all {
        return Err(SourceError::Unsupported(
            "only a part of the graph was read, and `!` and `count` would be wrong over a part"
                .into(),
        ));
    }

    let (program, strata) = match magic::rewrite(&query, &names) {
        Some((p, _)) => {
            let strata = check::stratify(&p).expect("the rewrite checks stratification");
            (p, strata)
        }
        None => (query.clone(), checked.strata),
    };
    let facts = Facts::new(
        &graph.nodes[..graph.nodes.len().min(MAX_NODES)],
        &graph.edges,
    );
    let mut exec = Exec::new(&facts, &[], limits);
    if let Some(cancel) = cancel {
        exec = exec.with_cancel(cancel);
    }
    let out = eval::run(&mut exec, &program, &strata).map_err(error)?;

    // The nodes the rows name, in the order they appear.
    let by_id: HashMap<_, _> = graph.nodes.iter().map(|n| (n.id, n)).collect();
    let mut named = HashSet::new();
    let mut nodes = Vec::new();
    let rows = out
        .rows
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|v| match v {
                    Val::Id(d) => match facts::node_of(&d).and_then(|id| by_id.get(&id)) {
                        Some(n) => {
                            if named.insert(n.id) {
                                nodes.push((*n).clone());
                            }
                            Value::Ref {
                                node: n.id,
                                label: n.label.clone(),
                            }
                        }
                        // An id the query wrote that is no node's.
                        None => Value::Text(d.to_hex()),
                    },
                    Val::Text(s) => Value::Text(s),
                    Val::Int(i) => Value::Int(i),
                })
                .collect()
        })
        .collect();
    let edges = graph
        .edges
        .iter()
        .filter(|e| named.contains(&e.from) && named.contains(&e.to))
        .cloned()
        .collect();
    Ok(QueryResult {
        nodes,
        edges,
        table: Some(Table {
            columns: names.columns(&query),
            rows,
            truncated: out.truncated || partial,
        }),
        truncated: out.truncated || partial,
    })
}

fn error(e: sophia_datalog::Error) -> SourceError {
    SourceError::Invalid(e.to_string())
}
