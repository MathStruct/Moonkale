//! The interface Moonkale's `sources/sophia` adapter wraps (SPEC-004). It
//! speaks in its own small types (keys, node and edge views, text with
//! versions, diagnostics) that hold no Moonkale, driver or async types, so
//! the adapter is a thin translation and works with every backend. See
//! `sophia_interface.md`.
//!
//! Mapping to Moonkale ids: `Key::Content(d)` → `NodeId::from_content(d)`;
//! `Key::Derived(s)` → `NodeId::derive(source, s)`.

mod edit;
mod generic_text;
pub mod profiles;
mod propose;
mod text_comments;

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use sophia_hash::{Digest, Record};
use sophia_store::{Backend, NameEntry, NamespaceComments, ReadTx, Store, StoreError, Target};
use sophialang_core::{Body, definition_of};
use sophialang_syntax::{Env, Found, Profile, ToPrint};

pub use edit::{EditError, Written};
pub use propose::TextProposal;
pub use sophialang_syntax::{Diagnostic, Severity, Span};

/// A node's kind and label: what `describe` gives, and `node` gives too.
pub type Head = (String, String);

/// A node's identity, as Moonkale derives it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    /// `NodeId::from_content(digest)`: definitions, nominal entities, annotations.
    Content(Digest),
    /// `NodeId::derive(source, key)`: `ns:<path>`, `name:<path>`, `lineage:<hex>`, `settings`.
    Derived(String),
}

impl Key {
    pub fn ns(path: &str) -> Key {
        Key::Derived(format!("ns:{path}"))
    }
    pub fn name(path: &str) -> Key {
        Key::Derived(format!("name:{path}"))
    }
    pub fn settings() -> Key {
        Key::Derived("settings".into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Prop {
    Text(String),
    Int(i64),
    Bool(bool),
}

/// A generated file of sophialang definitions (SPEC-010 §4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedFile {
    pub namespace: String,
    pub text: String,
    /// (name, start, end) in `text`; the names of one recursive group
    /// share its span.
    pub spans: Vec<(String, u32, u32)>,
    /// Changes when any exported name's text token does.
    pub token: u64,
    /// (name, the exported name it is identical to): a second name of a
    /// recursive group's member, which the text cannot define again
    /// (sophialang has no alias syntax). Moonkale keeps it with the marker.
    pub aliases: Vec<(String, String)>,
    /// Sophialang names of the namespace that `text` does not define, and
    /// why, in name order. Names that a file lays out and foreign records are
    /// not listed: other files hold them.
    pub left_out: Vec<(String, LeftOut)>,
}

/// Why an export does not define a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeftOut {
    /// A nominal entity without a signature: sophialang has no text for it.
    NoText,
    /// Its recursive group has members without a name in the namespace, or
    /// with a name a file lays out.
    SplitGroup,
    /// Its printed text would not read back as the same definition, for the
    /// given reason. The text shows its core form in comments.
    NotReadBack(String),
}

impl std::fmt::Display for LeftOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LeftOut::NoText => f.write_str("it has no signature, so it has no text"),
            LeftOut::SplitGroup => {
                f.write_str("its recursive group is not wholly in this namespace")
            }
            LeftOut::NotReadBack(why) => write!(f, "its text would not read back: {why}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeView {
    pub key: Key,
    /// `Directory`, `Name`, `Definition`, `Annotation`, `sophia:Lineage`, `sophia:Settings`.
    pub kind: String,
    pub label: String,
    pub props: Vec<(String, Prop)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EdgeView {
    pub from: Key,
    pub to: Key,
    /// Shared: `Contains`, `Names`, `References`, `Calls`, `Tests`, `MethodOf`,
    /// `TypeOf`, `Annotates`. Sophia's own: `sophia:Supersedes`, `sophia:InLineage`.
    pub kind: String,
    pub props: Vec<(String, Prop)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Subgraph {
    pub nodes: Vec<NodeView>,
    pub edges: Vec<EdgeView>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Out,
    In,
    Both,
}

/// What a change in the log affected (SPEC-004 §6).
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub seq: u64,
    pub op: String,
    pub keys: Vec<Key>,
    /// A rendering-profile change: every definition's text may have changed.
    pub reprint_all: bool,
}

/// How risky a text query is, for Moonkale's policy (`Source::classify`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    ReadOnly,
    Unsupported,
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// A Sophia store opened for one reader.
pub struct Interface<B: Backend> {
    store: Store<B>,
    reader: String,
}

/// Moonkale's `/` paths ↔ Sophia's dotted paths (SPEC-004 §3).
pub fn path_from_moonkale(p: &str) -> String {
    p.trim_matches('/').replace('/', ".")
}

pub fn path_to_moonkale(p: &str) -> String {
    sophialang_syntax::split_path(p).join("/")
}

fn parent_ns(path: &str) -> &str {
    let segs = sophialang_syntax::split_path(path);
    if segs.len() <= 1 {
        ""
    } else {
        &path[..path.len() - segs.last().unwrap().len() - 1]
    }
}

fn last_segment(path: &str) -> &str {
    sophialang_syntax::split_path(path)
        .last()
        .copied()
        .unwrap_or(path)
}

impl<B: Backend + Sync> Interface<B> {
    /// Opens a store for a reader (SPEC-004 §4: the reader is given once).
    /// Writes the built-in rendering profiles if they are missing.
    pub fn open(backend: B, reader: impl Into<String>) -> Result<Self> {
        let store = Store::new(backend).with_actor("sophia-interface");
        profiles::ensure_built_ins(&store)?;
        Ok(Interface {
            store,
            reader: reader.into(),
        })
    }

    /// Opens without writing anything: no built-in profiles are added
    /// (missing ones read as Julia's). For a read-only backend, such as
    /// `Sqlite::from_bytes` in the web client (SPEC-009 §4).
    pub fn open_read_only(backend: B, reader: impl Into<String>) -> Self {
        Interface {
            store: Store::new(backend).with_actor("sophia-interface"),
            reader: reader.into(),
        }
    }

    pub fn store(&self) -> &Store<B> {
        &self.store
    }

    pub fn reader(&self) -> &str {
        &self.reader
    }

    pub fn root(&self) -> Key {
        Key::ns("")
    }

    pub fn profile_for(&self, ns: &str, lang: &str) -> Result<Profile> {
        let name = profiles::profile_name_for(&self.store, &self.reader, ns, lang)?;
        profiles::profile(&self.store, &name)
    }

    // ---- nodes ----

    // Kinds and labels are given by these constants and helpers only, so the
    // views (`node_in`) and `describe` (`head_in`) cannot drift apart.
    const KIND_DEFINITION: &'static str = "Definition";
    const KIND_ANNOTATION: &'static str = "Annotation";
    const KIND_NAME: &'static str = "Name";
    const KIND_DIRECTORY: &'static str = "Directory";
    const KIND_LINEAGE: &'static str = "sophia:Lineage";
    const KIND_SETTINGS: &'static str = "sophia:Settings";
    const LABEL_SETTINGS: &'static str = "rendering profile";

    fn name_label(path: &str) -> String {
        last_segment(path).to_string()
    }

    fn namespace_label(path: &str) -> String {
        if path.is_empty() {
            "/".to_string()
        } else {
            Self::name_label(path)
        }
    }

    fn definition_label(tx: &dyn ReadTx, r: &Record) -> Result<String> {
        let names = tx.names_of(&r.id)?;
        Ok(names
            .first()
            .map(|n| Self::name_label(&n.path))
            .unwrap_or_else(|| r.id.short(12)))
    }

    fn nominal_label(tx: &dyn ReadTx, id: &Digest, label: &str) -> Result<String> {
        let names = tx.names_of(id)?;
        Ok(names
            .first()
            .map(|n| Self::name_label(&n.path))
            .unwrap_or_else(|| label.to_string()))
    }

    fn lineage_label(l: &Digest) -> String {
        format!("lineage {}", l.short(8))
    }

    fn definition_view(&self, tx: &dyn ReadTx, r: &Record) -> Result<NodeView> {
        let label = Self::definition_label(tx, r)?;
        let def_kind = match r.kind.as_str() {
            "method" => "function",
            "data" | "layout" => "type",
            other => other,
        };
        Ok(NodeView {
            key: Key::Content(r.id),
            kind: Self::KIND_DEFINITION.into(),
            label,
            props: vec![
                ("def_kind".into(), Prop::Text(def_kind.into())),
                ("sophialang_kind".into(), Prop::Text(r.kind.clone())),
                ("lang".into(), Prop::Text(r.lang.clone())),
                (
                    "frontend".into(),
                    Prop::Text(r.normaliser.split('@').next().unwrap_or("").into()),
                ),
                (
                    "frontend_version".into(),
                    Prop::Text(r.normaliser.split('@').nth(1).unwrap_or("").into()),
                ),
                ("content_id".into(), Prop::Text(r.id.to_hex())),
                ("component".into(), Prop::Text(r.component.to_hex())),
                ("component_index".into(), Prop::Int(r.index as i64)),
                ("component_size".into(), Prop::Int(r.component_size as i64)),
                ("status".into(), Prop::Text(r.status.as_str().into())),
            ],
        })
    }

    fn nominal_view(&self, tx: &dyn ReadTx, id: &Digest) -> Result<Option<NodeView>> {
        let Some(n) = tx.nominal(id)? else {
            return Ok(None);
        };
        let def_kind = match n.kind.as_str() {
            "generic" => "sophialang:GenericFunction",
            "relation" => "sophialang:relation",
            "abstract" => "interface",
            _ => "type",
        };
        Ok(Some(NodeView {
            key: Key::Content(*id),
            kind: Self::KIND_DEFINITION.into(),
            label: Self::nominal_label(tx, id, &n.label)?,
            props: vec![
                ("def_kind".into(), Prop::Text(def_kind.into())),
                ("nominal".into(), Prop::Bool(true)),
                ("lang".into(), Prop::Text(n.lang.clone())),
                ("relation_version".into(), Prop::Int(n.version as i64)),
            ],
        }))
    }

    /// The status an annotation shows: its stored word, `unknown` where there
    /// is none.
    fn annotation_status(a: &sophia_store::Annotation) -> &str {
        match a.status.as_str() {
            "" => "unknown",
            s => s,
        }
    }

    /// The subjects an annotation shows, by name or short id; whether a later
    /// version replaced one of them; and the names of those later versions.
    /// `annotation_view` and `annotation_label` both use this, so they agree.
    fn annotation_subjects(
        tx: &dyn ReadTx,
        a: &sophia_store::Annotation,
    ) -> Result<(Vec<String>, bool, BTreeSet<String>)> {
        let mut subjects = Vec::new();
        let mut earlier = BTreeSet::new();
        let mut superseded = false;
        for d in a.subjects.iter().take(SUBJECTS) {
            let names = tx.names_of(d)?;
            if let Some(n) = names.first() {
                subjects.push(n.path.clone());
                continue;
            }
            subjects.push(d.short(8));
            if let Some(later) = Self::later_version(tx, d)? {
                superseded = true;
                earlier.extend(later);
            }
        }
        if a.subjects.len() > SUBJECTS {
            subjects.push(format!("+{}", a.subjects.len() - SUBJECTS));
        }
        Ok((subjects, superseded, earlier))
    }

    /// The label of an annotation: its kind, its status, and its id's short form.
    fn annotation_text(a: &sophia_store::Annotation, status: &str, superseded: bool) -> String {
        let later = if superseded { ", earlier version" } else { "" };
        format!("{} ({status}{later}) {}", a.kind, a.id.short(8))
    }

    /// The label `node` gives an annotation, without its properties.
    fn annotation_label(tx: &dyn ReadTx, a: &sophia_store::Annotation) -> Result<String> {
        let (_, superseded, _) = Self::annotation_subjects(tx, a)?;
        Ok(Self::annotation_text(
            a,
            Self::annotation_status(a),
            superseded,
        ))
    }

    /// An annotation (SPEC-004 §2): Moonkale's `Annotation` node, with
    /// Sophia's kind and status as properties. Its payload stays in the store.
    ///
    /// - `status` is the stored word, `unknown` where there is none.
    /// - A status that says a check ran (`checked`, `failed`, `tested`) comes
    ///   with `checker` and `checker_version`; on any other, the same name is
    ///   only who claimed it: `asserted_by`.
    /// - `subjects` are the versions it is about, by name or short id.
    /// - `superseded` (with `earlier_version_of` where a later version has a
    ///   name) says one of them has no name now and a later version replaced
    ///   it. The claim still holds of the version it was made about.
    fn annotation_view(&self, tx: &dyn ReadTx, a: &sophia_store::Annotation) -> Result<NodeView> {
        let status = Self::annotation_status(a);
        let mut props = vec![
            ("sophia_kind".into(), Prop::Text(a.kind.clone())),
            ("status".into(), Prop::Text(status.into())),
        ];
        let checked = matches!(status, "checked" | "failed" | "tested");
        if let Some(c) = &a.checker {
            let key = if checked { "checker" } else { "asserted_by" };
            props.push((key.into(), Prop::Text(c.clone())));
        }
        if let (true, Some(v)) = (checked, &a.checker_version) {
            props.push(("checker_version".into(), Prop::Text(v.clone())));
        }
        let (subjects, superseded, earlier) = Self::annotation_subjects(tx, a)?;
        props.push(("subjects".into(), Prop::Text(subjects.join(", "))));
        if superseded {
            props.push(("superseded".into(), Prop::Bool(true)));
            if !earlier.is_empty() {
                let names = earlier.into_iter().collect::<Vec<_>>().join(", ");
                props.push(("earlier_version_of".into(), Prop::Text(names)));
            }
        }
        Ok(NodeView {
            key: Key::Content(a.id),
            kind: Self::KIND_ANNOTATION.into(),
            label: Self::annotation_text(a, status, superseded),
            props,
        })
    }

    /// Whether a later version replaced `d`, and if so the name of the
    /// nearest later one that has a name. A definition that only lost its
    /// name was not replaced.
    fn later_version(tx: &dyn ReadTx, d: &Digest) -> Result<Option<Option<String>>> {
        let mut superseded = false;
        for lineage in tx.lineages_of(d)? {
            let entries = tx.lineage(&lineage)?;
            let mut next: HashMap<Digest, Vec<Digest>> = HashMap::new();
            for e in &entries {
                if let Some(old) = e.supersedes {
                    next.entry(old).or_default().push(e.id);
                }
            }
            let mut queue = VecDeque::from([*d]);
            let mut seen = HashSet::from([*d]);
            while let Some(old) = queue.pop_front() {
                for new in next.get(&old).into_iter().flatten() {
                    if !seen.insert(*new) {
                        continue;
                    }
                    superseded = true;
                    if let Some(n) = tx.names_of(new)?.first() {
                        return Ok(Some(Some(n.path.clone())));
                    }
                    queue.push_back(*new);
                }
            }
        }
        Ok(superseded.then_some(None))
    }

    fn name_view(n: &NameEntry) -> NodeView {
        NodeView {
            key: Key::name(&n.path),
            kind: Self::KIND_NAME.into(),
            label: Self::name_label(&n.path),
            props: vec![
                ("path".into(), Prop::Text(n.path.clone())),
                (
                    "visibility".into(),
                    Prop::Text(n.visibility.as_str().into()),
                ),
                ("version".into(), Prop::Int(n.seq as i64)),
            ],
        }
    }

    fn namespace_view(path: &str) -> NodeView {
        NodeView {
            key: Key::ns(path),
            kind: Self::KIND_DIRECTORY.into(),
            label: Self::namespace_label(path),
            props: vec![("path".into(), Prop::Text(path.into()))],
        }
    }

    fn namespace_exists(&self, tx: &dyn ReadTx, path: &str) -> Result<bool> {
        Ok(path.is_empty()
            || tx.meta(&format!("ns/{path}"))?.is_some()
            || !tx.names_under(path, 2)?.iter().all(|n| n.path == path))
    }

    pub fn node(&self, key: &Key) -> Result<Option<NodeView>> {
        self.store.read(|tx| self.node_in(tx, key))
    }

    /// The kind and label `node` gives each key, all read in one transaction,
    /// so they see one state of the store. Each key keeps its own result: a
    /// failed read of one key does not fail the others. The outer error is
    /// the transaction's.
    pub fn describe(&self, keys: &[Key]) -> Result<Vec<Result<Option<Head>>>> {
        self.store.read(|tx| {
            Ok(keys
                .iter()
                .map(|key| self.head_in(tx, key))
                .collect::<Vec<_>>())
        })
    }

    fn node_in(&self, tx: &dyn ReadTx, key: &Key) -> Result<Option<NodeView>> {
        match key {
            Key::Content(d) => {
                if let Some(r) = tx.record(d)? {
                    return Ok(Some(self.definition_view(tx, &r)?));
                }
                if let Some(a) = tx.annotation(d)? {
                    return Ok(Some(self.annotation_view(tx, &a)?));
                }
                self.nominal_view(tx, d)
            }
            Key::Derived(s) => {
                if let Some(path) = s.strip_prefix("ns:") {
                    if !self.namespace_exists(tx, path)? {
                        return Ok(None);
                    }
                    return Ok(Some(Self::namespace_view(path)));
                }
                if let Some(path) = s.strip_prefix("name:") {
                    return Ok(tx.name(path)?.map(|n| Self::name_view(&n)));
                }
                if let Some(hex) = s.strip_prefix("lineage:") {
                    let Ok(l) = hex.parse::<Digest>() else {
                        return Ok(None);
                    };
                    let entries = tx.lineage(&l)?;
                    if entries.is_empty() {
                        return Ok(None);
                    }
                    return Ok(Some(NodeView {
                        key: key.clone(),
                        kind: Self::KIND_LINEAGE.into(),
                        label: Self::lineage_label(&l),
                        props: vec![("length".into(), Prop::Int(entries.len() as i64))],
                    }));
                }
                if s == "settings" {
                    return Ok(Some(NodeView {
                        key: key.clone(),
                        kind: Self::KIND_SETTINGS.into(),
                        label: Self::LABEL_SETTINGS.into(),
                        props: vec![("reader".into(), Prop::Text(self.reader.clone()))],
                    }));
                }
                Ok(None)
            }
        }
    }

    /// The kind and label `node_in` gives a node, without building its
    /// properties. The same branches and helpers as `node_in`.
    fn head_in(&self, tx: &dyn ReadTx, key: &Key) -> Result<Option<Head>> {
        match key {
            Key::Content(d) => {
                if let Some(r) = tx.record(d)? {
                    let label = Self::definition_label(tx, &r)?;
                    return Ok(Some((Self::KIND_DEFINITION.into(), label)));
                }
                if let Some(a) = tx.annotation(d)? {
                    let label = Self::annotation_label(tx, &a)?;
                    return Ok(Some((Self::KIND_ANNOTATION.into(), label)));
                }
                match tx.nominal(d)? {
                    Some(n) => {
                        let label = Self::nominal_label(tx, d, &n.label)?;
                        Ok(Some((Self::KIND_DEFINITION.into(), label)))
                    }
                    None => Ok(None),
                }
            }
            Key::Derived(s) => {
                if let Some(path) = s.strip_prefix("ns:") {
                    if !self.namespace_exists(tx, path)? {
                        return Ok(None);
                    }
                    return Ok(Some((
                        Self::KIND_DIRECTORY.into(),
                        Self::namespace_label(path),
                    )));
                }
                if let Some(path) = s.strip_prefix("name:") {
                    return Ok(tx
                        .name(path)?
                        .map(|n| (Self::KIND_NAME.into(), Self::name_label(&n.path))));
                }
                if let Some(hex) = s.strip_prefix("lineage:") {
                    let Ok(l) = hex.parse::<Digest>() else {
                        return Ok(None);
                    };
                    if tx.lineage(&l)?.is_empty() {
                        return Ok(None);
                    }
                    return Ok(Some((Self::KIND_LINEAGE.into(), Self::lineage_label(&l))));
                }
                if s == "settings" {
                    return Ok(Some((
                        Self::KIND_SETTINGS.into(),
                        Self::LABEL_SETTINGS.into(),
                    )));
                }
                Ok(None)
            }
        }
    }

    /// Children (`Contains`): a namespace's sub-namespaces and names; the
    /// root also holds the settings node. Definitions have no children by
    /// default (SPEC-004 §2).
    pub fn children(&self, key: &Key) -> Result<Subgraph> {
        self.store.read(|tx| self.children_in(tx, key))
    }

    /// The direct children of the namespace whose names start with `base`
    /// ("" for the root, else `ns.`): its sub-namespaces that hold names,
    /// and its names, both sorted. A skip scan: names are read in batches
    /// along the name index, and on meeting a sub-namespace the scan starts
    /// again after it, so the cost grows with the number of children, not
    /// with the number of names below them.
    fn child_entries(tx: &dyn ReadTx, base: &str) -> Result<(Vec<String>, Vec<NameEntry>)> {
        const BATCH: usize = 512;
        let (mut subs, mut names) = (Vec::new(), Vec::new());
        let mut from = base.to_string();
        'scan: loop {
            let batch = tx.names_from(base, &from, BATCH)?;
            let full = batch.len() == BATCH;
            for n in batch {
                let rest = &n.path[base.len()..];
                let first = sophialang_syntax::split_path(rest)[0];
                if first.len() == rest.len() {
                    from = format!("{}\0", n.path);
                    names.push(n);
                } else {
                    // `.` + 1 = `/`: skips every path under `base.first.`.
                    let sub = format!("{base}{first}");
                    from = format!("{sub}/");
                    subs.push(sub);
                    continue 'scan;
                }
            }
            if !full {
                break;
            }
        }
        Ok((subs, names))
    }

    fn children_in(&self, tx: &dyn ReadTx, key: &Key) -> Result<Subgraph> {
        {
            let mut g = Subgraph::default();
            let Key::Derived(s) = key else { return Ok(g) };
            let Some(ns) = s.strip_prefix("ns:") else {
                return Ok(g);
            };
            let depth = if ns.is_empty() {
                0
            } else {
                sophialang_syntax::split_path(ns).len()
            };
            let base = if ns.is_empty() {
                String::new()
            } else {
                format!("{ns}.")
            };
            let (subs, names) = Self::child_entries(tx, &base)?;
            let mut subs: BTreeSet<String> = subs.into_iter().collect();
            for (k, _) in tx.meta_prefix(&format!("ns/{base}"))? {
                let p = &k[3..];
                if sophialang_syntax::split_path(p).len() == depth + 1 {
                    subs.insert(p.to_string());
                }
            }
            for sub in subs {
                let k = Key::ns(&sub);
                g.nodes.push(Self::namespace_view(&sub));
                g.edges.push(EdgeView {
                    from: key.clone(),
                    to: k,
                    kind: "Contains".into(),
                    props: vec![],
                });
            }
            for n in names {
                g.edges.push(EdgeView {
                    from: key.clone(),
                    to: Key::name(&n.path),
                    kind: "Contains".into(),
                    props: vec![],
                });
                g.nodes.push(Self::name_view(&n));
            }
            if ns.is_empty() {
                let k = Key::settings();
                g.nodes.push(self.node_in(tx, &k)?.expect("settings node"));
                g.edges.push(EdgeView {
                    from: key.clone(),
                    to: k,
                    kind: "Contains".into(),
                    props: vec![],
                });
            }
            Ok(g)
        }
    }

    /// Edges at one node, in a direction.
    fn edges_at(&self, tx: &dyn ReadTx, key: &Key, dir: Direction) -> Result<Vec<EdgeView>> {
        let out = matches!(dir, Direction::Out | Direction::Both);
        let inc = matches!(dir, Direction::In | Direction::Both);
        let mut v = Vec::new();
        let e = |from: Key, to: Key, kind: &str| EdgeView {
            from,
            to,
            kind: kind.into(),
            props: vec![],
        };
        match key {
            Key::Derived(s) if s.starts_with("name:") => {
                let path = &s[5..];
                if let Some(n) = tx.name(path)? {
                    if out {
                        v.push(e(key.clone(), Key::Content(n.target.digest()), "Names"));
                    }
                    if inc {
                        v.push(e(Key::ns(parent_ns(path)), key.clone(), "Contains"));
                    }
                }
            }
            Key::Derived(s) if s.starts_with("ns:") => {
                if out {
                    v.extend(self.children_in(tx, key)?.edges);
                }
                if inc && s.len() > 3 {
                    v.push(e(Key::ns(parent_ns(&s[3..])), key.clone(), "Contains"));
                }
            }
            Key::Derived(s) if s.starts_with("lineage:") => {
                if inc && let Ok(l) = s[8..].parse::<Digest>() {
                    for en in tx.lineage(&l)? {
                        v.push(e(Key::Content(en.id), key.clone(), "sophia:InLineage"));
                    }
                }
            }
            Key::Content(d) => {
                if let Some(r) = tx.record(d)? {
                    if out {
                        // Calls from the bytes, without building terms: constant
                        // stack depth however deep the definition (P-229).
                        let (mut called, nominal) = calls_of(&r);
                        called.extend(nominal);
                        for t in r.refs.iter().chain(&r.nominal_refs) {
                            v.push(e(key.clone(), Key::Content(*t), "References"));
                        }
                        if r.kind == "test" {
                            for t in &r.refs {
                                v.push(e(key.clone(), Key::Content(*t), "Tests"));
                            }
                        }
                        for c in called {
                            v.push(e(key.clone(), Key::Content(c), "Calls"));
                        }
                        for n in tx.memberships_of(d)? {
                            v.push(e(key.clone(), Key::Content(n), "MethodOf"));
                        }
                        for l in tx.lineages_of(d)? {
                            v.push(e(
                                key.clone(),
                                Key::Derived(format!("lineage:{}", l.to_hex())),
                                "sophia:InLineage",
                            ));
                            for en in tx.lineage(&l)? {
                                if en.id == *d
                                    && let Some(old) = en.supersedes
                                {
                                    v.push(e(key.clone(), Key::Content(old), "sophia:Supersedes"));
                                }
                            }
                        }
                    }
                    if inc {
                        for src in tx.dependants(d)? {
                            v.push(e(Key::Content(src), key.clone(), "References"));
                            let Some(s) = tx.record(&src)? else {
                                continue;
                            };
                            if s.kind == "test" {
                                v.push(e(Key::Content(src), key.clone(), "Tests"));
                            }
                            if calls_of(&s).0.contains(d) {
                                v.push(e(Key::Content(src), key.clone(), "Calls"));
                            }
                        }
                        for l in tx.lineages_of(d)? {
                            for en in tx.lineage(&l)? {
                                if en.supersedes == Some(*d) {
                                    v.push(e(
                                        Key::Content(en.id),
                                        key.clone(),
                                        "sophia:Supersedes",
                                    ));
                                }
                            }
                        }
                        for n in tx.names_of(d)? {
                            v.push(e(Key::name(&n.path), key.clone(), "Names"));
                        }
                        for a in tx.annotations_of(d)?.into_iter().filter(shown) {
                            v.push(e(Key::Content(a.id), key.clone(), "Annotates"));
                        }
                    }
                } else if let Some(a) = tx.annotation(d)? {
                    if out {
                        for t in &a.subjects {
                            v.push(e(key.clone(), Key::Content(*t), "Annotates"));
                        }
                    }
                    if inc {
                        for a in tx.annotations_of(d)?.into_iter().filter(shown) {
                            v.push(e(Key::Content(a.id), key.clone(), "Annotates"));
                        }
                    }
                } else if inc && tx.nominal(d)?.is_some() {
                    for a in tx.annotations_of(d)?.into_iter().filter(shown) {
                        v.push(e(Key::Content(a.id), key.clone(), "Annotates"));
                    }
                    for src in tx.nominal_dependants(d)? {
                        v.push(e(Key::Content(src), key.clone(), "References"));
                        if tx.record(&src)?.is_some_and(|s| calls_of(&s).1.contains(d)) {
                            v.push(e(Key::Content(src), key.clone(), "Calls"));
                        }
                    }
                    for m in tx.relation(d)? {
                        v.push(e(Key::Content(m.member), key.clone(), "MethodOf"));
                    }
                    for n in tx.names_of(d)? {
                        v.push(e(Key::name(&n.path), key.clone(), "Names"));
                    }
                }
            }
            _ => {}
        }
        Ok(v)
    }

    /// Nodes within `depth` hops, plus the edges among them.
    pub fn neighbours(
        &self,
        key: &Key,
        depth: u32,
        dir: Direction,
        limit: usize,
    ) -> Result<Subgraph> {
        self.store.read(|tx| {
            let mut g = Subgraph::default();
            let mut seen: HashSet<Key> = HashSet::new();
            let mut frontier = vec![key.clone()];
            seen.insert(key.clone());
            if let Some(n) = self.node_in(tx, key)? {
                g.nodes.push(n);
            }
            for _ in 0..depth {
                let mut next = Vec::new();
                for k in &frontier {
                    for ed in self.edges_at(tx, k, dir)? {
                        let other = if &ed.from == k {
                            ed.to.clone()
                        } else {
                            ed.from.clone()
                        };
                        if seen.insert(other.clone()) {
                            if g.nodes.len() >= limit {
                                g.truncated = true;
                                continue;
                            }
                            if let Some(n) = self.node_in(tx, &other)? {
                                g.nodes.push(n);
                                next.push(other);
                            }
                        }
                        if !g.edges.contains(&ed) {
                            g.edges.push(ed);
                        }
                    }
                }
                frontier = next;
            }
            let present: HashSet<&Key> = g.nodes.iter().map(|n| &n.key).collect();
            g.edges
                .retain(|e| present.contains(&e.from) && present.contains(&e.to));
            Ok(g)
        })
    }

    /// Everything, capped at `limit` nodes (Moonkale's `Query::All`):
    /// namespaces, names, definitions, named nominal entities and
    /// annotations (last, so the cap cuts them first), with the `Contains`
    /// and `Names` edges and the dependency edges (`References`, `Calls`,
    /// `Tests`, `MethodOf`, `Annotates`, `sophia:Supersedes`,
    /// `sophia:InLineage` among returned nodes). `truncated` is set when the cap cuts.
    pub fn all(&self, limit: usize) -> Result<Subgraph> {
        self.store.read(|tx| {
            let mut g = Subgraph::default();
            let mut keys: Vec<Key> = Vec::new();
            let mut seen: HashSet<Key> = HashSet::new();
            let mut push = |k: Key, keys: &mut Vec<Key>| {
                if seen.insert(k.clone()) {
                    keys.push(k);
                }
            };
            let names = tx.names_under("", usize::MAX)?;
            // Namespaces: every proper prefix of a name, and empty namespaces.
            push(Key::ns(""), &mut keys);
            let mut spaces = BTreeSet::new();
            for n in &names {
                let segs = sophialang_syntax::split_path(&n.path);
                for i in 1..segs.len() {
                    spaces.insert(segs[..i].join("."));
                }
            }
            for (k, _) in tx.meta_prefix("ns/")? {
                spaces.insert(k[3..].to_string());
            }
            for sp in &spaces {
                push(Key::ns(sp), &mut keys);
            }
            for n in &names {
                push(Key::name(&n.path), &mut keys);
            }
            for n in &names {
                push(Key::Content(n.target.digest()), &mut keys);
            }
            let records = tx.records_of_kind(None, usize::MAX)?;
            for d in &records {
                push(Key::Content(*d), &mut keys);
            }
            // The lineages with a history: a lineage of one definition says
            // nothing, and listing them all would double the graph.
            if keys.len() <= limit {
                for d in &records {
                    for l in tx.lineages_of(d)? {
                        if tx.lineage(&l)?.len() > 1 {
                            push(Key::Derived(format!("lineage:{}", l.to_hex())), &mut keys);
                        }
                    }
                }
            }
            // Annotations last, so the cap cuts them first; not listed at
            // all once the cap is passed.
            if keys.len() <= limit {
                for d in tx.annotation_ids()? {
                    if tx.annotation(&d)?.is_some_and(|a| !shown(&a)) {
                        continue;
                    }
                    push(Key::Content(d), &mut keys);
                }
            }
            if keys.len() > limit {
                keys.truncate(limit);
                g.truncated = true;
            }
            for k in &keys {
                if let Some(v) = self.node_in(tx, k)? {
                    g.nodes.push(v);
                }
            }
            let present: HashSet<Key> = g.nodes.iter().map(|n| n.key.clone()).collect();
            // Contains: namespace → sub-namespace and namespace → name.
            for k in &present {
                if let Key::Derived(s) = k {
                    let parent = |p: &str| Key::ns(parent_ns(p));
                    let from = if let Some(p) = s.strip_prefix("ns:").filter(|p| !p.is_empty()) {
                        Some(parent(p))
                    } else {
                        s.strip_prefix("name:").map(parent)
                    };
                    if let Some(from) = from.filter(|f| present.contains(f)) {
                        g.edges.push(EdgeView {
                            from,
                            to: k.clone(),
                            kind: "Contains".into(),
                            props: vec![],
                        });
                    }
                }
            }
            let dependency = [
                "Names",
                "References",
                "Calls",
                "Tests",
                "sophia:Supersedes",
                "sophia:InLineage",
                "Annotates",
            ];
            let mut seen_edges: HashSet<EdgeView> = g.edges.iter().cloned().collect();
            for k in &keys {
                // A namespace's edges are Contains, drawn above; listing its
                // children again cost 1.85 of 2.1 s on Moonkale's store.
                if !present.contains(k) || matches!(k, Key::Derived(s) if s.starts_with("ns:")) {
                    continue;
                }
                let dir = match k {
                    // A nominal entity: its MethodOf members. An annotation's
                    // Annotates edges go out, like a definition's.
                    Key::Content(d) if tx.record(d)?.is_none() && tx.nominal(d)?.is_some() => {
                        Direction::In
                    }
                    _ => Direction::Out,
                };
                for e in self.edges_at(tx, k, dir)? {
                    let wanted = dependency.contains(&e.kind.as_str()) || e.kind == "MethodOf";
                    if wanted
                        && present.contains(&e.from)
                        && present.contains(&e.to)
                        && seen_edges.insert(e.clone())
                    {
                        g.edges.push(e);
                    }
                }
            }
            Ok(g)
        })
    }

    // ---- text ----

    /// The text of a node and its version (SPEC-004 §3): a name prints its
    /// definition (its whole recursive group) in the reader's profile; a bare
    /// definition prints read-only (version 0); the settings node prints the
    /// reader's profile.
    pub fn fetch_text(&self, key: &Key) -> Result<(String, u64)> {
        match key {
            Key::Derived(s) if s == "settings" => self.settings_text(),
            Key::Derived(s) if s.starts_with("name:") => {
                let path = &s[5..];
                // The token first: an edit after it makes the token stale, so
                // saving this text conflicts instead of overwriting the edit.
                let token = self.text_token(path)?;
                let n = self
                    .store
                    .resolve(path)?
                    .ok_or_else(|| StoreError::NoSuchName(path.into()))?;
                Ok((self.print_target(n.target, path)?, token))
            }
            Key::Content(d) => {
                let path = self
                    .store
                    .read(|tx| Ok(tx.names_of(d)?.first().map(|n| n.path.clone())))?;
                let target = if self.store.record(d)?.is_some() {
                    Target::Content(*d)
                } else {
                    Target::Nominal(*d)
                };
                let path = path.unwrap_or_else(|| format!("_{}", d.short(8)));
                Ok((self.print_target(target, &path)?, 0))
            }
            _ => Err(StoreError::NotFound(format!("{key:?} has no text"))),
        }
    }

    /// Prints the sophialang definitions named directly in `namespace` as
    /// one generated file (SPEC-010 §4), in name order, in the reader's
    /// profile. A recursive group prints once, at its first name. Names a
    /// file lays out and foreign records are left out: their files are
    /// Moonkale's. The token changes when any exported name's text token
    /// does; Moonkale keeps it with the file's source id as the marker.
    pub fn export(&self, namespace: &str) -> Result<ExportedFile> {
        // Printing reads outside the snapshot's transaction, and the text
        // depends on more than the exported names (the names of what they
        // reference, the profile). Export again until nothing at all was
        // written while printing: the log position is unchanged.
        for _ in 0..8 {
            let (names, signatures, left_out, comments, token, seq) =
                self.export_snapshot(namespace)?;
            let mut file = self.export_names(namespace, names, token)?;
            text_comments::around(&mut file, &comments);
            for (name, relation) in signatures {
                // Without its relation in the text, the signature is not
                // there either.
                match file.left_out.iter().find(|(n, _)| *n == relation) {
                    Some((_, why)) => {
                        let why = why.clone();
                        file.left_out.push((name, why));
                    }
                    None => file.aliases.push((name, relation)),
                }
            }
            file.aliases.sort();
            file.left_out.extend(left_out);
            file.left_out.sort_by(|a, b| a.0.cmp(&b.0));
            if self.store.last_seq()? == seq {
                return Ok(file);
            }
        }
        Err(StoreError::Backend(format!(
            "export of {namespace:?}: the namespace kept changing"
        )))
    }

    /// The names `export` prints, with each one's recursive component (if
    /// it has more than one member), the export token and the log
    /// position, in one read.
    fn export_snapshot(&self, namespace: &str) -> Result<ExportSnapshot> {
        self.store.read(|tx| {
            let seq = tx.last_seq()?;
            let mut names: Vec<NameEntry> = tx
                .names_under(namespace, usize::MAX)?
                .into_iter()
                .filter(|n| parent_ns(&n.path) == namespace)
                .collect();
            names.sort_by(|a, b| a.path.cmp(&b.path));
            let mut out = Vec::new();
            let mut signatures = Vec::new();
            let mut left_out = Vec::new();
            let mut h = blake3::Hasher::new();
            h.update(b"sophia-export-token-v1");
            for n in names {
                let lang = match n.target {
                    Target::Content(d) => tx.record(&d)?.map(|r| {
                        (
                            r.lang,
                            (r.component_size > 1).then_some(r.component),
                            r.kind == "relation",
                        )
                    }),
                    // Only a relation with a signature and a struct with a
                    // layout have text; any other nominal entity would print
                    // as comments, which a proposal reads as the name removed.
                    Target::Nominal(id) => match tx.nominal(&id)? {
                        Some(x) if is_generic(&x) => Some((x.lang, None, false)),
                        Some(x) if text_comments::member_of(tx, &id)?.is_some() => {
                            Some((x.lang, None, false))
                        }
                        Some(x)
                            if x.lang == sophialang_core::normalise::LANG
                                && sophia_store::folder::laid_out_in(tx, &n.path)?.is_none() =>
                        {
                            left_out.push((n.path, LeftOut::NoText));
                            continue;
                        }
                        _ => None,
                    },
                };
                let Some((lang, component, signature)) = lang else {
                    continue;
                };
                if lang != sophialang_core::normalise::LANG
                    || sophia_store::folder::laid_out_in(tx, &n.path)?.is_some()
                {
                    continue;
                }
                if let Some(c) = component
                    && !group_is_in(tx, &c, namespace)?
                {
                    left_out.push((n.path, LeftOut::SplitGroup));
                    continue;
                }
                h.update(n.path.as_bytes());
                h.update(&text_token_in(tx, &n.path)?.to_le_bytes());
                // A name of a relation's current signature: the relation's
                // own name in this namespace prints it, and the text cannot
                // define it a second time under this name.
                if signature {
                    let mut relation = None;
                    for rel in tx.memberships_of(&n.target.digest())? {
                        for r in tx.names_of(&rel)? {
                            if parent_ns(&r.path) == namespace
                                && relation.as_ref().is_none_or(|x: &String| r.path < *x)
                            {
                                relation = Some(r.path);
                            }
                        }
                    }
                    if let Some(r) = relation {
                        signatures.push((n.path, r));
                        continue;
                    }
                }
                out.push((n, component));
            }
            // The namespace's own comments are part of its text.
            let (comments, set) = sophia_store::namespace_comments_in(tx, namespace)?;
            if let Some(set) = set {
                h.update(b"namespace-comments");
                h.update(set.as_bytes());
            }
            let token =
                u64::from_le_bytes(h.finalize().as_bytes()[..8].try_into().expect("8 bytes"));
            Ok((out, signatures, left_out, comments, token, seq))
        })
    }

    fn export_names(
        &self,
        namespace: &str,
        names: Vec<ExportName>,
        token: u64,
    ) -> Result<ExportedFile> {
        let mut text = String::new();
        let mut spans = Vec::new();
        let mut aliases = Vec::new();
        let mut left_out = Vec::new();
        // A recursive group prints once: its span, and the name each member
        // was printed under. Two names of one record outside a group (the
        // same content) each print under their own name.
        let mut printed: HashMap<Digest, PrintedGroup> = HashMap::new();
        for (n, component) in names {
            if let Some((span, group)) = component.and_then(|c| printed.get(&c)) {
                if let Some(why) = &group.mismatch {
                    left_out.push((n.path, LeftOut::NotReadBack(why.clone())));
                    continue;
                }
                match group.names.get(&n.target.digest()) {
                    Some(p) if *p == n.path => spans.push((n.path.clone(), span.0, span.1)),
                    Some(p) => aliases.push((n.path.clone(), p.clone())),
                    None => {}
                }
                continue;
            }
            if !text.is_empty() {
                text.push('\n');
            }
            let start = text.len() as u32;
            let group = self.print_target_named(n.target, &n.path)?;
            text.push_str(&group.text);
            let span = (start, text.len() as u32);
            match &group.mismatch {
                Some(why) => left_out.push((n.path, LeftOut::NotReadBack(why.clone()))),
                None => spans.push((n.path, span.0, span.1)),
            }
            if let Some(c) = component {
                printed.insert(c, (span, group));
            }
        }
        Ok(ExportedFile {
            namespace: namespace.to_string(),
            text,
            spans,
            token,
            aliases,
            left_out,
        })
    }

    /// Where the text of a definition came from in a folder store: the
    /// file, its source id and the byte range (SPEC-009 §7). The caller
    /// compares `source` with `sophia_store::folder::source_record(path,
    /// current text).id` to tell whether the store is stale for that file.
    /// `None` for anything not contributed by a file.
    pub fn text_source(&self, key: &Key) -> Result<Option<sophia_store::TextSource>> {
        let (id, name) = match key {
            Key::Derived(s) if s.starts_with("name:") => {
                let path = &s[5..];
                let Some(n) = self.store.resolve(path)? else {
                    return Ok(None);
                };
                (n.target.digest(), Some(path.to_string()))
            }
            Key::Content(d) => (*d, None),
            _ => return Ok(None),
        };
        self.store.text_source(&id, name.as_deref())
    }

    fn print_target(&self, target: Target, path: &str) -> Result<String> {
        Ok(self.print_target_named(target, path)?.text)
    }

    /// `print_target`, and for a sophialang group the name each member was
    /// printed under: `path` for the target, and for the other members a
    /// name in the same namespace when they have one (the smallest).
    fn print_target_named(&self, target: Target, path: &str) -> Result<Printed> {
        let ns = parent_ns(path);
        let env = StoreEnv { store: &self.store };
        match target {
            Target::Content(d) => {
                let r = self
                    .store
                    .record(&d)?
                    .ok_or_else(|| StoreError::NotFound(d.to_hex()))?;
                if r.lang == sophia_query::canon::LANG {
                    // A stored query (SPEC-007 §8) prints in the query syntax.
                    let p = sophia_query::Prepared::from_record(&r)
                        .map_err(|e| StoreError::Codec(e.to_string()))?;
                    return Ok(Printed::plain(p.print(sophia_query::Profile::Julia)));
                }
                let members: Vec<Record> = if r.component_size > 1 {
                    self.store.read(|tx| tx.component(&r.component))?
                } else {
                    vec![r.clone()]
                };
                if r.lang != sophialang_core::normalise::LANG {
                    return Ok(Printed::plain(self.foreign_text(&members, &d, path)?));
                }
                let profile = self.profile_for(ns, &r.lang)?;
                let mut named = Vec::new();
                let mut paths = HashMap::new();
                for m in &members {
                    let full = if m.id == d {
                        Some(path.to_string())
                    } else {
                        let names = self.store.read(|tx| tx.names_of(&m.id))?;
                        let local = names
                            .iter()
                            .filter(|n| parent_ns(&n.path) == ns)
                            .map(|n| &n.path)
                            .min();
                        local.or(names.first().map(|n| &n.path)).cloned()
                    };
                    let name = full
                        .as_deref()
                        .map(|p| last_segment(p).to_string())
                        .unwrap_or_else(|| format!("_member{}", m.index));
                    if let Some(p) = full {
                        paths.insert(m.id, p);
                    }
                    let def = definition_of(m).map_err(|e| StoreError::Codec(e.to_string()))?;
                    named.push((name, def, m.id, m.index));
                }
                // The types this text declares, which have their built-ins'
                // methods.
                let types: Vec<(Digest, String)> = named
                    .iter()
                    .filter(|(_, def, ..)| def.kind == sophialang_core::Kind::Data)
                    .filter_map(|(_, _, id, _)| Some((*id, paths.get(id)?.clone())))
                    .filter(|(_, p)| parent_ns(p) == ns)
                    .collect();
                let items: Vec<ToPrint> = named
                    .iter()
                    .map(|(n, def, id, index)| ToPrint {
                        name: n,
                        def,
                        id: Some(*id),
                        index: *index,
                        // A signature under a name of its own prints, and
                        // reads, as a relation.
                        nominal: def.kind == sophialang_core::Kind::Relation,
                    })
                    .collect();
                let mut c = sophialang_syntax::print_checked(&env, ns, &profile, &items);
                if c.mismatch.is_none() {
                    let defined: Vec<(&str, &str, Digest)> = named
                        .iter()
                        .filter_map(|(n, _, id, _)| {
                            Some((n.as_str(), paths.get(id)?.as_str(), *id))
                        })
                        .collect();
                    c.text = self
                        .store
                        .read(|tx| text_comments::placed(tx, c.text, &defined))?;
                    self.print_built_in_methods(&env, ns, &profile, &types, &mut c)?;
                }
                Ok(Printed::checked(c, paths))
            }
            Target::Nominal(id) => {
                let n = self
                    .store
                    .nominal(&id)?
                    .ok_or_else(|| StoreError::NotFound(id.to_hex()))?;
                let profile = self.profile_for(ns, &n.lang)?;
                let members = self.store.methods(&id)?;
                if is_generic(&n) {
                    return self.print_generic(&env, ns, &profile, path, id, &members);
                }
                if let Some(m) = self.store.read(|tx| text_comments::member_of(tx, &id))? {
                    let r = self
                        .store
                        .record(&m)?
                        .ok_or_else(|| StoreError::NotFound(m.to_hex()))?;
                    let def = definition_of(&r).map_err(|e| StoreError::Codec(e.to_string()))?;
                    let items = [ToPrint {
                        name: last_segment(path),
                        def: &def,
                        id: None,
                        index: 0,
                        nominal: true,
                    }];
                    let mut c = sophialang_syntax::print_checked(&env, ns, &profile, &items);
                    if c.mismatch.is_none() {
                        let defined = [(last_segment(path), path, r.id)];
                        c.text = self
                            .store
                            .read(|tx| text_comments::placed(tx, c.text, &defined))?;
                        if matches!(
                            def.kind,
                            sophialang_core::Kind::Layout | sophialang_core::Kind::Abstract
                        ) {
                            let types = [(id, path.to_string())];
                            self.print_built_in_methods(&env, ns, &profile, &types, &mut c)?;
                        }
                    }
                    return Ok(Printed::checked(c, HashMap::new()));
                }
                let mut s = format!("#! {} {} (nominal, version {})\n", n.kind, path, n.version);
                for m in members {
                    let names = self.store.read(|tx| tx.names_of(&m))?;
                    s.push_str(&format!(
                        "#!   member {}\n",
                        names
                            .first()
                            .map(|n| n.path.clone())
                            .unwrap_or_else(|| m.short(12))
                    ));
                }
                Ok(Printed::plain(s))
            }
        }
    }

    /// Adds to the text of `types` (each with its name) the methods of
    /// built-ins that belong with them.
    fn print_built_in_methods(
        &self,
        env: &dyn Env,
        ns: &str,
        profile: &Profile,
        types: &[(Digest, String)],
        text: &mut sophialang_syntax::Checked,
    ) -> Result<()> {
        let mut found = Vec::new();
        for (ty, path) in types {
            found.extend(
                self.store
                    .read(|tx| generic_text::built_in_methods_in(tx, ty, path))?,
            );
        }
        if found.is_empty() {
            return Ok(());
        }
        let mut defs = Vec::new();
        for (builtin, _, m) in &found {
            let r = self
                .store
                .record(m)?
                .ok_or_else(|| StoreError::NotFound(m.to_hex()))?;
            let def = definition_of(&r).map_err(|e| StoreError::Codec(e.to_string()))?;
            defs.push((*builtin, def));
        }
        let all: Vec<_> = defs.iter().map(|(b, d)| (*b, d)).collect();
        let mut printed = sophialang_syntax::print_built_in_checked(env, ns, profile, &all);
        if printed.checked.mismatch.is_none() {
            let defined: Vec<(&str, &str, Digest)> = printed
                .methods
                .iter()
                .map(|(label, k)| (label.as_str(), found[*k].1, found[*k].2))
                .collect();
            printed.checked.text = self
                .store
                .read(|tx| text_comments::placed(tx, printed.checked.text, &defined))?;
        }
        if !text.text.ends_with('\n') {
            text.text.push('\n');
        }
        text.text.push('\n');
        text.text.push_str(&printed.checked.text);
        text.mismatch = printed.checked.mismatch;
        Ok(())
    }

    /// A generic function's text: its declaration and its methods.
    fn print_generic(
        &self,
        env: &dyn Env,
        ns: &str,
        profile: &Profile,
        path: &str,
        id: Digest,
        members: &[Digest],
    ) -> Result<Printed> {
        let mut defs = Vec::new();
        for m in members {
            let r = self
                .store
                .record(m)?
                .ok_or_else(|| StoreError::NotFound(m.to_hex()))?;
            defs.push(definition_of(&r).map_err(|e| StoreError::Codec(e.to_string()))?);
        }
        let name = last_segment(path);
        let all: Vec<&sophialang_core::Definition> = defs.iter().collect();
        let mut printed =
            sophialang_syntax::print_generic_checked(env, ns, profile, name, id, &all);
        if printed.checked.mismatch.is_none() {
            let mut defined = vec![(name, path, id)];
            for (label, k) in &printed.methods {
                defined.push((label.as_str(), path, members[*k]));
            }
            printed.checked.text = self
                .store
                .read(|tx| text_comments::placed(tx, printed.checked.text, &defined))?;
        }
        Ok(Printed::checked(printed.checked, HashMap::new()))
    }

    /// The text of records that are not sophialang (SPEC-004 §3): a source
    /// file prints its bytes; a definition ingested from another language
    /// prints the source text it was read from (its `source-span` fact),
    /// since its bytes are that language's normal form (Moonkale's WP-66),
    /// which does not print back; anything else (an ingest manifest, a
    /// Metamath statement) prints as a summary. Every line but source text
    /// is a `#` comment, so the text is plainly not sophialang.
    ///
    /// One id can have several spans: the name is not part of a
    /// definition's identity, so `struct A x end` and `struct B x end` are
    /// one record. `id`'s span is chosen by `name`, a full store path
    /// ([`Store::text_source`]).
    fn foreign_text(&self, members: &[Record], id: &Digest, name: &str) -> Result<String> {
        let mut s = String::new();
        for m in members {
            let header = format!(
                "#! {} {} {} ({})\n",
                m.lang,
                m.kind,
                m.id.short(12),
                m.normaliser
            );
            if m.lang == "source" {
                s.push_str(&header);
                s.push_str(&String::from_utf8_lossy(&m.bytes));
                continue;
            }
            // A folder store's file manifest is the authority (SPEC-009).
            if let Some(ts) = self
                .store
                .text_source(&m.id, (m.id == *id).then_some(name))?
                && let Some(src) = self.store.record(&ts.source)?
                && let Some(t) = src.bytes.get(ts.start as usize..ts.end as usize)
            {
                s.push_str(&header);
                s.push_str(&format!(
                    "#! read-only: from {} bytes {}..{}\n",
                    ts.path, ts.start, ts.end
                ));
                s.push_str(&String::from_utf8_lossy(t));
                s.push('\n');
                continue;
            }
            let spans: Vec<sophia_store::SourceSpan> = self
                .store
                .read(|tx| tx.facts_of(&m.id))?
                .into_iter()
                .filter(|f| f.kind == sophia_store::SOURCE_SPAN)
                .filter_map(|f| sophia_store::SourceSpan::decode(&f.value))
                .collect();
            let mut texts = Vec::new();
            for sp in spans {
                let Some(src) = self.store.record(&sp.source)? else {
                    continue;
                };
                let Some(t) = src.bytes.get(sp.start as usize..sp.end as usize) else {
                    continue;
                };
                let file = String::from_utf8_lossy(&src.display).into_owned();
                texts.push((file, sp, String::from_utf8_lossy(t).into_owned()));
            }
            let word = sophia_store::folder::name_word(name);
            let pick = if m.id == *id {
                texts
                    .iter()
                    .position(|(_, _, t)| sophia_store::folder::has_word(t, word))
                    .unwrap_or(0)
            } else {
                0
            };
            let text = if texts.is_empty() {
                None
            } else {
                Some(texts.swap_remove(pick))
            };
            match text {
                Some((file, sp, t)) => {
                    s.push_str(&header);
                    s.push_str(&format!(
                        "#! read-only: the source it was read from, {file} bytes {}..{}\n",
                        sp.start, sp.end
                    ));
                    s.push_str(&t);
                    s.push('\n');
                }
                None => {
                    s.push_str(&header);
                    s.push_str(&format!(
                        "#!   display: {}\n",
                        String::from_utf8_lossy(&m.display)
                    ));
                    s.push_str(&format!(
                        "#!   {} bytes, {} references\n",
                        m.bytes.len(),
                        m.refs.len()
                    ));
                    for d in &m.refs {
                        let names = self.store.read(|tx| tx.names_of(d))?;
                        let label = match names.first() {
                            Some(n) => n.path.clone(),
                            None => match self.store.record(d)? {
                                Some(r) if !r.display.is_empty() => {
                                    String::from_utf8_lossy(&r.display).into_owned()
                                }
                                _ => d.short(12),
                            },
                        };
                        s.push_str(&format!("#!   ref {label}\n"));
                    }
                    if m.lang == "julia" || m.lang == "rust" || m.lang == "python" {
                        s.push_str(
                            "#!   no stored source span: re-ingest the package to record one\n",
                        );
                    }
                }
            }
        }
        Ok(s)
    }

    /// The edit token of a name's text (SPEC-004 §3b): a hash of every name
    /// the text covers (the name itself and the names of every member of its
    /// recursive group, or of a nominal entity's members), with their versions
    /// and targets, and the nominal entity's relation version. Saving
    /// requires the same token, so no covered name can be overwritten
    /// silently. The rendering profile is deliberately not part of it: the
    /// parser reads every editable profile, so text fetched in one profile
    /// means the same after a switch to another.
    pub fn text_token(&self, path: &str) -> Result<u64> {
        self.store.read(|tx| text_token_in(tx, path))
    }

    // ---- settings ----

    /// The reader's own profile. `/` and `.` are escaped, so that no two
    /// readers share one.
    fn personal_profile(&self) -> String {
        let mut name = "reader-".to_string();
        for c in self.reader.chars() {
            match c {
                '/' | '.' | '~' => name.push_str(&format!("~{:02x}", c as u32)),
                c => name.push(c),
            }
        }
        name
    }

    fn settings_text(&self) -> Result<(String, u64)> {
        let mine = self.personal_profile();
        let mut own = profiles::own_settings(&self.store, &mine)?;
        let current = profiles::profile_name_for(&self.store, &self.reader, "", "sophialang")?;
        if own.is_empty() {
            // A profile cannot be based on itself.
            let parent = if current == mine { "julia" } else { &current };
            own.insert("based_on".into(), parent.into());
        }
        let resolved = profiles::settings(&self.store, &mine)?;
        let mut text = sophialang_syntax::profile::print_settings(&mine, &own);
        text.push_str("# inherited values:\n");
        for (k, v) in resolved.iter().filter(|(k, _)| !own.contains_key(*k)) {
            text.push_str(&format!("#   {k} = \"{v}\"\n"));
        }
        let version = self.settings_version()?;
        Ok((text, version))
    }

    fn settings_version(&self) -> Result<u64> {
        Ok(self
            .store
            .meta(&format!("settings-version/{}", self.reader))?
            .and_then(|v| String::from_utf8(v).ok()?.parse().ok())
            .unwrap_or(0))
    }

    // ---- change feed, queries ----

    /// Log entries after `seq`, with the keys they affected (SPEC-004 §6).
    pub fn changes_since(&self, seq: u64, limit: usize) -> Result<(Vec<Change>, u64, bool)> {
        let c = self.store.changes_since(seq, limit)?;
        let out = c
            .entries
            .iter()
            .map(|e| {
                use sophia_store::LogOp::*;
                let mut keys = Vec::new();
                let mut reprint_all = false;
                match e.op {
                    AddName | MoveName | RemoveName => {
                        keys.push(Key::name(&e.subject));
                        keys.push(Key::ns(parent_ns(&e.subject)));
                    }
                    AddDefinition | Annotate => keys.extend(e.new.map(Key::Content)),
                    // A removed fact is logged with only its old id (Fable S-11).
                    Fact => keys.extend(e.new.or(e.old).map(Key::Content)),
                    NewNominal => keys.extend(e.new.map(Key::Content)),
                    RemoveDefinition => keys.extend(e.old.map(Key::Content)),
                    AddMethod | RemoveMethod => {
                        if let Ok(n) = e.subject.parse::<Digest>() {
                            keys.push(Key::Content(n));
                        }
                        keys.extend(e.new.or(e.old).map(Key::Content));
                    }
                    Setting => {
                        keys.push(Key::settings());
                        reprint_all = true;
                    }
                }
                Change {
                    seq: e.seq,
                    op: e.op.as_str().into(),
                    keys,
                    reprint_all,
                }
            })
            .collect();
        Ok((out, c.next, c.more))
    }

    pub fn classify(dialect: &str) -> Risk {
        if dialect == "sql" || dialect == "query" {
            Risk::ReadOnly
        } else {
            Risk::Unsupported
        }
    }

    /// A read-only query in Sophia's own query language, the `query`
    /// dialect (SPEC-007 §8): the table, plus a node for every id cell that
    /// names a definition or nominal entity. Runs on every backend. A query
    /// with parameters cannot run as text; store it and call it instead.
    pub fn query(
        &self,
        text: &str,
        limits: sophia_query::Limits,
    ) -> Result<(sophia_store::query::Table, Subgraph)> {
        let p = sophia_query::prepare_text(text)
            .map_err(|e| StoreError::QueryRefused(e.to_string()))?;
        let rows = self.store.read(|tx| {
            p.run(tx, &[], limits, sophia_query::Strategy::Auto)
                .map_err(|e| StoreError::QueryRefused(e.to_string()))
        })?;
        let mut g = Subgraph::default();
        let mut seen = HashSet::new();
        for row in &rows.rows {
            for v in row {
                if let sophia_query::Val::Id(d) = v
                    && seen.insert(*d)
                    && let Some(n) = self.node(&Key::Content(*d))?
                {
                    g.nodes.push(n);
                }
            }
        }
        g.truncated = rows.truncated;
        Ok((rows.to_table(), g))
    }
}

impl<B: Backend + Sync + sophia_store::query::ReadOnlyQuery> Interface<B> {
    /// A read-only `sql` query (SPEC-004 §5): the table, plus a node for
    /// every id column cell that names a definition or nominal entity.
    pub fn sql(
        &self,
        query: &str,
        limits: sophia_store::query::QueryLimits,
    ) -> Result<(sophia_store::query::Table, Subgraph)> {
        let t = sophia_store::query::ReadOnlyQuery::query_readonly(
            self.store.backend(),
            query,
            limits,
        )?;
        let mut g = Subgraph::default();
        let mut seen = HashSet::new();
        for (i, col) in t.columns.iter().enumerate() {
            if col != "id" && !col.ends_with("_id") {
                continue;
            }
            for row in &t.rows {
                if let sophia_store::query::Value::Text(s) = &row[i]
                    && let Ok(d) = s.parse::<Digest>()
                    && seen.insert(d)
                    && let Some(n) = self.node(&Key::Content(d))?
                {
                    g.nodes.push(n);
                }
            }
        }
        g.truncated = t.truncated;
        Ok((t, g))
    }
}

/// What a sophialang definition calls: definitions, and nominal entities.
/// Read from the bytes, without building terms: constant stack depth however
/// deep the definition (P-229).
fn calls_of(r: &Record) -> (Vec<Digest>, Vec<Digest>) {
    use sophialang_core::encode::{called_nominals, called_refs};
    if r.lang != sophialang_core::LANG {
        return Default::default();
    }
    (
        called_refs(&r.bytes).unwrap_or_default(),
        called_nominals(&r.bytes).unwrap_or_default(),
    )
}

/// The store as the syntax layer's environment.
pub(crate) struct StoreEnv<'a, B: Backend> {
    pub store: &'a Store<B>,
}

impl<B: Backend + Sync> Env for StoreEnv<'_, B> {
    fn lookup(&self, path: &str) -> Option<Found> {
        match self.store.resolve(path).ok()??.target {
            Target::Content(d) => Some(Found::Content(d)),
            Target::Nominal(n) => Some(Found::Nominal(n)),
        }
    }

    fn constructors(&self, data: &Digest) -> Option<Vec<String>> {
        let r = self.store.record(data).ok()??;
        match definition_of(&r).ok()?.body {
            Body::Constructors(cs) => Some(cs.into_iter().map(|c| c.name).collect()),
            _ => None,
        }
    }

    fn struct_fields(&self, id: &Digest) -> Option<usize> {
        let layout = self.store.read(|tx| {
            if tx.nominal(id)?.is_none_or(|n| n.kind != "struct") {
                return Ok(None);
            }
            text_comments::member_of(tx, id)
        });
        let r = self.store.record(&layout.ok()??).ok()??;
        match definition_of(&r).ok()?.body {
            Body::Fields(fs) => Some(fs.len()),
            _ => None,
        }
    }

    fn names_of(&self, target: &Digest) -> Vec<String> {
        self.store
            .read(|tx| tx.names_of(target))
            .map(|v| v.into_iter().map(|n| n.path).collect())
            .unwrap_or_default()
    }
}

/// Whether `export` can print a recursive group whole: every member has a
/// name in `namespace`, and no file lays one of those out. A group prints as
/// one text, so a member from outside would be read back as a new name.
fn group_is_in<T: ReadTx + ?Sized>(tx: &T, component: &Digest, namespace: &str) -> Result<bool> {
    for m in tx.component(component)? {
        let mut here = false;
        for n in tx.names_of(&m.id)? {
            if parent_ns(&n.path) != namespace {
                continue;
            }
            if sophia_store::folder::laid_out_in(tx, &n.path)?.is_some() {
                return Ok(false);
            }
            here = true;
        }
        if !here {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A name `export` prints, with its recursive component when it has more
/// than one member.
type ExportName = (NameEntry, Option<Digest>);

/// The names `export` prints, the names of relation signatures it lists as
/// aliases, the names it leaves out, the export token and the log position.
type ExportSnapshot = (
    Vec<ExportName>,
    Vec<(String, String)>,
    Vec<(String, LeftOut)>,
    NamespaceComments,
    u64,
    u64,
);
/// A printed recursive group and its span.
type PrintedGroup = ((u32, u32), Printed);

/// What `print_target_named` gives.
struct Printed {
    text: String,
    /// The name each member of a sophialang group was printed under.
    names: HashMap<Digest, String>,
    /// Why `text` is a commented core form that defines nothing.
    mismatch: Option<String>,
}

impl Printed {
    /// A text that is not checked: it is not sophialang.
    fn plain(text: String) -> Self {
        Printed {
            text,
            names: HashMap::new(),
            mismatch: None,
        }
    }

    fn checked(c: sophialang_syntax::Checked, names: HashMap<Digest, String>) -> Self {
        Printed {
            text: c.text,
            names,
            mismatch: c.mismatch.map(|e| e.to_string()),
        }
    }
}

/// A generic function of sophialang's, not a built-in operator.
fn is_generic(n: &sophia_store::Nominal) -> bool {
    n.kind == "generic"
        && n.lang == sophialang_core::normalise::LANG
        && sophialang_syntax::resolve::builtin_name(&n.id).is_none()
}

/// How many subjects of an annotation are named in its properties.
const SUBJECTS: usize = 16;

/// Comment sets are part of the texts, not nodes of the graph.
fn shown(a: &sophia_store::Annotation) -> bool {
    a.kind != sophia_store::COMMENTS
}

/// `Interface::text_token`, inside a read.
fn text_token_in<T: ReadTx + ?Sized>(tx: &T, path: &str) -> Result<u64> {
    Ok(text_snapshot_in(tx, path)?.0)
}

/// A name a text token covers: path, version (seq), target.
pub(crate) type Covered = (String, u64, Digest);

/// The text token of `path` and the names it covers, each with the version
/// (seq) the token was computed from. Read in one transaction, so a save can
/// expect exactly these versions (Gemini review G-BUG-15).
pub(crate) fn text_snapshot_in<T: ReadTx + ?Sized>(
    tx: &T,
    path: &str,
) -> Result<(u64, Vec<Covered>)> {
    let n = tx
        .name(path)?
        .ok_or_else(|| StoreError::NoSuchName(path.into()))?;
    let mut covered: Vec<Covered> = vec![(n.path.clone(), n.seq, n.target.digest())];
    let mut h = blake3::Hasher::new();
    h.update(b"sophia-text-token-v1");
    match n.target {
        Target::Content(d) => {
            if let Some(r) = tx.record(&d)? {
                for m in tx.component(&r.component)? {
                    for alias in tx.names_of(&m.id)? {
                        covered.push((alias.path, alias.seq, alias.target.digest()));
                    }
                }
            }
        }
        Target::Nominal(id) => {
            if let Some(nom) = tx.nominal(&id)? {
                h.update(&nom.version.to_le_bytes());
            }
        }
    }
    covered.sort();
    covered.dedup();
    for (p, seq, t) in &covered {
        h.update(p.as_bytes());
        h.update(&[0]);
        h.update(&seq.to_le_bytes());
        h.update(t.as_bytes());
    }
    // And the comments of each: they are part of the text.
    for (p, _, t) in &covered {
        let target = match &n.target {
            Target::Nominal(id) if t == id => Target::Nominal(*id),
            _ => Target::Content(*t),
        };
        if let Some(d) = text_comments::kept_on(tx, target)?
            && let (_, Some(set)) = sophia_store::comments_in(tx, p, &d)?
        {
            h.update(set.as_bytes());
        }
    }
    // A type has in its text the built-ins' methods that belong with it.
    for (p, _, t) in &covered {
        for (_, name, method) in generic_text::built_in_methods_in(tx, t, p)? {
            h.update(method.as_bytes());
            if let (_, Some(set)) = sophia_store::comments_in(tx, name, &method)? {
                h.update(set.as_bytes());
            }
        }
    }
    // A generic function's methods are in its text, comments and all.
    if let Target::Nominal(id) = n.target
        && tx.nominal(&id)?.is_some_and(|x| is_generic(&x))
    {
        for e in tx.relation(&id)? {
            if e.removed_seq.is_none()
                && let (_, Some(set)) = sophia_store::comments_in(tx, path, &e.member)?
            {
                h.update(set.as_bytes());
            }
        }
    }
    let b = h.finalize();
    let v = u64::from_le_bytes(b.as_bytes()[..8].try_into().unwrap()) >> 1;
    Ok((v.max(1), covered))
}
