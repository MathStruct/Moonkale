//! How risky a text query is — the read-only gate of the sources and the
//! agent's policy share this (Milestone 18 phase 2: it moved here from
//! `moonkale-sources-sql::text` and `moonkale-llm::policy` so that the policy
//! asks the *source* instead of depending on a driver crate).
//!
//! Pure string functions, no I/O: they compile everywhere, so a web client's
//! `RemoteSource` classifies locally with the same rules the server uses.
//! [`crate::Source::classify`] calls [`classify`] by default; a source with
//! better knowledge overrides it.

use serde::{Deserialize, Serialize};

/// What running a text query would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Risk {
    /// Only reads.
    Read,
    /// Changes data.
    Write,
    /// Changes or removes structure, or deletes wholesale (DDL, `DETACH
    /// DELETE`, `DELETE` without `WHERE`).
    Destructive,
    /// Not recognised — treat as a write.
    Unknown,
}

/// The default classification by dialect name (`Query::Text { dialect }`).
/// `kv` (`scan`/`get`) and `helix` (`nodes`/`edges`) only have reading verbs.
///
/// SQL and Cypher text must be **one statement** (a trailing `;` is fine):
/// the drivers run only the first, so a second one would be dropped
/// silently — or, if a driver ran it, slip past the gate (#9). Several
/// statements classify as [`Risk::Unknown`].
pub fn classify(dialect: &str, text: &str) -> Risk {
    match dialect {
        "sql" => classify_sql(text),
        "cypher" => classify_cypher(text),
        // Datalog has no statement that writes.
        "kv" | "helix" | "datalog" => Risk::Read,
        _ => Risk::Unknown,
    }
}

/// How an engine writes what is *not* a statement: comments, literals and
/// quoted names. Engines disagree, and text that is a comment to one is code
/// to another, so [`classify`] reads a text once per syntax of its dialect
/// and keeps the riskiest answer: a quote inside a comment (or the reverse)
/// must not hide a write from any of them (#47).
#[derive(Clone, Copy)]
struct Syntax {
    /// What starts a comment that runs to the end of the line.
    line_comment: &'static str,
    /// A bare `\r` ends a line comment too, not only `\n`.
    cr_ends_line: bool,
    /// `/* /* */ */` is one comment.
    nested_comments: bool,
    backslash: Backslash,
    /// `[name]` is a quoted name.
    brackets: bool,
    /// `$$…$$` and `$tag$…$tag$` are literals.
    dollar_quotes: bool,
}

/// Where `\` escapes the next character inside `'…'` and `"…"`. It never
/// does inside `` `…` ``.
#[derive(Clone, Copy, PartialEq)]
enum Backslash {
    Never,
    /// Only in `E'…'` (DuckDB, Postgres).
    EStrings,
    Always,
}

const SQLITE: Syntax = Syntax {
    line_comment: "--",
    cr_ends_line: false,
    nested_comments: false,
    backslash: Backslash::Never,
    brackets: true,
    dollar_quotes: false,
};

const SQL: &[Syntax] = &[
    SQLITE,
    // Turso: SQLite, but `[` is an array.
    Syntax {
        brackets: false,
        ..SQLITE
    },
    // DuckDB and Postgres.
    Syntax {
        line_comment: "--",
        cr_ends_line: true,
        nested_comments: true,
        backslash: Backslash::EStrings,
        brackets: false,
        dollar_quotes: true,
    },
    // MySQL.
    Syntax {
        backslash: Backslash::Always,
        brackets: false,
        ..SQLITE
    },
];

/// `--` is no comment in Cypher: `(a)--(b)` is a pattern.
const LADYBUG: Syntax = Syntax {
    line_comment: "//",
    cr_ends_line: false,
    nested_comments: false,
    backslash: Backslash::Always,
    brackets: false,
    dollar_quotes: false,
};

const CYPHER: &[Syntax] = &[
    LADYBUG,
    Syntax {
        nested_comments: true,
        ..LADYBUG
    },
];

/// `text` with every comment replaced by a space and every literal or quoted
/// name by ` _ `, as an engine with this syntax reads it. An unclosed one
/// runs to the end.
fn code_only(text: &str, syntax: &Syntax) -> String {
    let mut out = String::with_capacity(text.len());
    // Start (in `out`) of the word being read: a prefix (`E'…'`) or a `$`
    // inside a name changes what follows.
    let mut word = 0;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        if rest.starts_with(syntax.line_comment) {
            let end = rest.find(|c| c == '\n' || (syntax.cr_ends_line && c == '\r'));
            rest = &rest[end.unwrap_or(rest.len())..];
            out.push(' ');
        } else if let Some(body) = rest.strip_prefix("/*") {
            rest = after_block_comment(body, syntax.nested_comments);
            out.push(' ');
        } else if matches!(c, '\'' | '"' | '`') {
            let backslash = match syntax.backslash {
                Backslash::Never => false,
                Backslash::EStrings => c == '\'' && out[word..].eq_ignore_ascii_case("e"),
                Backslash::Always => c != '`',
            };
            rest = after_quoted(after, c, backslash);
            out.push_str(" _ ");
        } else if syntax.brackets && c == '[' {
            rest = after.split_once(']').map_or("", |(_, r)| r);
            out.push_str(" _ ");
        } else if let Some(r) = (syntax.dollar_quotes
            && c == '$'
            && !out[word..].starts_with(|c: char| !c.is_ascii_digit()))
        .then(|| after_dollar_quoted(rest))
        .flatten()
        {
            rest = r;
            out.push_str(" _ ");
        } else {
            out.push(c);
            rest = after;
            if c.is_alphanumeric() || matches!(c, '_' | '$') {
                continue; // still in the same word
            }
        }
        word = out.len();
    }
    out
}

fn after_block_comment(body: &str, nested: bool) -> &str {
    let mut depth = 1;
    let mut rest = body;
    while let Some(i) = rest.find(['*', '/']) {
        rest = &rest[i..];
        if let Some(r) = rest.strip_prefix("*/") {
            rest = r;
            depth -= 1;
            if depth == 0 {
                return rest;
            }
        } else if let Some(r) = rest.strip_prefix("/*").filter(|_| nested) {
            rest = r;
            depth += 1;
        } else {
            rest = &rest[1..];
        }
    }
    ""
}

/// What follows the closing `quote`; a doubled one is an escape.
fn after_quoted(body: &str, quote: char, backslash: bool) -> &str {
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if backslash && c == '\\' {
            chars.next();
        } else if c == quote {
            match chars.as_str().strip_prefix(quote) {
                Some(r) => chars = r.chars(),
                None => break,
            }
        }
    }
    chars.as_str()
}

/// What follows a dollar-quoted literal at the start of `s`; `None` when
/// there is none (`$1`, `$name`).
fn after_dollar_quoted(s: &str) -> Option<&str> {
    let (tag, body) = s[1..].split_once('$')?;
    let is_tag = !tag.starts_with(|c: char| c.is_ascii_digit())
        && tag.chars().all(|c| c.is_alphanumeric() || c == '_');
    is_tag.then(|| {
        let close = &s[..tag.len() + 2];
        body.split_once(close).map_or("", |(_, r)| r)
    })
}

/// The riskiest reading of `text` over `syntaxes`; [`Risk::Unknown`] when
/// one of them sees several statements.
fn riskiest(text: &str, syntaxes: &[Syntax], classify: fn(&str) -> Risk) -> Risk {
    let readings: Vec<String> = syntaxes.iter().map(|s| code_only(text, s)).collect();
    if readings.iter().any(|code| statements(code) > 1) {
        return Risk::Unknown;
    }
    readings
        .iter()
        .map(|code| classify(code))
        .max_by_key(|risk| match risk {
            Risk::Read => 0,
            Risk::Unknown => 1,
            Risk::Write => 2,
            Risk::Destructive => 3,
        })
        .unwrap_or(Risk::Unknown)
}

/// How many non-empty statements `code` (see [`code_only`]) holds.
fn statements(code: &str) -> usize {
    code.split(';').filter(|s| !s.trim().is_empty()).count()
}

/// SQL: by the first keyword after comments/whitespace. Conservative:
/// anything not recognised as a read is refused by read-only sources.
pub fn classify_sql(sql: &str) -> Risk {
    riskiest(sql, SQL, classify_sql_code)
}

fn classify_sql_code(code: &str) -> Risk {
    let s = code.trim_start();
    let word: String = s
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_uppercase();
    match word.as_str() {
        "SELECT" => Risk::Read,
        // A CTE can wrap a write: `WITH t AS (SELECT 1) INSERT INTO x VALUES
        // (1)`. Classify the WITH statement as a read only when no
        // data-modifying keyword appears in it.
        "WITH" => {
            if contains_write_keyword(s) {
                Risk::Write
            } else {
                Risk::Read
            }
        }
        // PRAGMAs are only reads for the introspection names we use; an
        // unrecognised (or value-setting) pragma is refused.
        "PRAGMA" => {
            let name: String = s["PRAGMA".len()..]
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect::<String>()
                .to_ascii_uppercase();
            // Take a table or index name as their argument.
            const NAMED_PRAGMAS: &[&str] = &[
                "TABLE_INFO",
                "TABLE_LIST",
                "TABLE_XINFO",
                "INDEX_INFO",
                "INDEX_LIST",
                "INDEX_XINFO",
                "FOREIGN_KEY_LIST",
                "INTEGRITY_CHECK",
                "QUICK_CHECK",
            ];
            // Settable with `= value` *or* `(value)` — reads only bare.
            const BARE_PRAGMAS: &[&str] = &[
                "DATABASE_LIST",
                "COLLATION_LIST",
                "COMPILE_OPTIONS",
                "FUNCTION_LIST",
                "MODULE_LIST",
                "PRAGMA_LIST",
                "ENCODING",
                "PAGE_COUNT",
                "PAGE_SIZE",
                "APPLICATION_ID",
            ];
            let after = s["PRAGMA".len()..].trim_start()[name.len()..]
                .trim()
                .trim_end_matches(';')
                .trim();
            if (NAMED_PRAGMAS.contains(&name.as_str()) && !s.contains('='))
                || (BARE_PRAGMAS.contains(&name.as_str()) && after.is_empty())
            {
                Risk::Read
            } else {
                Risk::Unknown
            }
        }
        "EXPLAIN" => {
            let rest = s["EXPLAIN".len()..].trim_start();
            if rest.starts_with('(') {
                return Risk::Unknown;
            }
            let next: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphabetic())
                .collect::<String>()
                .to_ascii_uppercase();
            if matches!(next.as_str(), "ANALYZE" | "ANALYSE") {
                classify_sql_code(&rest[next.len()..])
            } else {
                Risk::Read
            }
        }
        "VALUES" | "SHOW" | "DESCRIBE" => Risk::Read,
        "INSERT" | "UPDATE" | "DELETE" | "REPLACE" | "MERGE" => Risk::Write,
        "CREATE" | "DROP" | "ALTER" | "TRUNCATE" | "ATTACH" | "DETACH" | "VACUUM" => {
            Risk::Destructive
        }
        _ => Risk::Unknown,
    }
}

/// True when a data-modifying keyword appears as a word in `code`.
/// Conservative by design: a false positive only refuses a query, a false
/// negative would let a write through the gate.
fn contains_write_keyword(code: &str) -> bool {
    code.split(|c: char| !c.is_ascii_alphabetic()).any(|word| {
        ["INSERT", "UPDATE", "DELETE", "REPLACE", "MERGE"]
            .iter()
            .any(|k| word.eq_ignore_ascii_case(k))
    })
}

/// Cypher: a keyword scan (LadybugDB, later FalkorDB), outside literals and
/// comments. Conservative: anything that loads, exports, installs, attaches
/// or configures is not a read (#9).
pub fn classify_cypher(text: &str) -> Risk {
    riskiest(text, CYPHER, classify_cypher_code)
}

fn classify_cypher_code(code: &str) -> Risk {
    let words: Vec<String> = code
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .map(str::to_ascii_uppercase)
        .collect();
    let has = |k: &str| words.iter().any(|w| w == k);
    if has("DROP") || (has("DELETE") && !has("WHERE")) || has("DETACH") || has("ALTER") {
        Risk::Destructive
    } else if has("CREATE")
        || has("MERGE")
        || has("SET")
        || has("DELETE")
        || has("REMOVE")
        || has("COPY")
        || has("LOAD")
        || has("EXPORT")
        || has("IMPORT")
        || has("INSTALL")
        || has("ATTACH")
        || has("USE")
        || has("BEGIN")
        || has("COMMIT")
        || has("ROLLBACK")
        || has("CHECKPOINT")
        || calls_setting(code)
    {
        Risk::Write
    } else {
        Risk::Read
    }
}

/// `CALL name = value` sets an option (Kùzu/Ladybug); `CALL name(…)` is a
/// table function.
fn calls_setting(code: &str) -> bool {
    let upper = code.to_ascii_uppercase();
    upper.match_indices("CALL").any(|(i, _)| {
        let before_ok = upper[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
        let rest = upper[i + 4..].trim_start();
        let name_len = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .count();
        before_ok && name_len > 0 && rest[name_len..].trim_start().starts_with('=')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_after_comments() {
        assert_eq!(classify_sql("  -- hi\n /* x */ select 1"), Risk::Read);
        assert_eq!(
            classify_sql("WITH t AS (SELECT 1) SELECT * FROM t"),
            Risk::Read
        );
        assert_eq!(classify_sql("delete from a"), Risk::Write);
        assert_eq!(classify_sql("DROP TABLE a"), Risk::Destructive);
        assert_eq!(classify_sql(""), Risk::Unknown);
    }
    #[test]
    fn cte_wrapped_writes_are_not_reads() {
        assert_eq!(
            classify_sql("WITH t AS (SELECT 1) INSERT INTO x VALUES (1)"),
            Risk::Write
        );
        assert_eq!(
            classify_sql("WITH t AS (SELECT 1) DELETE FROM x WHERE id = 1"),
            Risk::Write
        );
        assert_eq!(
            classify_sql("WITH t AS (SELECT 1) UPDATE x SET a = 1"),
            Risk::Write
        );
        // A read that merely mentions write keywords in literals stays a read.
        assert_eq!(
            classify_sql("WITH t AS (SELECT 'delete me' AS w) SELECT * FROM t"),
            Risk::Read
        );
    }

    #[test]
    fn pragmas_are_whitelisted_by_name() {
        assert_eq!(classify_sql("PRAGMA table_info(t)"), Risk::Read);
        assert_eq!(classify_sql("PRAGMA writable_schema=1"), Risk::Unknown);
        assert_eq!(classify_sql("PRAGMA journal_mode=WAL"), Risk::Unknown);
    }

    #[test]
    fn review_2026_11_10_bypasses_are_closed() {
        // A-2: EXPLAIN ANALYZE runs what it explains.
        assert_eq!(
            classify_sql("EXPLAIN ANALYZE COPY (SELECT 1) TO 'x.csv'"),
            Risk::Unknown
        );
        assert_eq!(
            classify_sql("explain analyse CREATE TABLE z AS SELECT 42"),
            Risk::Destructive
        );
        assert_eq!(classify_sql("EXPLAIN ANALYZE SELECT 1"), Risk::Read);
        assert_eq!(
            classify_sql("EXPLAIN (ANALYZE) DELETE FROM t"),
            Risk::Unknown
        );
        assert_eq!(classify_sql("EXPLAIN SELECT 1"), Risk::Read);
        // A backslash-escaped quote hides a second statement from a
        // classifier that only knows doubled quotes.
        assert_eq!(
            classify_sql("SELECT E'\\'' ; COPY (SELECT 1) TO 'h.csv'; --'"),
            Risk::Unknown
        );
        assert_eq!(
            classify_sql("SELECT E'\\'' ; DROP VIEW people; --'"),
            Risk::Unknown
        );
        assert_eq!(
            classify_sql("WITH t AS (SELECT 'a\\') INSERT INTO x VALUES (1) --')"),
            Risk::Write
        );
        // The parenthesised form of a settable pragma assigns.
        assert_eq!(classify_sql("PRAGMA application_id(1234)"), Risk::Unknown);
        assert_eq!(classify_sql("PRAGMA page_size (4096)"), Risk::Unknown);
        assert_eq!(classify_sql("PRAGMA application_id"), Risk::Read);
        assert_eq!(classify_sql("PRAGMA application_id;"), Risk::Read);
    }

    /// Issue #47: a quote inside a comment opened a "literal" that swallowed
    /// the write.
    #[test]
    fn quotes_in_comments_hide_nothing_in_sql() {
        for sql in [
            "WITH z AS (SELECT 1) /* ' */ INSERT INTO t VALUES (3) /* ' */",
            "WITH z AS (SELECT 1) /* ' */ DELETE FROM t WHERE a=1 /* ' */",
            "WITH z AS (SELECT 1) -- '\n INSERT INTO t VALUES (3) -- '",
            "WITH z AS (SELECT 1) /* \" */ UPDATE t SET a = 1 /* \" */",
            "WITH z AS (SELECT 1) /*/ ' */ UPDATE t SET a = 1 /* ' */",
            // SQLite ends the comment at the first `*/`, DuckDB at the second.
            "WITH z AS (SELECT 1) /* /* */ DELETE FROM t /* */ */",
            "WITH z AS (SELECT 1) /* /* */ ' */ DELETE FROM t --'",
            // DuckDB ends a line comment at a bare carriage return.
            "WITH z AS (SELECT 1) -- \r DELETE FROM t",
            // Quotes inside other quotes.
            "WITH z AS (SELECT 1 AS `'`) DELETE FROM t --'",
            "WITH z AS (SELECT 1 AS [']) DELETE FROM t --'",
            "WITH z AS (SELECT $$'$$) DELETE FROM t --'",
            "WITH z AS (SELECT $a$ $$ ' $a$) DELETE FROM t --'",
            "WITH z AS (SELECT E'\\'', '\\') DELETE FROM t --'",
            // A comment marker inside a literal opens no comment.
            "WITH z AS (SELECT '/*') DELETE FROM t --*/",
            "WITH z AS (SELECT '--') DELETE FROM t",
            // A comment between keyword and name separates them.
            "WITH z AS (SELECT 1) DELETE/**/FROM t",
        ] {
            assert_eq!(classify_sql(sql), Risk::Write, "{sql}");
        }
        for sql in [
            "/* ' */ DROP TABLE t /* ' */",
            "/* /* */ SELECT 1 */ DROP TABLE t",
            "EXPLAIN ANALYZE /* ' */ DROP TABLE t /* ' */",
        ] {
            assert_eq!(classify_sql(sql), Risk::Destructive, "{sql}");
        }
        for sql in [
            "SELECT 1 /* ' */ ; DROP TABLE t /* ' */",
            "SELECT 1 -- '\n ; DROP TABLE t -- '",
            "SELECT 1 /* /* */ ; DROP TABLE t -- */ */",
            "PRAGMA application_id /* x */ (1234)",
        ] {
            assert_eq!(classify_sql(sql), Risk::Unknown, "{sql}");
        }
    }

    #[test]
    fn comments_and_literals_do_not_refuse_reads() {
        for sql in [
            "WITH z AS (SELECT 1) /* delete */ SELECT * FROM z -- insert; update",
            "WITH z AS (SELECT 'it''s; delete') SELECT * FROM z",
            "WITH z AS (SELECT $1, $name) SELECT * FROM z",
            "WITH z AS (SELECT \"update\" FROM t) SELECT * FROM z",
            "WITH z AS (SELECT 'größe — 删除') SELECT * FROM z",
            "SELECT 1 /* unclosed ; drop",
            "SELECT 'unclosed ; drop",
            "/* ' */ EXPLAIN /* x */ SELECT 1",
            "PRAGMA table_info(t) -- columns",
            "PRAGMA application_id /* read */",
        ] {
            assert_eq!(classify_sql(sql), Risk::Read, "{sql}");
        }
        for text in [
            "// delete ' all\nMATCH (n) RETURN n /* set; */",
            "MATCH (n) WHERE n.url = 'http://x/*' RETURN n",
            "MATCH (a)--(b) RETURN a, b",
            "MATCH (n) RETURN n.`set`",
        ] {
            assert_eq!(classify_cypher(text), Risk::Read, "{text}");
        }
    }

    #[test]
    fn quotes_in_comments_hide_nothing_in_cypher() {
        for (text, risk) in [
            ("/* ' */ MATCH (n) DELETE n /* ' */", Risk::Destructive),
            ("/* ' */ LOAD FROM \"f\" RETURN * /* ' */", Risk::Write),
            ("// '\nMATCH (n) SET n.a = 1 // '", Risk::Write),
            ("/* ' */ CALL threads = 4 /* ' */", Risk::Write),
            ("CALL /* x */ threads = 4", Risk::Write),
            ("CALL `threads` = 4", Risk::Write),
            // `\` escapes nothing in a quoted name.
            ("MATCH (n) SET n.`\\` = 1 //`", Risk::Write),
            (
                "MATCH (n) RETURN 1 AS `\\` LIMIT 1 UNION LOAD FROM 'f' RETURN 1 //`",
                Risk::Write,
            ),
            // `--` is a pattern, not a comment.
            ("MATCH (a)--(b) RETURN a; MATCH (n) DELETE n", Risk::Unknown),
            ("MATCH (a)--(b) DELETE a", Risk::Destructive),
            (
                "MATCH (n) RETURN n /* ' */ ; MATCH (m) DELETE m /* ' */",
                Risk::Unknown,
            ),
        ] {
            assert_eq!(classify_cypher(text), risk, "{text}");
        }
    }

    #[test]
    fn one_statement_only() {
        for one in [
            "SELECT 1",
            "SELECT 1;  ",
            "SELECT ';' ; -- x; y\n",
            "SELECT 1 /* ; */",
        ] {
            assert_eq!(classify_sql(one), Risk::Read, "{one}");
        }
        assert_eq!(classify_sql("SELECT 1; DROP TABLE users;"), Risk::Unknown);
        assert_eq!(classify_sql("SELECT 1; SELECT 2"), Risk::Unknown);
        assert_eq!(classify_sql("SELECT 1;"), Risk::Read);
        assert_eq!(
            classify_cypher("MATCH (n) RETURN n; MATCH (m) DELETE m"),
            Risk::Unknown
        );
    }

    #[test]
    fn cypher_side_effects_are_not_reads() {
        assert_eq!(classify_cypher("LOAD EXTENSION httpfs"), Risk::Write);
        assert_eq!(classify_cypher("INSTALL json"), Risk::Write);
        assert_eq!(classify_cypher("EXPORT DATABASE '/tmp/x'"), Risk::Write);
        assert_eq!(
            classify_cypher("LOAD FROM '/etc/passwd' RETURN *"),
            Risk::Write
        );
        assert_eq!(classify_cypher("CALL threads = 4"), Risk::Write);
        assert_eq!(classify_cypher("CALL show_tables() RETURN *"), Risk::Read);
        assert_eq!(
            classify_cypher("MATCH (n) WHERE n.name = 'set me' RETURN n"),
            Risk::Read
        );
    }

    #[test]
    fn cypher_and_dispatch() {
        assert_eq!(classify_cypher("MATCH (n) RETURN n"), Risk::Read);
        assert_eq!(classify_cypher("CREATE (:Person {name:'x'})"), Risk::Write);
        assert_eq!(
            classify_cypher("MATCH (n) DETACH DELETE n"),
            Risk::Destructive
        );
        assert_eq!(classify("sql", "DROP TABLE t"), Risk::Destructive);
        assert_eq!(classify("kv", "scan t"), Risk::Read);
        assert_eq!(classify("typeql", "match $x;"), Risk::Unknown);
    }
}
