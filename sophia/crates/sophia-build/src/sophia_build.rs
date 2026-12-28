//! Builds a Sophia store from a tree of `.sph` files (SPEC-012 §4). See
//! `sophia_build.md`.
//!
//! [`Tree::read`] reads the folder, [`Tree::plan`] turns the texts into
//! records and ids without touching a store, and [`Plan::write`] puts them
//! into one.

mod check;
pub mod config;
mod test_results;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use sophia_hash::{Digest, NominalId};
use sophia_store::{
    Backend, CommentSet, Comments, NamespaceComments, ReadTx, SourceBuild, SourceRelation,
    SourceReport, Store, StoreError, Target,
};
use sophialang_core::builtin_methods;
use sophialang_core::methods::{
    Fault, MethodType, method_type, parameters, table_faults, unseen_message,
};
use sophialang_core::well_formed::BELOW;
use sophialang_core::{
    Body, Checker, Definition, Definitions, Kind, LANG, NominalKind, Term, named_nominal,
    normalise_batch, samples::builtin,
};
use sophialang_eval::Records;
use sophialang_syntax::comments::{extract_file, unkept};
use sophialang_syntax::resolve::{BUILTINS, builtin_kind, builtin_name, builtin_named, candidates};
use sophialang_syntax::{Diagnostic, Limits, TreeItem, elaborate_files, parse_file};
use sophialang_syntax::{INDEX_TYPE, is_index_type, signature};

pub use check::{IllFormed, check_store};
pub use config::Config;
pub use test_results::{TEST_RESULT, TestResult, TestRun, test_store};

use test_results::{Methods, Ran};

/// The most `.sph` files in one tree, and their total size in bytes.
pub const MAX_FILES: usize = 20_000;
pub const MAX_TOTAL_BYTES: usize = 256 << 20;

/// A fault in one place of a tree's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceError {
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let SourceError {
            file,
            line,
            column,
            message,
        } = self;
        write!(f, "{file}:{line}:{column}: {message}")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error("{}: {error}", path.display())]
    Io {
        path: PathBuf,
        error: std::io::Error,
    },
    #[error("{}: {message}", path.display())]
    Refused { path: PathBuf, message: String },
    #[error("sophialang.toml: {0}")]
    Config(String),
    #[error("{}", .0.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"))]
    Sources(Vec<SourceError>),
    #[error("the definitions cannot be hashed: {0}")]
    NotHashed(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

type Result<T> = std::result::Result<T, BuildError>;

/// The texts of a tree: its configuration and its `.sph` files, by path
/// relative to the root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    pub config: String,
    pub files: BTreeMap<String, String>,
}

impl Tree {
    /// Reads a folder. Entries whose name starts with a dot are skipped. A
    /// link that leads outside the folder is refused; one that leads inside
    /// is skipped, since what it points at is read where it is.
    pub fn read(root: &Path) -> Result<Tree> {
        let io = |path: &Path| {
            let path = path.to_path_buf();
            move |error| BuildError::Io { path, error }
        };
        let base = root.canonicalize().map_err(io(root))?;
        let mut files = BTreeMap::new();
        let mut total = 0;
        let mut folders = vec![base.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).map_err(io(&folder))? {
                let entry = entry.map_err(io(&folder))?;
                let path = entry.path();
                let refused = |message: &str| BuildError::Refused {
                    path: path.clone(),
                    message: message.into(),
                };
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let kind = entry.file_type().map_err(io(&path))?;
                if kind.is_symlink() {
                    let to = path.canonicalize().map_err(io(&path))?;
                    if !to.starts_with(&base) {
                        return Err(refused("this link leads outside the folder"));
                    }
                    continue;
                }
                if kind.is_dir() {
                    folders.push(path);
                    continue;
                }
                if !kind.is_file() || path.extension().is_none_or(|e| e != "sph") {
                    continue;
                }
                let text = read_text(&path, Limits::default().max_bytes as u64)?;
                total += text.len();
                if files.len() == MAX_FILES || total > MAX_TOTAL_BYTES {
                    return Err(refused("the tree has too many files, or too much text"));
                }
                let relative = path.strip_prefix(&base).unwrap_or(&path);
                let parts: Option<Vec<&str>> =
                    relative.iter().map(std::ffi::OsStr::to_str).collect();
                let Some(parts) = parts else {
                    return Err(refused("this file name is not UTF-8"));
                };
                files.insert(parts.join("/"), text);
            }
        }
        let config = base.join(config::FILE_NAME);
        if config.is_symlink() {
            return Err(BuildError::Refused {
                path: config,
                message: "the configuration must not be a link".into(),
            });
        }
        Ok(Tree {
            config: read_text(&config, config::MAX_BYTES)?,
            files,
        })
    }

    /// Elaborates and hashes the tree. The result depends on the
    /// configuration and the definitions only, not on which file holds them.
    pub fn plan(&self) -> Result<Plan> {
        let config = Config::parse(&self.config).map_err(BuildError::Config)?;
        let names: Vec<&String> = self.files.keys().collect();
        let texts: Vec<&String> = self.files.values().collect();
        let locate = |file: usize, d: &Diagnostic| {
            let (line, column) = d.line_col(texts[file]);
            SourceError {
                file: names[file].clone(),
                line,
                column,
                message: d.message.clone(),
            }
        };
        let mut parsed = Vec::new();
        let mut errors = Vec::new();
        let mut remarks = Vec::new();
        // Comments, by full name.
        let mut comments: HashMap<String, Comments> = HashMap::new();
        // And of each namespace: a block a file, each distinct block once and
        // in the order of its lines, so which file holds it changes nothing.
        let mut namespaces: BTreeMap<String, [BTreeSet<Vec<String>>; 2]> = BTreeMap::new();
        for (k, text) in texts.iter().enumerate() {
            match parse_file(text, Limits::default()) {
                Ok(f) => {
                    // A source file is the writer's: no line of it is Sophia's.
                    remarks.extend(unkept(text, "").iter().map(|d| locate(k, d)));
                    let found = extract_file(text, Limits::default()).unwrap_or_default();
                    for (blocks, lines) in namespaces
                        .entry(f.namespace.clone())
                        .or_default()
                        .iter_mut()
                        .zip([found.head, found.trailing])
                    {
                        if !lines.is_empty() {
                            blocks.insert(lines);
                        }
                    }
                    for item in found.items {
                        let lines = item
                            .comments
                            .into_iter()
                            .map(|c| (c.anchor.to_string(), c.lines))
                            .collect();
                        let mut key = format!("{}.{}", f.namespace, item.item);
                        // A method's label is its file's alone.
                        if item.item.contains('#') {
                            key = format!("{k}:{key}");
                        }
                        comments.insert(key, lines);
                    }
                    parsed.push(f);
                }
                Err(d) => errors.push(locate(k, &d)),
            }
        }
        if !errors.is_empty() {
            return Err(BuildError::Sources(errors));
        }
        let items = elaborate_files(parsed).map_err(|ds| {
            let located = ds.iter().map(|d| {
                let mut e = locate(d.file, &d.diagnostic);
                if let Some((file, span)) = d.other {
                    let other = locate(file, &Diagnostic::error(span, ""));
                    e.message = format!(
                        "{} (first at {}:{}:{})",
                        e.message, other.file, other.line, other.column
                    );
                }
                e
            });
            BuildError::Sources(located.collect())
        })?;
        for it in &items {
            let at = |message: String| locate(it.file, &Diagnostic::error(it.name_span, message));
            if it.item.method_of().is_none()
                && let Err(e) = sophia_store::validate_path(&it.path)
            {
                errors.push(at(e.to_string()));
            }
            let mut unknown = BTreeSet::new();
            it.item.definition().walk(&mut |t| {
                if let Term::Prim(p) = t
                    && !config.identity.prims.contains_key(p)
                {
                    unknown.insert(p.clone());
                }
            });
            errors.extend(unknown.into_iter().map(|p| {
                at(format!(
                    "`{}` uses the primitive `{p}`, which `identity.prims` does not declare",
                    shown(it)
                ))
            }));
        }
        // One method of a generic function for each list of parameter types
        // (Generic Functions and Structs §5).
        let mut methods: Vec<(&Term, Vec<&Term>, &TreeItem)> = Vec::new();
        for it in &items {
            let Some(generic) = it.item.method_of() else {
                continue;
            };
            let types = signature(it.item.definition());
            match methods
                .iter()
                .find(|(g, t, _)| *g == generic && *t == types)
            {
                Some((.., first)) => {
                    let there = locate(
                        first.file,
                        &Diagnostic::error(first.name_span, String::new()),
                    );
                    let message = format!(
                        "`{}` has a method with these parameter types already, at {}:{}:{}",
                        shown(it),
                        there.file,
                        there.line,
                        there.column
                    );
                    errors.push(locate(it.file, &Diagnostic::error(it.name_span, message)));
                }
                None => methods.push((generic, types, it)),
            }
        }
        if !errors.is_empty() {
            return Err(BuildError::Sources(errors));
        }
        let (mut plan, records) = hash(&items, comments)?;
        plan.build
            .comments
            .extend(namespaces.into_iter().map(|(namespace, blocks)| {
                let [head, tail] = blocks.map(|b| {
                    // An empty line between two files' blocks.
                    b.into_iter().collect::<Vec<_>>().join(&String::new())
                });
                CommentSet::of_namespace(&namespace, NamespaceComments { head, tail })
            }));
        // `@index` was elaborated against a type that is one of these files':
        // now that it has an id, it must be the pinned one (B-042).
        let index = items
            .iter()
            .zip(&records)
            .find(|(it, _)| it.path == INDEX_TYPE);
        if let Some((_, Some(k))) = index
            && !is_index_type(&plan.build.records[*k].id)
        {
            errors.extend(items.iter().filter(|it| it.indexed).map(|it| {
                let message = format!(
                    "`{}`: `@index` needs the `{INDEX_TYPE}` it was made for, and these files define another",
                    shown(it)
                );
                locate(it.file, &Diagnostic::error(it.name_span, message))
            }));
            if !errors.is_empty() {
                return Err(BuildError::Sources(errors));
            }
        }
        // The mandatory checks (SPEC-003 §7) read the hashed definitions, so
        // they cannot change an id.
        let defs = plan.definitions();
        let mut checker = Checker::new(&defs);
        // A generic function has no definition to check.
        let checked = || {
            items
                .iter()
                .zip(&records)
                .filter_map(|(it, k)| Some((it, (*k)?)))
        };
        errors.extend(dispatch_faults(&items, &records, &plan, &defs, &locate));
        for (it, k) in checked() {
            let faults = checker.check_at(&plan.build.records[k].id);
            errors.extend(faults.iter().map(|f| {
                let message = f.fault.message(&|d| plan.name_of(d));
                let message = format!("`{}`: {message}", shown(it));
                let at = f.at.as_ref().and_then(|p| it.places.find(p));
                let span = at.unwrap_or(it.name_span);
                locate(it.file, &Diagnostic::error(span, message))
            }));
        }
        if !errors.is_empty() {
            return Err(BuildError::Sources(errors));
        }
        let mut undecided = Vec::new();
        if config.checks.types.is_some() {
            let prims = config.prim_types();
            let checker = sophialang_check::Checker {
                defs: &defs,
                prims: &prims,
                names: &|d| plan.name_of(d),
                steps: sophialang_check::STEPS,
            };
            for (it, k) in checked() {
                let verdict = checker.check(&plan.build.records[k].id);
                let at = |p: &sophialang_check::Problem| {
                    let message = format!("`{}`: {}", shown(it), p.message);
                    let span = it.places.find(&p.place).unwrap_or(it.name_span);
                    locate(it.file, &Diagnostic::error(span, message))
                };
                errors.extend(verdict.wrong.iter().map(at));
                undecided.extend(verdict.undecided.iter().map(at));
            }
        }
        if !errors.is_empty() {
            return Err(BuildError::Sources(errors));
        }
        plan.remarks = remarks;
        plan.undecided = undecided;
        Ok(plan)
    }
}

fn read_text(path: &Path, max: u64) -> Result<String> {
    use std::io::Read;
    let io = |error| BuildError::Io {
        path: path.into(),
        error,
    };
    let refused = |message: String| BuildError::Refused {
        path: path.into(),
        message,
    };
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(io)?;
    file.take(max + 1).read_to_end(&mut bytes).map_err(io)?;
    if bytes.len() as u64 > max {
        return Err(refused(format!("the file is larger than {max} bytes")));
    }
    String::from_utf8(bytes).map_err(|_| refused("the file is not UTF-8".into()))
}

/// A path as written in a namespace.
type Use = (String, String);

/// What a tree defines, hashed and ready to be written.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub build: SourceBuild,
    /// Names of definitions with holes, sorted.
    pub incomplete: Vec<String>,
    /// Calls of a generic function with a number of arguments none of its
    /// methods takes, sorted. Listed like holes, not refused.
    pub unmatched: Vec<String>,
    /// `#!` lines of the files, which are not kept: the prefix is Sophia's.
    pub remarks: Vec<SourceError>,
    /// What the type checker of `sophialang.toml` does not decide.
    pub undecided: Vec<SourceError>,
    /// Per full name, the paths its definition was resolved with.
    uses: BTreeMap<String, Vec<Use>>,
}

/// An item's name in a message: a method's is its generic function's.
fn shown(it: &TreeItem) -> String {
    // A built-in's method is of no namespace.
    if let Some(Term::Nominal(id)) = it.item.method_of()
        && let Some(name) = builtin_name(id)
    {
        return name.into();
    }
    it.path.split('#').next().unwrap_or(&it.path).to_string()
}

/// What the methods of a tree may not ask of a call: that it looks at what a
/// run cannot see (SP-016), or that it chooses between two methods where
/// neither is more specific (Generic Functions and Structs §5).
fn dispatch_faults(
    items: &[TreeItem],
    records: &[Option<usize>],
    plan: &Plan,
    defs: &Records,
    locate: &dyn Fn(usize, &Diagnostic) -> SourceError,
) -> Vec<SourceError> {
    let mut errors = Vec::new();
    // By generic function: an item of the tree, or a built-in.
    type Table<'a> = Vec<(&'a TreeItem, MethodType)>;
    let mut tables: BTreeMap<(Option<u32>, Option<NominalId>), Table> = BTreeMap::new();
    for (it, k) in items.iter().zip(records) {
        let (Some(generic), Some(k)) = (it.item.method_of(), k) else {
            continue;
        };
        let table = match generic {
            Term::Draft(g) => (Some(*g), None),
            Term::Nominal(id) => (None, Some(*id)),
            _ => continue,
        };
        let found = defs.load(&plan.build.records[*k].id);
        let Some(ty) = found.map(|(def, group)| method_type(defs, &def, &group)) else {
            continue;
        };
        // What a built-in's method may be asks for its types (B-123).
        if let Term::Nominal(id) = generic
            && ty.unseen.is_none()
            && let Some(why) = builtin_methods::refusal(id, &ty)
        {
            let message = format!("`{}`: {why}", shown(it));
            errors.push(locate(it.file, &Diagnostic::error(it.name_span, message)));
            continue;
        }
        tables.entry(table).or_default().push((it, ty));
    }
    for table in tables.into_values() {
        let (items, types): (Vec<_>, Vec<_>) = table.into_iter().unzip();
        for fault in table_faults(defs, &types) {
            let (i, message) = match fault {
                Fault::Unseen(i, u) => {
                    let name = u.erased_by.map(|t| plan.name_of(&t));
                    let why = unseen_message(&u, name.as_deref());
                    (i, format!("a call could not choose this method: {why}"))
                }
                Fault::Ambiguous(i, first) => {
                    let first: &TreeItem = items[first];
                    let there = locate(
                        first.file,
                        &Diagnostic::error(first.name_span, String::new()),
                    );
                    let message = format!(
                        "some calls fit this method and the one at {}:{}:{}, and neither is more specific",
                        there.file, there.line, there.column
                    );
                    (i, message)
                }
            };
            let it = items[i];
            let message = format!("`{}`: {message}", shown(it));
            errors.push(locate(it.file, &Diagnostic::error(it.name_span, message)));
        }
    }
    errors
}

/// The calls in `items` whose number of arguments no method of the called
/// generic function takes (Generic Functions and Structs §5).
fn unmatched_calls(items: &[TreeItem]) -> Vec<String> {
    let mut arities: HashMap<u32, BTreeSet<usize>> = HashMap::new();
    let mut built_in: HashMap<NominalId, BTreeSet<usize>> = HashMap::new();
    for it in items {
        let taken = || parameters(it.item.definition()).len();
        match it.item.method_of() {
            Some(Term::Draft(g)) => {
                arities.entry(*g).or_default().insert(taken());
            }
            Some(Term::Nominal(id)) => {
                built_in.entry(*id).or_default().insert(taken());
            }
            _ => {}
        }
    }
    let is_generic = |g: u32| {
        let item = items.get(g as usize);
        item.is_some_and(|i| i.item.nominal_kind() == Some(NominalKind::Generic))
    };
    let mut out = BTreeSet::new();
    for it in items {
        it.item.definition().clone().map_terms(&mut |t| {
            if let Term::App(head, args) = &t {
                let found = match &**head {
                    Term::Draft(g)
                        if is_generic(*g)
                            && !arities.get(g).is_some_and(|a| a.contains(&args.len())) =>
                    {
                        Some(items[*g as usize].path.as_str())
                    }
                    // An operator takes two; a built-in function what its
                    // methods take.
                    Term::Nominal(id)
                        if !built_in.get(id).is_some_and(|a| a.contains(&args.len())) =>
                    {
                        builtin_methods::extensible(id)
                            .filter(|n| builtin_methods::FUNCTIONS.contains(n))
                            // Vectors and matrices take these without a
                            // method (Array Values): `T[…]` has any number of
                            // arguments.
                            .filter(|n| match *n {
                                "getindex" => false,
                                "length" => args.len() != 1,
                                "size" => args.len() != 2,
                                "reshape" => args.len() != 3,
                                _ => true,
                            })
                    }
                    _ => None,
                };
                if let Some(name) = found {
                    let s = if args.len() == 1 { "" } else { "s" };
                    out.insert(format!(
                        "`{}` calls `{name}` with {} argument{s}, which no method of it takes",
                        shown(it),
                        args.len()
                    ));
                }
            }
            t
        });
    }
    out.into_iter().collect()
}

/// Hashes the tree's items. A relation and a struct are nominal: the id comes
/// from the full name, and the members are a relation's signature and rules
/// (S-ADR-0009) or a struct's layout.
/// Also gives the record of each item, by its place in the build.
fn hash(
    items: &[TreeItem],
    mut comments: HashMap<String, Comments>,
) -> Result<(Plan, Vec<Option<usize>>)> {
    // What `Term::Draft(i)` becomes: a relation's id, or the position among
    // the definitions, which come first in the batch.
    let mut position = 0;
    let to: Vec<Term> = items
        .iter()
        .map(|it| match it.item.nominal_kind() {
            Some(k) => Term::Nominal(named_nominal(k.as_str(), &it.path)),
            None => {
                position += 1;
                Term::Draft(position - 1)
            }
        })
        .collect();
    let settled = |it: &TreeItem| {
        it.item.definition().clone().map_terms(&mut |t| match t {
            Term::Draft(i) => to[i as usize].clone(),
            t => t,
        })
    };
    let (relations, definitions): (Vec<&TreeItem>, Vec<&TreeItem>) = items
        .iter()
        .partition(|it| it.item.nominal_kind().is_some());
    // A generic function has no member of its own: its methods are.
    let generic = |it: &&&TreeItem| it.item.nominal_kind() == Some(NominalKind::Generic);
    let signed: Vec<&TreeItem> = relations
        .iter()
        .filter(|it| !generic(it))
        .copied()
        .collect();
    let batch: Vec<Definition> = definitions
        .iter()
        .chain(&signed)
        .map(|it| settled(it))
        .collect();
    let records = normalise_batch(&batch, &mut Default::default())
        .map_err(|e| BuildError::NotHashed(e.to_string()))?;
    // Each entity's kind and id, in the order of `relations`.
    let ids: Vec<(&str, NominalId)> = relations
        .iter()
        .filter_map(|it| {
            let kind = it.item.nominal_kind()?.as_str();
            Some((kind, named_nominal(kind, &it.path)))
        })
        .collect();
    let mut members: HashMap<NominalId, Vec<usize>> = HashMap::new();
    let mut rules_join: HashSet<NominalId> = HashSet::new();
    let mut signature_at = definitions.len()..;
    for (kind, id) in &ids {
        if *kind == NominalKind::Generic.as_str() {
            members.entry(*id).or_default();
        } else {
            members.entry(*id).or_default().extend(signature_at.next());
        }
        if *kind == NominalKind::Relation.as_str() {
            rules_join.insert(*id);
        }
    }
    for (k, it) in definitions.iter().enumerate() {
        if let Some(Term::Draft(i)) = it.item.method_of()
            && let Term::Nominal(id) = &to[*i as usize]
            && let Some(m) = members.get_mut(id)
        {
            m.push(k);
        }
    }
    let mut built_in_members: BTreeMap<NominalId, Vec<usize>> = BTreeMap::new();
    for (k, it) in definitions.iter().enumerate() {
        if let Some(Term::Nominal(id)) = it.item.method_of() {
            built_in_members.entry(*id).or_default().push(k);
        }
    }
    for (k, def) in batch.iter().take(definitions.len()).enumerate() {
        if let Body::Rule { head, .. } = &def.body
            && let Term::App(h, _) = head
            && let Term::Nominal(id) = h.as_ref()
            && rules_join.contains(id)
            && let Some(m) = members.get_mut(id)
        {
            m.push(k);
        }
    }
    let mut names: Vec<(String, usize)> = definitions
        .iter()
        .enumerate()
        .filter(|(_, it)| it.item.method_of().is_none())
        .map(|(k, it)| (it.path.clone(), k))
        .collect();
    names.sort();
    let mut entities: Vec<SourceRelation> = relations
        .iter()
        .zip(ids)
        .map(|(it, (kind, id))| SourceRelation {
            path: it.path.clone(),
            lang: LANG.into(),
            kind: kind.into(),
            id,
            members: members.remove(&id).unwrap_or_default(),
        })
        .collect();
    entities.sort_by(|a, b| a.path.cmp(&b.path));
    let (mut content, mut signature_at) = (0.., definitions.len()..);
    let places: Vec<Option<usize>> = items
        .iter()
        .map(|it| match it.item.nominal_kind() {
            None => content.next(),
            Some(NominalKind::Generic) => None,
            Some(_) => signature_at.next(),
        })
        .collect();
    let sets = items
        .iter()
        .zip(&places)
        .filter_map(|(it, k)| {
            let (name, key) = match it.item.method_of() {
                // A built-in's methods keep their comments under its name,
                // wherever their text is.
                Some(Term::Nominal(id)) => (
                    builtin_name(id).unwrap_or_default().to_string(),
                    format!("{}:{}", it.file, it.path),
                ),
                Some(Term::Draft(i)) => (
                    items[*i as usize].path.clone(),
                    format!("{}:{}", it.file, it.path),
                ),
                _ => (it.path.clone(), it.path.clone()),
            };
            let target = match k {
                Some(k) => records[*k].id,
                None => named_nominal(NominalKind::Generic.as_str(), &it.path),
            };
            Some(CommentSet {
                name,
                target,
                comments: comments.remove(&key)?,
            })
        })
        .collect();
    let mut incomplete: Vec<String> = items
        .iter()
        .filter(|it| it.item.definition().is_incomplete())
        .map(shown)
        .collect();
    incomplete.sort();
    let unmatched = unmatched_calls(items);
    let uses = items
        .iter()
        // A method has no name to report a captured path under.
        .filter(|it| it.item.method_of().is_none())
        .map(|it| {
            let uses = it.uses.iter().map(|u| (it.namespace.clone(), u.clone()));
            (it.path.clone(), uses.collect())
        })
        .collect();
    // The kinds `Interface::load_sample` gives them.
    let built_ins = BUILTINS
        .iter()
        .map(|b| {
            let kind = builtin_kind(b).as_str();
            (builtin(b), LANG.into(), kind.into(), b.to_string())
        })
        .collect();
    let plan = Plan {
        build: SourceBuild {
            records,
            names,
            relations: entities,
            built_in_members: built_in_members.into_iter().collect(),
            comments: sets,
            built_ins,
        },
        incomplete,
        unmatched,
        remarks: Vec::new(),
        undecided: Vec::new(),
        uses,
    };
    Ok((plan, places))
}

/// A definition that means something else because a path in it does.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Captured {
    /// The definition's full name.
    pub name: String,
    /// The path as written.
    pub path: String,
    /// What it meant in the last build, and what it means now.
    pub was: String,
    pub now: String,
}

/// What a build did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub store: SourceReport,
    pub captured: Vec<Captured>,
}

impl Plan {
    /// Every full name with its id, sorted.
    pub fn ids(&self) -> BTreeMap<String, Digest> {
        let b = &self.build;
        let content = b.names.iter().map(|(p, k)| (p.clone(), b.records[*k].id));
        let nominal = b.relations.iter().map(|r| (r.path.clone(), r.id));
        content.chain(nominal).collect()
    }

    /// A name of a definition, or the start of its id.
    fn name_of(&self, id: &Digest) -> String {
        let b = &self.build;
        let found = b.names.iter().find(|(_, k)| b.records[*k].id == *id);
        let nominal = || b.relations.iter().find(|r| r.id == *id);
        found
            .map(|(p, _)| p.clone())
            .or_else(|| nominal().map(|r| r.path.clone()))
            .or_else(|| b.built_ins.iter().find(|n| n.0 == *id).map(|n| n.3.clone()))
            // No text can name it, and a type parameter's type has it.
            .or_else(|| (*id == builtin(BELOW)).then(|| BELOW.to_string()))
            .unwrap_or_else(|| id.short(12))
    }

    /// The definitions, for the checks and the interpreter.
    fn definitions(&self) -> Records {
        let b = &self.build;
        let kinds = [Kind::Layout, Kind::Abstract, Kind::Relation].map(Kind::as_str);
        let declarations = b.relations.iter().filter_map(|r| {
            let mut members = r.members.iter().map(|k| &b.records[*k]);
            let one = members.find(|m| kinds.contains(&m.kind.as_str()))?;
            Some((r.id, one.id))
        });
        let named = b.names.iter().map(|(n, k)| (b.records[*k].id, n.clone()));
        let names = b.relations.iter().map(|r| (r.id, r.path.clone()));
        Records::new(&b.records)
            .with_declarations(declarations.collect())
            .with_names(named.chain(names).collect())
    }

    /// Runs every `test` definition, in the order of their names.
    pub fn run_tests(&self, limits: sophialang_eval::Limits) -> Vec<TestResult> {
        let b = &self.build;
        let records = self.definitions();
        let id = |k: &usize| b.records[*k].id;
        let members = b.relations.iter().map(|r| (&r.id, &r.members));
        let built_in = b.built_in_members.iter().map(|(g, m)| (g, m));
        let world: BTreeMap<_, Vec<_>> = members
            .chain(built_in)
            .map(|(g, m)| (*g, m.iter().map(id).collect()))
            .collect();
        b.names
            .iter()
            .filter(|(_, k)| b.records[*k].kind == Kind::Test.as_str())
            .map(|(name, k)| {
                let ran = Ran::of(&records, &Methods(&world), &id(k), limits);
                TestResult {
                    name: name.clone(),
                    problem: ran.verdict.problem(&|d| self.name_of(d)),
                    kept: false,
                }
            })
            .collect()
    }

    /// Replaces what the store's last build defined ([`Store::replace_sources`]).
    pub fn write<B: Backend>(&self, store: &Store<B>) -> Result<Report> {
        let captured = if store.is_from_sources()? {
            store.read(|tx| self.captured(tx))?
        } else {
            Vec::new()
        };
        let report = store.replace_sources(&self.build)?;
        Ok(Report {
            store: report,
            captured,
        })
    }

    /// The names a definition of the last build referred to, whose paths, as
    /// they stand in the files now, mean something else among today's names
    /// than among that build's.
    fn captured(&self, tx: &dyn ReadTx) -> std::result::Result<Vec<Captured>, StoreError> {
        let old: HashMap<String, Target> = tx
            .names_under("", usize::MAX)?
            .into_iter()
            .map(|n| (n.path, n.target))
            .collect();
        let meaning = |ns: &str, path: &str, exists: &dyn Fn(&str) -> bool| {
            candidates(ns, path)
                .into_iter()
                .find(|c| exists(c))
                .map(|c| (c, false))
                .or_else(|| builtin_named(path).map(|_| (path.to_string(), true)))
        };
        let mut out = Vec::new();
        for (name, uses) in &self.uses {
            let Some(target) = old.get(name) else {
                continue;
            };
            let mut referred: Option<BTreeSet<Digest>> = None;
            for (ns, path) in uses {
                let was = meaning(ns, path, &|c| old.contains_key(c));
                let now = meaning(ns, path, &|c| self.uses.contains_key(c));
                let (Some(was), Some(now)) = (was, now) else {
                    continue;
                };
                if was == now {
                    continue;
                }
                // Not the path of a reference written since then: the old
                // definition did refer to it.
                let old_id = match (was.1, old.get(&was.0)) {
                    (true, _) => builtin_named(path),
                    (false, t) => t.map(Target::digest),
                };
                if referred.is_none() {
                    referred = Some(references(tx, target)?);
                }
                if !old_id.is_some_and(|i| referred.as_ref().is_some_and(|r| r.contains(&i))) {
                    continue;
                }
                let say = |(name, built_in): (String, bool)| {
                    if built_in {
                        format!("the built-in {name}")
                    } else {
                        name
                    }
                };
                out.push(Captured {
                    name: name.clone(),
                    path: path.clone(),
                    was: say(was),
                    now: say(now),
                });
            }
        }
        out.sort();
        Ok(out)
    }
}

/// Everything a named definition refers to: outside its recursive group, in
/// it, and nominal entities. For a relation, what its signature refers to; for a
/// struct, its field types.
fn references(
    tx: &dyn ReadTx,
    target: &Target,
) -> std::result::Result<BTreeSet<Digest>, StoreError> {
    let ids = match target {
        Target::Content(id) => vec![*id],
        Target::Nominal(id) => tx.relation(id)?.into_iter().map(|e| e.member).collect(),
    };
    let mut out = BTreeSet::new();
    for id in ids {
        let Some(r) = tx.record(&id)? else { continue };
        if matches!(target, Target::Nominal(_)) && !matches!(r.kind.as_str(), "relation" | "layout")
        {
            continue;
        }
        if r.component_size > 1 {
            out.extend(tx.component(&r.component)?.into_iter().map(|m| m.id));
        }
        out.extend(r.refs);
        out.extend(r.nominal_refs);
    }
    Ok(out)
}
