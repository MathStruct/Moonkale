//! Facts hold what a source shows of its nodes, not how it was reached.

use moonkale_core::{Query, Source};
use moonkale_graph_query::{answer, limits};
use moonkale_sources_sql::SqliteSource;

#[tokio::test(flavor = "multi_thread")]
async fn a_database_s_connection_is_not_among_its_facts() {
    let dir = tempfile::tempdir().unwrap();
    // The source's connection is this path; its directory stands for what
    // must not travel.
    let secret = dir.path().join("secret-marker-7f3a");
    std::fs::create_dir(&secret).unwrap();
    let path = secret.join("people.db");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE person(id INTEGER PRIMARY KEY, name TEXT);")
        .unwrap();

    let source = SqliteSource::open(&path).unwrap();
    assert!(source.descriptor().id.0.contains("secret-marker-7f3a"));
    let graph = source
        .query(Query::All {
            limit: 1000,
            kinds: None,
        })
        .await
        .unwrap();

    let mut texts = Vec::new();
    for query in [
        "select n, k where node(n, k)",
        "select t where label(_, t)",
        "select t where key(_, t)",
        "select t where edge(_, _, t)",
        "select a, b where prop(_, a, b)",
        "select a, b where num(_, a, b)",
    ] {
        let got = answer(&graph, query, limits(), None).unwrap();
        for row in got.table.unwrap().rows {
            texts.extend(row.into_iter().map(|v| v.to_string()));
        }
    }
    assert!(texts.iter().any(|t| t == "person"), "{texts:?}");
    assert!(
        texts.iter().all(|t| !t.contains("secret-marker-7f3a")),
        "{texts:?}"
    );
}
