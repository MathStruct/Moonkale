//! Rust module trees for the folder cache (WP-21).
//!
//! A file that the crate's module tree places elsewhere than its path says —
//! through a `#[path]` attribute, or as the root of a custom `[lib]` or
//! `[[bin]]` target — gets its module path from that tree. Every other file
//! keeps the convention `content-id` derives from its path, so conventional
//! crates keep their names and ids.
//!
//! The walk is bounded (files, depth), follows each file once, stays inside
//! the crate's folder, and never enters another package's folder. Paths that
//! do not resolve to an admitted Rust file are not followed.
use super::producer::metadata;
use moonkale_content_id::{self as cid, Budget, Syntax};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

/// Folder-relative file path → module path, for the files whose tree module
/// differs from the one their path gives.
pub(super) type Overrides = BTreeMap<String, Vec<String>>;

/// Most files one crate's tree may claim.
const MAX_TREE_FILES: usize = 4096;
/// Most module levels one walk follows.
const MAX_DEPTH: usize = 64;

/// The limits of one resolution: visits (file, root pairs) per crate and module
/// levels per walk. A crate that any limit cuts is left out of the tree.
#[derive(Clone, Copy)]
struct Bounds {
    files: usize,
    depth: usize,
}

const DEFAULT_BOUNDS: Bounds = Bounds {
    files: MAX_TREE_FILES,
    depth: MAX_DEPTH,
};
/// Joins the segments of a module path in the stored record.
const SEGMENT_SEP: char = '\u{1f}';

/// The module trees of a folder's Rust crates: the names (`names`), and every
/// way each file is reached (`tree`).
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub(super) struct Layout {
    pub names: Overrides,
    pub tree: Tree,
}

/// Folder-relative file path → every way a crate root reaches it. A file that
/// `lib.rs` and `main.rs` both declare has two reaches; a name follows the
/// first (WP-21).
pub(crate) type Tree = BTreeMap<String, Vec<Reach>>;

/// One way a crate root reaches a file: the root's folder-relative path, and
/// the module path from that root (what `crate::` means in the file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reach {
    pub root: String,
    pub relative: Vec<String>,
}

/// The layout of a folder's Rust crates, read from its admitted Rust files and
/// each crate's `Cargo.toml`. Empty for a folder with no Rust crate.
pub(super) fn layout(root: &Path, files: &[super::CodeFile]) -> Layout {
    let texts: HashMap<&str, &str> = files
        .iter()
        .filter(|f| f.language() == "rust")
        .map(|f| (f.node.native_key.as_str(), f.text.as_str()))
        .collect();
    resolve(
        &texts,
        &|dir| metadata(&root.join(dir).join("Cargo.toml")),
        // Anything that exists there, a link included, is another boundary.
        &|dir| root.join(dir).join("Cargo.toml").symlink_metadata().is_ok(),
    )
}

/// The resolution itself, over the texts of Rust files, the parsed manifest of
/// a directory (None when it has none or it does not parse) and whether a
/// directory holds a `Cargo.toml` at all.
pub(super) fn resolve(
    texts: &HashMap<&str, &str>,
    manifest: &dyn Fn(&str) -> Option<toml::Value>,
    boundary: &dyn Fn(&str) -> bool,
) -> Layout {
    resolve_bounded(texts, manifest, boundary, DEFAULT_BOUNDS)
}

fn resolve_bounded(
    texts: &HashMap<&str, &str>,
    manifest: &dyn Fn(&str) -> Option<toml::Value>,
    boundary: &dyn Fn(&str) -> bool,
    bounds: Bounds,
) -> Layout {
    let mut sorted: Vec<&str> = texts.keys().copied().collect();
    sorted.sort_unstable();
    // A file belongs to the nearest package above it, as `content-id` names it.
    let mut manifests: HashMap<String, Option<toml::Value>> = HashMap::new();
    let mut crate_dirs = BTreeSet::new();
    let mut packaged = HashSet::new();
    for path in &sorted {
        let mut dir = parent(path).to_string();
        loop {
            let found = manifests
                .entry(dir.clone())
                .or_insert_with(|| manifest(&dir))
                .as_ref()
                .and_then(package_name)
                .is_some();
            if found {
                // A file is packaged only when it is a root of its package by
                // Cargo's layout. A `lib.rs` elsewhere (a fixture, a vendored
                // copy inside another package) is a root of its own directory.
                if conventional_root(crate_relative(&dir, path)) {
                    packaged.insert(*path);
                }
                crate_dirs.insert(dir);
                break;
            }
            if dir.is_empty() {
                break;
            }
            dir = parent(&dir).to_string();
        }
    }
    let mut out = Layout::default();
    for dir in &crate_dirs {
        let Some(Some(manifest)) = manifests.get(dir) else {
            continue;
        };
        let mut roots = manifest_roots(dir, manifest);
        let rel_roots: Vec<&str> = sorted
            .iter()
            .filter(|p| within(dir, p) && conventional_root(crate_relative(dir, p)))
            .map(|p| crate_relative(dir, p))
            .collect();
        // `main.rs` beside `lib.rs` is a second root of the same crate. Both
        // would declare `mod x` at the crate root and claim one name, so the
        // binary's modules live under `bin::<package>` (WP-85).
        let beside_lib = rel_roots.contains(&"src/lib.rs") && rel_roots.contains(&"src/main.rs");
        for path in &sorted {
            let rel = crate_relative(dir, path);
            if within(dir, path) && conventional_root(rel) {
                let module = if beside_lib && rel == "src/main.rs" {
                    vec![
                        "bin".to_string(),
                        package_name(manifest).unwrap_or_default().to_string(),
                    ]
                } else {
                    cid::conventional_module("rust", rel, true)
                };
                roots.push((path.to_string(), module));
            }
        }
        unit(texts, boundary, dir, roots, bounds, &mut out);
    }
    // Outside every package, a `lib.rs` or `main.rs` roots its own directory,
    // as the conventional walk did before the module tree.
    let mut bare: BTreeMap<&str, Vec<(String, Vec<String>)>> = BTreeMap::new();
    for path in &sorted {
        let file = path.rsplit('/').next().unwrap_or(path);
        if packaged.contains(path) || !matches!(file, "lib.rs" | "main.rs") {
            continue;
        }
        bare.entry(parent(path)).or_default().push((
            path.to_string(),
            cid::conventional_module("rust", file, true),
        ));
    }
    for (dir, roots) in bare {
        unit(texts, boundary, dir, roots, bounds, &mut out);
    }
    out
}

/// One crate, or the roots of one directory outside every package: walks the
/// roots and adds their names and reaches to `out`.
fn unit(
    texts: &HashMap<&str, &str>,
    boundary: &dyn Fn(&str) -> bool,
    dir: &str,
    roots: Vec<(String, Vec<String>)>,
    bounds: Bounds,
    out: &mut Layout,
) {
    // Every root walks on its own: a file reached from two roots keeps both
    // reaches, and each one's children are reached from it. `cut` records that
    // a limit left some root or child unwalked: then no file of this crate
    // gets a reach, since a shared file could link as if its roots agreed.
    let mut visits = Vec::new();
    let mut roots_seen = HashSet::new();
    let mut cut = false;
    for (path, module) in roots {
        if visits.len() >= bounds.files {
            cut = true;
            break;
        }
        if !within(dir, &path)
            || !texts.contains_key(path.as_str())
            || !roots_seen.insert(path.clone())
        {
            continue;
        }
        let frame = Frame {
            path: path.clone(),
            module,
            relative: Vec::new(),
            owner: true,
            depth: 0,
        };
        cut |= walk(texts, boundary, dir, &path, frame, &mut visits, bounds);
    }
    // The name of a file is the module of its first reach (WP-21). Two files
    // can reach one module path when `#[cfg]` variants each declare `mod x`
    // with a `#[path]` (every variant is taken): one name cannot be given to
    // both, so a name is kept only where no other file of the crate holds it.
    // A file that loses it keeps its conventional name, unique by its path,
    // and an import that reaches the shared name finds two targets and does
    // not link.
    let mut first: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for v in &visits {
        first
            .entry(v.file.clone())
            .or_insert_with(|| v.module.clone());
    }
    let mut conventional: HashMap<Vec<String>, &str> = HashMap::new();
    for path in texts.keys().filter(|p| within(dir, p)) {
        conventional.insert(
            cid::conventional_module("rust", crate_relative(dir, path), true),
            path,
        );
    }
    let mut taken: BTreeMap<Vec<String>, String> = BTreeMap::new();
    for (path, module) in first {
        let own = cid::conventional_module("rust", crate_relative(dir, &path), true);
        if module == own {
            continue;
        }
        let held_by_other = conventional
            .get(&module)
            .is_some_and(|other| *other != path.as_str());
        if held_by_other || taken.contains_key(&module) {
            continue;
        }
        taken.insert(module.clone(), path.clone());
        out.names.insert(path, module);
    }
    if cut {
        return;
    }
    for v in visits {
        out.tree.entry(v.file).or_default().push(v.reach);
    }
}

/// A file the walk visits: its path, its module path, whether it owns its
/// directory (`mod.rs`, a crate root, a file loaded by `#[path]`), its depth,
/// and the module path relative to the root that reached it.
struct Frame {
    path: String,
    module: Vec<String>,
    relative: Vec<String>,
    owner: bool,
    depth: usize,
}

/// One visit: a file, the reach it was made by, and its module path.
struct Visit {
    file: String,
    reach: Reach,
    module: Vec<String>,
}

/// Walks the modules one root reaches. Each file is visited once per root.
/// Returns true when a limit left a module declaration unwalked.
fn walk(
    texts: &HashMap<&str, &str>,
    boundary: &dyn Fn(&str) -> bool,
    dir: &str,
    root: &str,
    start: Frame,
    visits: &mut Vec<Visit>,
    bounds: Bounds,
) -> bool {
    let mut cut = false;
    let mut seen = HashSet::from([start.path.clone()]);
    let mut queue = VecDeque::from([start]);
    while let Some(frame) = queue.pop_front() {
        visits.push(Visit {
            file: frame.path.clone(),
            reach: Reach {
                root: root.to_string(),
                relative: frame.relative.clone(),
            },
            module: frame.module.clone(),
        });
        let Some(text) = texts.get(frame.path.as_str()) else {
            continue;
        };
        let Some(decls) = declarations_of(text) else {
            continue;
        };
        if frame.depth >= bounds.depth {
            cut |= !decls.is_empty();
            continue;
        }
        // Where the children of this file live: the directory of a file that
        // owns its directory, else a directory named after the file.
        let base = if frame.owner {
            Some(parent(&frame.path).to_string())
        } else {
            join(parent(&frame.path), stem(&frame.path))
        };
        let Some(base) = base else {
            continue;
        };
        for decl in decls.iter() {
            if visits.len() + queue.len() >= bounds.files {
                cut = true;
                break;
            }
            let inline_dir = join(&base, &decl.inline.join("/"));
            let (target, owner) = match &decl.path {
                PathAttr::Malformed => continue,
                PathAttr::Path(p) => {
                    let from = if decl.inline.is_empty() {
                        Some(parent(&frame.path).to_string())
                    } else {
                        inline_dir.clone()
                    };
                    (from.and_then(|from| join(&from, p)), true)
                }
                PathAttr::None => match &inline_dir {
                    Some(d) => (conventional_child(texts, d, &decl.name), false),
                    None => (None, false),
                },
            };
            let Some(target) = target else {
                continue;
            };
            if !within(dir, &target)
                || !texts.contains_key(target.as_str())
                || seen.contains(&target)
                || crosses_package(dir, &target, boundary)
            {
                continue;
            }
            let mut module = frame.module.clone();
            module.extend(decl.inline.iter().cloned());
            module.push(decl.name.clone());
            let mut relative = frame.relative.clone();
            relative.extend(decl.inline.iter().cloned());
            relative.push(decl.name.clone());
            let owner = owner || target.rsplit('/').next() == Some("mod.rs");
            seen.insert(target.clone());
            queue.push_back(Frame {
                path: target,
                module,
                relative,
                owner,
                depth: frame.depth + 1,
            });
        }
    }
    cut
}

/// Declarations memoised by the hash of the text they were read from: a
/// file's declarations depend on nothing else, so a save parses only the file
/// it changed. The memo is bounded; a full memo starts again.
type DeclMemo = Mutex<HashMap<[u8; 32], Arc<Vec<Decl>>>>;
static DECL_MEMO: OnceLock<DeclMemo> = OnceLock::new();
const MAX_MEMO_FILES: usize = 65_536;

fn declarations_of(text: &str) -> Option<Arc<Vec<Decl>>> {
    let key = *blake3::hash(text.as_bytes()).as_bytes();
    let memo = DECL_MEMO.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(found) = memo.lock().ok()?.get(&key) {
        return Some(found.clone());
    }
    let parsed = cid::parse("rust", text, &mut Budget::new()).ok()?;
    let mut decls = Vec::new();
    declarations(parsed.root_node(), text, &mut Vec::new(), &mut decls);
    let decls = Arc::new(decls);
    let mut memo = memo.lock().ok()?;
    if memo.len() >= MAX_MEMO_FILES {
        memo.clear();
    }
    memo.insert(key, decls.clone());
    Some(decls)
}

/// The `mod name;` declarations of a file, with the inline modules they sit in.
struct Decl {
    name: String,
    inline: Vec<String>,
    path: PathAttr,
}

enum PathAttr {
    None,
    Path(String),
    /// A `#[path]` this reader does not understand: the module is not followed.
    Malformed,
}

fn declarations(node: Syntax, src: &str, inline: &mut Vec<String>, out: &mut Vec<Decl>) {
    match node.kind() {
        "source_file" | "declaration_list" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                declarations(child, src, inline, out);
            }
        }
        "mod_item" => {
            let Some(name) = node.child_by_field_name("name") else {
                return;
            };
            let name = raw_name(text(name, src));
            match node.child_by_field_name("body") {
                // Past MAX_DEPTH nested inline modules, nothing is read: the
                // recursion stays bounded whatever the file contains.
                Some(_) if inline.len() >= MAX_DEPTH => {}
                Some(body) => {
                    inline.push(name);
                    declarations(body, src, inline, out);
                    inline.pop();
                }
                None => out.push(Decl {
                    name,
                    inline: inline.clone(),
                    path: path_attribute(node, src),
                }),
            }
        }
        _ => {}
    }
}

/// The `#[path]` attribute on a `mod` declaration. tree-sitter-rust keeps a
/// item's attributes inside the item, as an `attributes` child.
fn path_attribute(node: Syntax, src: &str) -> PathAttr {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() != "attributes" {
            continue;
        }
        let mut inner = child.walk();
        for attr in child.named_children(&mut inner) {
            if attr.kind() != "attribute_item" {
                continue;
            }
            match parse_path_attribute(text(attr, src)) {
                None => {}
                Some(Some(path)) => return PathAttr::Path(path),
                Some(None) => return PathAttr::Malformed,
            }
        }
    }
    PathAttr::None
}

/// `None`: not a `path` attribute. `Some(None)`: one with a value this reader
/// does not take (no string, an escape). `Some(Some(p))`: the path `p`.
fn parse_path_attribute(attr: &str) -> Option<Option<String>> {
    let inner = attr.strip_prefix("#[")?.strip_suffix(']')?.trim();
    let rest = inner.strip_prefix("path")?;
    let Some(rest) = rest.trim_start().strip_prefix('=') else {
        return Some(None);
    };
    let Some(value) = rest
        .trim()
        .strip_prefix('"')
        .and_then(|r| r.strip_suffix('"'))
    else {
        return Some(None);
    };
    if value.is_empty() || value.contains(['"', '\\']) {
        return Some(None);
    }
    Some(Some(value.to_string()))
}

/// The file a `mod name;` names inside `dir`: `dir/name.rs` or `dir/name/mod.rs`,
/// and only one of them.
fn conventional_child(texts: &HashMap<&str, &str>, dir: &str, name: &str) -> Option<String> {
    let file = join(dir, &format!("{name}.rs"))?;
    let owned = join(dir, &format!("{name}/mod.rs"))?;
    match (
        texts.contains_key(file.as_str()),
        texts.contains_key(owned.as_str()),
    ) {
        (true, false) => Some(file),
        (false, true) => Some(owned),
        _ => None,
    }
}

/// The roots a crate's manifest names. The library is the package root; a
/// binary is `["bin", name]`, as `src/bin/<name>.rs` gets from its location,
/// except `src/main.rs`, the package's default binary, which stays the root.
fn manifest_roots(dir: &str, manifest: &toml::Value) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let lib = manifest
        .get("lib")
        .and_then(|l| l.get("path"))
        .and_then(toml::Value::as_str)
        .unwrap_or("src/lib.rs");
    if let Some(path) = join(dir, lib) {
        out.push((path, Vec::new()));
    }
    for bin in manifest
        .get("bin")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(name) = bin.get("name").and_then(toml::Value::as_str) else {
            continue;
        };
        let path = bin
            .get("path")
            .and_then(toml::Value::as_str)
            .map_or_else(|| format!("src/bin/{name}.rs"), str::to_string);
        let module = if path == "src/main.rs" {
            Vec::new()
        } else {
            vec!["bin".to_string(), name.to_string()]
        };
        if let Some(path) = join(dir, &path) {
            out.push((path, module));
        }
    }
    out
}

/// Whether a crate-relative path is a crate root by Cargo's conventions: the
/// library and binaries of `src/`, and each integration test, example and
/// bench target (`tests/x.rs`, `tests/x/main.rs`). A `tests/x/mod.rs` is not one.
fn conventional_root(rel: &str) -> bool {
    if rel == "src/main.rs" || rel == "src/lib.rs" {
        return true;
    }
    let parts: Vec<&str> = rel.split('/').collect();
    match parts.as_slice() {
        ["src", "bin", rest @ ..] | ["tests" | "examples" | "benches", rest @ ..] => match rest {
            [file] => file.ends_with(".rs"),
            [_, "main.rs"] => true,
            _ => false,
        },
        _ => false,
    }
}

/// The path of `path` inside the crate at `dir`. A path outside it is returned
/// whole: a manifest target may point anywhere, and such a root is dropped.
fn crate_relative<'a>(dir: &str, path: &'a str) -> &'a str {
    if dir.is_empty() {
        path
    } else {
        path.strip_prefix(dir)
            .and_then(|r| r.strip_prefix('/'))
            .unwrap_or(path)
    }
}

fn within(dir: &str, path: &str) -> bool {
    dir.is_empty() || path.starts_with(&format!("{dir}/"))
}

/// Whether a directory between the crate (`dir`, not included) and `path` holds
/// a `Cargo.toml`: another package, which the walk does not enter.
fn crosses_package(dir: &str, path: &str, boundary: &dyn Fn(&str) -> bool) -> bool {
    let mut at = parent(path);
    while at != dir && !at.is_empty() {
        if boundary(at) {
            return true;
        }
        at = parent(at);
    }
    false
}

fn package_name(manifest: &toml::Value) -> Option<&str> {
    manifest.get("package")?.get("name")?.as_str()
}

/// The folder-relative directory of `path` (`""` for the folder itself).
fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// `a.rs` → `a`.
fn stem(path: &str) -> &str {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.strip_suffix(".rs").unwrap_or(file)
}

/// Joins `rel` onto `base` and normalises it. None when it leaves the folder,
/// is absolute, or contains a backslash.
fn join(base: &str, rel: &str) -> Option<String> {
    if rel.starts_with('/') || rel.contains('\\') {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in base.split('/').chain(rel.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

fn raw_name(name: &str) -> String {
    name.strip_prefix("r#").unwrap_or(name).to_string()
}

fn text<'a>(node: Syntax, src: &'a str) -> &'a str {
    &src[node.start_byte()..node.end_byte()]
}

/// The overrides as one record per file, for the store. Paths with a tab or a
/// line break are not recorded: such a file keeps its conventional module.
pub(super) fn encode(overrides: &Overrides) -> Vec<u8> {
    let mut out = String::new();
    for (path, module) in overrides {
        if path.contains(['\t', '\n']) {
            continue;
        }
        out.push_str(path);
        out.push('\t');
        out.push_str(&module.join(&SEGMENT_SEP.to_string()));
        out.push('\n');
    }
    out.into_bytes()
}

/// Reads what `encode` wrote. Missing or unreadable records are no overrides.
pub(super) fn decode(bytes: &[u8]) -> Overrides {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter_map(|line| {
            let (path, module) = line.split_once('\t')?;
            let module = if module.is_empty() {
                Vec::new()
            } else {
                module.split(SEGMENT_SEP).map(str::to_string).collect()
            };
            Some((path.to_string(), module))
        })
        .collect()
}

/// The files whose override differs between two resolutions, or is added or removed.
pub(super) fn changed(previous: &Overrides, next: &Overrides) -> BTreeSet<String> {
    previous
        .keys()
        .chain(next.keys())
        .filter(|path| previous.get(*path) != next.get(*path))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(files: &[(&str, &str)], manifests: &[(&str, &str)]) -> Overrides {
        let texts: HashMap<&str, &str> = files.iter().copied().collect();
        let manifests: HashMap<&str, toml::Value> = manifests
            .iter()
            .map(|(dir, text)| (*dir, text.parse().unwrap()))
            .collect();
        resolve(&texts, &|dir| manifests.get(dir).cloned(), &|dir| {
            manifests.contains_key(dir)
        })
        .names
    }

    fn module(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    const DEMO: &str = "[package]\nname = \"demo\"\n";

    /// A crate that a limit cuts keeps its names but gets no reach: a shared file
    /// could otherwise link as if its roots agreed. The crate beside it, not cut,
    /// keeps its reaches.
    #[test]
    fn a_crate_cut_by_a_limit_gets_no_reach() {
        let files: HashMap<&str, &str> = [
            ("cut/src/lib.rs", "mod a;\nmod b;\nmod c;\n"),
            ("cut/src/a.rs", ""),
            ("cut/src/b.rs", ""),
            ("cut/src/c.rs", ""),
            ("whole/src/lib.rs", "mod d;\n"),
            ("whole/src/d.rs", ""),
        ]
        .into_iter()
        .collect();
        let manifests: HashMap<&str, toml::Value> = [
            ("cut", DEMO.parse().unwrap()),
            ("whole", DEMO.parse().unwrap()),
        ]
        .into_iter()
        .collect();
        // Three visits fit in a crate; a crate with four files and modules does not.
        let layout = resolve_bounded(
            &files,
            &|dir| manifests.get(dir).cloned(),
            &|dir| manifests.contains_key(dir),
            Bounds {
                files: 3,
                depth: MAX_DEPTH,
            },
        );
        assert!(
            layout.tree.keys().all(|f| !f.starts_with("cut/")),
            "a cut crate must not have reaches: {:?}",
            layout.tree.keys().collect::<Vec<_>>()
        );
        assert!(
            layout.tree.contains_key("whole/src/d.rs"),
            "{:?}",
            layout.tree
        );
        assert!(
            layout.tree.contains_key("whole/src/lib.rs"),
            "{:?}",
            layout.tree
        );
    }

    /// The depth limit cuts a crate the same way, once a module below it is
    /// declared and not walked.
    #[test]
    fn the_depth_limit_cuts_a_crate_too() {
        let files: HashMap<&str, &str> = [
            ("deep/src/lib.rs", "mod a;\n"),
            ("deep/src/a.rs", "mod b;\n"),
            ("deep/src/a/b.rs", ""),
        ]
        .into_iter()
        .collect();
        let manifests: HashMap<&str, toml::Value> =
            [("deep", DEMO.parse().unwrap())].into_iter().collect();
        let layout = resolve_bounded(
            &files,
            &|dir| manifests.get(dir).cloned(),
            &|dir| manifests.contains_key(dir),
            Bounds {
                files: MAX_TREE_FILES,
                depth: 1,
            },
        );
        assert!(layout.tree.is_empty(), "{:?}", layout.tree);
    }

    #[test]
    fn conventional_crate_has_no_overrides() {
        let out = run(
            &[
                ("src/lib.rs", "mod a;\nmod b;\n"),
                ("src/a.rs", "pub fn f() {}\n"),
                ("src/b/mod.rs", "mod c;\n"),
                ("src/b/c.rs", "pub fn g() {}\n"),
                ("src/bin/tool.rs", "mod a;\n"),
            ],
            &[("", DEMO)],
        );
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn path_attribute_names_the_file_by_its_attribute() {
        let out = run(
            &[
                ("src/lib.rs", "#[path = \"parts/odd.rs\"]\nmod renamed;\n"),
                ("src/parts/odd.rs", "pub fn f() {}\n"),
            ],
            &[("", DEMO)],
        );
        assert_eq!(
            out,
            Overrides::from([("src/parts/odd.rs".into(), module(&["renamed"]))])
        );
    }

    #[test]
    fn path_attribute_inside_an_inline_module() {
        let out = run(
            &[
                (
                    "src/lib.rs",
                    "mod outer {\n    #[path = \"other/x.rs\"]\n    mod inner;\n}\n",
                ),
                ("src/outer/other/x.rs", "pub fn f() {}\n"),
            ],
            &[("", DEMO)],
        );
        assert_eq!(
            out,
            Overrides::from([("src/outer/other/x.rs".into(), module(&["outer", "inner"]))])
        );
    }

    #[test]
    fn custom_binary_target_and_its_module_tree() {
        let out = run(
            &[
                ("tools/x.rs", "mod helper;\n"),
                ("tools/helper.rs", "pub fn f() {}\n"),
            ],
            &[(
                "",
                "[package]\nname = \"demo\"\n[[bin]]\nname = \"x\"\npath = \"tools/x.rs\"\n",
            )],
        );
        assert_eq!(
            out,
            Overrides::from([
                ("tools/x.rs".into(), module(&["bin", "x"])),
                ("tools/helper.rs".into(), module(&["bin", "x", "helper"])),
            ])
        );
    }

    #[test]
    fn custom_library_path_is_the_package_root() {
        let out = run(
            &[
                ("core/entry.rs", "mod parts;\n"),
                ("core/parts.rs", "pub fn f() {}\n"),
            ],
            &[(
                "",
                "[package]\nname = \"demo\"\n[lib]\npath = \"core/entry.rs\"\n",
            )],
        );
        assert_eq!(
            out,
            Overrides::from([
                ("core/entry.rs".into(), Vec::new()),
                ("core/parts.rs".into(), module(&["parts"])),
            ])
        );
    }

    #[test]
    fn a_path_leaving_the_crate_is_not_followed() {
        let out = run(
            &[
                (
                    "pkg/src/lib.rs",
                    "#[path = \"../../outside.rs\"]\nmod out;\n",
                ),
                ("outside.rs", "pub fn f() {}\n"),
            ],
            &[("pkg", DEMO)],
        );
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn a_path_into_another_package_is_not_followed() {
        let out = run(
            &[
                (
                    "pkg/src/lib.rs",
                    "#[path = \"../../sub/lib2.rs\"]\nmod sub;\n",
                ),
                ("pkg/sub/lib2.rs", "pub fn f() {}\n"),
            ],
            &[("pkg", DEMO), ("pkg/sub", "[package]\nname = \"sub\"\n")],
        );
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn a_cycle_ends_the_walk() {
        let out = run(
            &[
                ("src/lib.rs", "#[path = \"lib.rs\"]\nmod again;\nmod a;\n"),
                ("src/a.rs", "mod a;\n"),
            ],
            &[("", DEMO)],
        );
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn an_unreadable_path_attribute_is_not_followed() {
        let out = run(
            &[
                ("src/lib.rs", "#[path = \"a\\\\b.rs\"]\nmod odd;\n"),
                ("src/a\\b.rs", "pub fn f() {}\n"),
            ],
            &[("", DEMO)],
        );
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn changing_a_mod_line_changes_the_file_it_names() {
        let before = run(
            &[
                ("src/lib.rs", "mod parts;\n"),
                ("src/parts/odd.rs", "pub fn f() {}\n"),
            ],
            &[("", DEMO)],
        );
        let after = run(
            &[
                ("src/lib.rs", "#[path = \"parts/odd.rs\"]\nmod parts;\n"),
                ("src/parts/odd.rs", "pub fn f() {}\n"),
            ],
            &[("", DEMO)],
        );
        assert!(before.is_empty());
        assert_eq!(
            changed(&before, &after),
            BTreeSet::from(["src/parts/odd.rs".to_string()])
        );
    }

    #[test]
    fn changing_a_manifest_changes_the_files_of_its_target() {
        let before = run(&[("tools/x.rs", "pub fn f() {}\n")], &[("", DEMO)]);
        let after = run(
            &[("tools/x.rs", "pub fn f() {}\n")],
            &[(
                "",
                "[package]\nname = \"demo\"\n[[bin]]\nname = \"x\"\npath = \"tools/x.rs\"\n",
            )],
        );
        assert_eq!(
            changed(&before, &after),
            BTreeSet::from(["tools/x.rs".to_string()])
        );
        assert_eq!(after["tools/x.rs"], module(&["bin", "x"]));
    }

    #[test]
    fn the_record_round_trips() {
        let overrides = Overrides::from([
            ("src/lib.rs".into(), Vec::new()),
            ("src/outer/x.rs".into(), module(&["outer", "inner"])),
        ]);
        assert_eq!(decode(&encode(&overrides)), overrides);
        assert!(decode(b"").is_empty());
    }

    #[test]
    fn deep_inline_nesting_stops_at_the_depth_bound() {
        // Far deeper than MAX_DEPTH, with a `mod` at the top and one at the
        // bottom. Only the top one is read; the walk must not recurse through
        // the nesting, so a small stack is enough.
        let depth = 1_000;
        let mut text = String::from("mod shallow;\n");
        for i in 0..depth {
            text.push_str(&format!("mod m{i} {{\n"));
        }
        text.push_str("mod leaf;\n");
        for _ in 0..depth {
            text.push_str("}\n");
        }
        let names = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                declarations_of(&text)
                    .map(|found| found.iter().map(|d| d.name.clone()).collect::<Vec<_>>())
            })
            .expect("spawn")
            .join()
            .expect("no stack overflow");
        assert_eq!(names, Some(vec!["shallow".to_string()]));
    }
}
