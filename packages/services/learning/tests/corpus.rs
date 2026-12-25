//! The rebuilder over a built site: `MOONKALE_ITEMS_DIR=<site>/static/items cargo test -p
//! moonkale-learning --test corpus -- --nocapture` says what it left out. Without it, nothing runs.

use moonkale_learning::html::{rebuild, Asked};
use moonkale_learning::items::{read_page, ItemPage};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// Tags with their attributes' names, counted.
fn count(html: &str, by: i64, into: &mut BTreeMap<String, i64>) {
    for tag in html.split('<').skip(1).filter_map(|t| t.split_once('>')) {
        let name = tag.0.split_whitespace().next().unwrap_or_default();
        *into.entry(format!("<{name}>")).or_default() += by;
        for part in tag.0.split("=\"").take(tag.0.matches("=\"").count()) {
            let attribute = part.rsplit([' ', '"']).next().unwrap_or_default();
            *into.entry(format!("{name} {attribute}")).or_default() += by;
        }
    }
}
fn text(html: &str) -> String {
    let parts = html
        .split('<')
        .map(|t| t.split_once('>').map_or(t, |(_, t)| t));
    parts
        .collect::<String>()
        .replace('>', "&gt;")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
}

#[test]
fn what_a_site_loses() {
    let Ok(dir) = std::env::var("MOONKALE_ITEMS_DIR") else {
        return;
    };
    let mut paths = Vec::new();
    files(Path::new(&dir), &mut paths);
    let mut lost = BTreeMap::new();
    let (mut items, mut other_text) = (0, 0);
    for path in paths {
        let source = std::fs::read_to_string(&path).unwrap();
        let name = serde_json::from_str::<ItemPage>(&source).unwrap().page;
        for item in read_page(&name, &source).unwrap().items {
            items += 1;
            for html in [&item.front, &item.back].into_iter().chain(&item.hints) {
                let out = rebuild(html, Asked::default());
                count(html, 1, &mut lost);
                count(&out, -1, &mut lost);
                if text(html) != text(&out) {
                    other_text += 1;
                    println!("other text: {} {}", path.display(), item.id);
                }
            }
        }
    }
    lost.retain(|_, n| *n != 0);
    println!("{items} items, {other_text} with other text; lost (negative: added): {lost:#?}");
}
