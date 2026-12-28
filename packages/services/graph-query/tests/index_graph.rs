//! `graph@1` over the folder index's graph.

use std::fs;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use moonkale_core::{Query, QueryResult, Source, SourceError, Value};
use moonkale_graph_query::{answer, limits, offered, query, query_source};
use moonkale_index::IndexSource;
use moonkale_project_fs::FolderSource;

async fn index() -> (tempfile::TempDir, IndexSource) {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    fs::create_dir_all(p.join("notes")).unwrap();
    fs::create_dir_all(p.join("src")).unwrap();
    fs::write(p.join("Home.md"), "See [[Alpha]] and [[Missing]].\n").unwrap();
    fs::write(p.join("Alpha.md"), "On to [[notes/Beta]].\n").unwrap();
    fs::write(p.join("notes/Beta.md"), "Nothing more.\n").unwrap();
    fs::write(p.join("Lonely.md"), "No link in or out.\n").unwrap();
    fs::write(
        p.join("src/lib.rs"),
        "pub struct Thing;\npub fn free() {}\n",
    )
    .unwrap();
    let folder = Arc::new(FolderSource::open(p).unwrap());
    let index = IndexSource::build(folder).await.unwrap();
    (dir, index)
}

async fn whole(index: &IndexSource) -> QueryResult {
    index
        .query(Query::All {
            limit: 1000,
            kinds: None,
        })
        .await
        .unwrap()
}

/// The rows as text, sorted; a node is shown by its label.
fn rows(result: &QueryResult) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = result
        .table
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .map(|r| {
            r.iter()
                .map(|v| match v {
                    Value::Ref { label, .. } => label.clone(),
                    v => v.to_string(),
                })
                .collect()
        })
        .collect();
    rows.sort();
    rows
}

fn run(graph: &QueryResult, text: &str) -> Result<QueryResult, SourceError> {
    answer(graph, text, limits(), None)
}

/// What is reachable from `Home.md` over links.
const REACHED: &str = r#"
query reached
    to(a, b) = edge(a, b, :Links)
    to(a, c) = to(a, b) && edge(b, c, :Links)
    select b where key(h, "Home.md") && to(h, b)
end
"#;

#[tokio::test]
async fn a_closure_over_links_gives_rows_and_their_subgraph() {
    let (_dir, index) = index().await;
    let got = query_source(&index, REACHED, limits(), None).await.unwrap();
    assert_eq!(got.table.as_ref().unwrap().columns, ["b"]);
    let labels: Vec<_> = rows(&got).into_iter().map(|mut r| r.remove(0)).collect();
    assert_eq!(labels.len(), 3, "{labels:?}");
    assert!(labels.contains(&"Missing".to_string()));
    assert!(!got.truncated);

    // The nodes are those the rows name, and the edges are the source's own
    // among them: Alpha → Beta, not Home's links, and nothing derived.
    assert_eq!(got.nodes.len(), 3);
    assert_eq!(got.edges.len(), 1, "{:?}", got.edges);
    let all = whole(&index).await;
    assert!(got.edges.iter().all(|e| all.edges.contains(e)));
}

/// The one function every caller asks: a `datalog` text is answered, another
/// dialect is the source's own, and a folder is told where its graph is.
#[tokio::test]
async fn a_datalog_text_is_answered_where_the_source_is() {
    let (dir, index) = index().await;
    let text = |dialect: &str, text: &str| Query::Text {
        dialect: dialect.into(),
        text: text.into(),
    };
    let got = query(&index, text("datalog", REACHED)).await.unwrap();
    assert_eq!(rows(&got).len(), 3);
    let own = query(&index, text("search", "nothing")).await.unwrap();
    assert_eq!(own.table.unwrap().columns[0], "path");

    let folder = FolderSource::open(dir.path()).unwrap();
    assert!(!offered(&folder.descriptor()) && offered(&index.descriptor()));
    let e = query(&folder, text("datalog", REACHED)).await.unwrap_err();
    assert!(e.to_string().contains("ask its index"), "{e}");

    let e = query(&index, text("datalog", "select x where def(x, _)"))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("`def`") && e.contains("graph@1 are node(n, kind)"),
        "{e}"
    );
}

#[tokio::test]
async fn kinds_prefixes_negation_and_counts() {
    let (_dir, index) = index().await;
    let graph = whole(&index).await;

    let symbols = run(&graph, "select l where node(n, :Definition) && label(n, l)").unwrap();
    assert_eq!(rows(&symbols), [["fn free"], ["struct Thing"]]);
    assert!(symbols.nodes.is_empty(), "no row names a node");

    let under = run(
        &graph,
        r#"select k where node(n, :File) && key(n, k) && startswith(k, "notes/")"#,
    )
    .unwrap();
    assert_eq!(rows(&under), [["notes/Beta.md"]]);
    // With nothing else to start from, the prefix is what is read by.
    let by_prefix = run(
        &graph,
        r#"select k where key(_, k) && startswith(k, "notes/")"#,
    )
    .unwrap();
    assert!(
        rows(&by_prefix).contains(&vec!["notes/Beta.md".to_string()]),
        "{:?}",
        rows(&by_prefix)
    );

    // Markdown files nothing links to.
    let unlinked = run(
        &graph,
        r#"
query unlinked
    linked(b) = edge(_, b, :Links)
    select k where key(h, "Lonely.md") && !linked(h) && key(h, k)
end
"#,
    )
    .unwrap();
    assert_eq!(rows(&unlinked), [["Lonely.md"]]);

    let out = run(
        &graph,
        r#"select k, count(b) where edge(a, b, :Links) && key(a, k)"#,
    )
    .unwrap();
    assert_eq!(rows(&out), [["Alpha.md", "1"], ["Home.md", "2"]]);
}

#[tokio::test]
async fn a_part_of_a_graph_refuses_what_it_would_get_wrong() {
    let (_dir, index) = index().await;
    let mut graph = whole(&index).await;
    graph.truncated = true;

    let some = run(&graph, "select n where node(n, :Definition)").unwrap();
    assert!(some.truncated && some.table.unwrap().truncated);

    for wrong in [
        "select n where node(n, :File) && !edge(n, _, :Links)",
        "select count(n) where node(n, :File)",
        "query q\n linked(a) = node(a, :File) && !edge(_, a, :Links)\n select a where linked(a)\nend",
    ] {
        let e = run(&graph, wrong).unwrap_err();
        assert!(matches!(e, SourceError::Unsupported(_)), "{wrong}: {e}");
    }
}

#[tokio::test]
async fn an_edge_to_a_node_that_is_not_listed_is_no_fact() {
    let (_dir, index) = index().await;
    let mut graph = whole(&index).await;
    let alpha = graph.nodes.iter().position(|n| n.native_key == "Alpha.md");
    graph.nodes.remove(alpha.unwrap());
    graph.truncated = true;
    let got = run(&graph, "select a, b where edge(a, b, :Links)").unwrap();
    assert!(
        rows(&got)
            .iter()
            .flatten()
            .all(|c| c != "Alpha" && c.len() < 40),
        "{:?}",
        rows(&got)
    );
}

#[tokio::test]
async fn mistakes_and_bounds_are_errors() {
    let (_dir, index) = index().await;
    let graph = whole(&index).await;
    for (text, want) in [
        ("select", "expected"),
        ("select n where nodes(n, :File)", "neither a base relation"),
        ("select n where node(n, :File, x)", "takes 2 arguments"),
        ("select x where node(n, :File) && !key(x, _)", "not bound"),
        ("select n where num(n, :lines, :many)", "Int"),
    ] {
        let e = run(&graph, text).unwrap_err().to_string();
        assert!(e.contains(want), "{text}: {e}");
    }
    let long = format!("#{}\nselect n where node(n, _)", "x".repeat(70_000));
    assert!(run(&graph, &long).is_err());

    let mut few = limits();
    few.max_rows = 2;
    let got = answer(&graph, "select n where node(n, _)", few, None).unwrap();
    assert!(got.truncated);
    assert_eq!(got.table.unwrap().rows.len(), 2);

    // Every pair of pairs of nodes: more steps than a thousand.
    let cross = "select a, b, c where node(a, _) && node(b, _) && node(c, _)";
    let mut tight = limits();
    tight.max_steps_k = 1;
    let e = answer(&graph, cross, tight, None).unwrap_err().to_string();
    assert!(e.contains("join steps"), "{e}");

    // A cancel is seen every 4096 steps.
    let cancelled = AtomicBool::new(true);
    let many = "select a, b, c, d where node(a, _) && node(b, _) && node(c, _) && node(d, _)";
    let e = answer(&graph, many, limits(), Some(&cancelled))
        .unwrap_err()
        .to_string();
    assert!(e.contains("cancelled"), "{e}");
}
