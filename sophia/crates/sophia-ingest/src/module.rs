//! Julia modules through `moonkale-content-id`'s module-level resolver
//! (normaliser v5; [[SPEC-008 Module-Level Julia Resolution]], step 2 of
//! SR-116). Julia resolves names per module, and a package is one module
//! spread over `include`d files. The crate resolves and identifies a whole
//! module; this file reads the files (the crate does no IO), finds the
//! package root, and turns the crate's definitions into Sophia records. The
//! prototype this replaced was ported into the crate from Sophia `eb549c6`.
//! See `module.md`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use moonkale_content_id::julia::{self, DefKey, ModuleFile};
use moonkale_content_id::{
    Budget, ContentIdError, Identity, Syntax, Tree, definition, is_definition, parse,
};
use sophia_hash::Record;

use crate::code::{
    CodeError, Def, JuliaScopes, definitions, julia_extends, julia_scopes, to_record,
};

pub use moonkale_content_id::julia::{
    MAX_MODULE_BYTES, MAX_MODULE_FILES, MODULE_STEPS_BASE, MODULE_STEPS_PER_BYTE,
};

/// The normaliser recorded on module-resolved Julia records: Moonkale's,
/// so the ids are the ones Moonkale publishes.
pub fn normaliser() -> String {
    format!("moonkale-wp66@{}", moonkale_content_id::NORMALIZER_VERSION)
}

/// The caller's job (SPEC-008 §4): a package's root is `src/<name>.jl`,
/// where `<name>` is `Project.toml`'s `name`. Returns (name, root). A name
/// that is not a Julia identifier (a path, say) names no package.
pub fn package_root(dir: &Path) -> Option<(String, PathBuf)> {
    let toml = std::fs::read_to_string(dir.join("Project.toml")).ok()?;
    let name = project_name(&toml)?;
    let root = dir.join("src").join(format!("{name}.jl"));
    root.exists().then_some((name, root))
}

/// The top-level `name = "…"` or `name = '…'` of a `Project.toml`: the keys
/// before the first table header. Not a TOML parser; a value written in
/// another way (an escape, a multi-line string) names nothing.
fn project_name(toml: &str) -> Option<String> {
    let value = toml
        .lines()
        .map(str::trim)
        .take_while(|l| !l.starts_with('['))
        .find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == "name").then(|| v.trim())
        })?;
    let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let (name, rest) = value[1..].split_once(quote)?;
    let rest = rest.trim_start();
    let identifier = name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    (identifier && (rest.is_empty() || rest.starts_with('#'))).then(|| name.to_string())
}

#[derive(Debug, thiserror::Error)]
pub enum ModuleError {
    #[error("{0}")]
    Code(#[from] CodeError),
    #[error("{0}")]
    ContentId(#[from] ContentIdError),
    #[error("io: {0}")]
    Io(String),
    #[error("module too large: {0}")]
    Limit(String),
}

/// One source file of a module, with the module path it was included at
/// (empty for the root file).
#[derive(Debug, Clone)]
pub struct SourceFile {
    pub path: String,
    pub text: String,
    pub base_module: Vec<String>,
}

/// Files in include order, from a root file. Only `include("literal")`
/// is followed; other include calls are **dynamic** and recorded, because
/// they may add definitions the resolver cannot see.
#[derive(Debug, Clone, Default)]
pub struct Discovered {
    pub files: Vec<SourceFile>,
    /// (file index, module path) of each dynamic include.
    pub dynamic: Vec<(usize, Vec<String>)>,
}

/// Reads a module from its root file, following literal includes in order
/// (depth first, as Julia evaluates them). A file is read once per module
/// it is included into: Julia evaluates `include("x.jl")` in each module
/// that calls it, and a second include into the same module defines the
/// same methods again ([[Julia Conformance]] part 9). A file that includes
/// itself, directly or through others, from another module (a `module` block
/// around the `include`) has no end; that include is recorded as dynamic.
/// The walk keeps its own stack, so a long chain of includes cannot
/// overflow the thread's (issue #42).
///
/// Every file must lie inside the package: the root file's directory, or
/// its parent when that directory is `src` (old packages include
/// `../deps/deps.jl`). An include by an absolute path, by `..` or through a
/// symbolic link that leaves the package is refused (G-BUG-25, Gemini review
/// of 2026-12-04: `Path::join` with an absolute path replaces the base).
pub fn discover(root: &Path) -> Result<Discovered, ModuleError> {
    let io = |p: &Path, e: std::io::Error| ModuleError::Io(format!("{}: {e}", p.display()));
    let root_dir = root.canonicalize().map_err(|e| io(root, e))?;
    let root_dir = root_dir.parent().unwrap_or(Path::new("/"));
    let package = match root_dir.file_name() {
        Some(n) if n == "src" => root_dir.parent().unwrap_or(root_dir),
        _ => root_dir,
    }
    .to_path_buf();
    let mut walk = Walk {
        package,
        d: Discovered::default(),
        bytes: 0,
        seen: HashSet::new(),
        open: Vec::new(),
    };
    walk.enter(root.to_path_buf(), Vec::new(), None)?;
    while let Some(top) = walk.open.last_mut() {
        let Some(inc) = top.includes.next() else {
            walk.open.pop();
            continue;
        };
        let me = top.file;
        let mut module = walk.d.files[me].base_module.clone();
        module.extend(inc.module);
        match inc.path {
            Some(rel) => {
                let path = Path::new(&walk.d.files[me].path)
                    .parent()
                    .unwrap_or(Path::new("."))
                    .join(rel);
                walk.enter(path, module, Some(me))?;
            }
            None => walk.d.dynamic.push((me, module)),
        }
    }
    Ok(walk.d)
}

/// A file whose includes are being followed.
struct Open {
    file: usize,
    canon: PathBuf,
    includes: std::vec::IntoIter<julia::Include>,
}

struct Walk {
    package: PathBuf,
    d: Discovered,
    bytes: usize,
    seen: HashSet<(PathBuf, Vec<String>)>,
    /// The chain of includes from the root to the file being read.
    open: Vec<Open>,
}

impl Walk {
    fn enter(
        &mut self,
        path: PathBuf,
        base: Vec<String>,
        from: Option<usize>,
    ) -> Result<(), ModuleError> {
        let io = |e: std::io::Error| ModuleError::Io(format!("{}: {e}", path.display()));
        let canon = path.canonicalize().map_err(io)?;
        if !canon.starts_with(&self.package) {
            return Err(ModuleError::Io(format!(
                "{}: outside the package {}",
                path.display(),
                self.package.display()
            )));
        }
        if !self.seen.insert((canon.clone(), base.clone())) {
            return Ok(());
        }
        // A new module path, but the file is already open above: a cycle.
        if let Some(from) = from
            && self.open.iter().any(|o| o.canon == canon)
        {
            self.d.dynamic.push((from, base));
            return Ok(());
        }
        if self.d.files.len() >= MAX_MODULE_FILES {
            return Err(ModuleError::Limit(format!(
                "more than {MAX_MODULE_FILES} files"
            )));
        }
        // One byte past what is left is enough to know the limit is passed.
        let left = (MAX_MODULE_BYTES - self.bytes) as u64;
        let mut read = Vec::new();
        std::fs::File::open(&path)
            .map_err(io)?
            .take(left + 1)
            .read_to_end(&mut read)
            .map_err(io)?;
        if read.len() as u64 > left {
            return Err(ModuleError::Limit(format!(
                "more than {MAX_MODULE_BYTES} bytes"
            )));
        }
        self.bytes += read.len();
        let text = String::from_utf8(read)
            .map_err(|_| ModuleError::Io(format!("{}: not UTF-8", path.display())))?;
        let tree = parse("julia", &text, &mut Budget::new())?;
        let includes = julia::includes(&text, &tree).into_iter();
        self.open.push(Open {
            file: self.d.files.len(),
            canon,
            includes,
        });
        self.d.files.push(SourceFile {
            path: path.display().to_string(),
            text,
            base_module: base,
        });
        Ok(())
    }
}

/// What ingesting a module produced.
pub struct Ingested {
    /// Per file: the identified definitions and their records.
    pub files: Vec<(String, Vec<(Def, Record)>)>,
    /// Refused definitions, by the crate's error (`DependencyRefused` for a
    /// definition that refers to a refused one).
    pub refused: BTreeMap<String, usize>,
    pub references: usize,
    pub cross_file_references: usize,
    /// Calls to generic functions (several methods): drawn, not in ids.
    pub calls_generic: Vec<(u32, (usize, usize), String)>,
    /// The crate's result, for checks.
    pub module: julia::JuliaModule,
    /// For each identified definition (by record id), the generic
    /// functions it uses (from `calls_generic`), each as module path plus
    /// name: the crate resolves a use in the user's own module.
    pub uses_generic: HashMap<sophia_hash::Digest, Vec<Vec<String>>>,
}

/// The definition node with exactly this span.
fn node_at(tree: &Tree, start: usize, end: usize) -> Option<Syntax<'_>> {
    let mut n = tree.root_node().descendant_for_byte_range(start, end);
    while let Some(x) = n {
        if x.start_byte() == start && x.end_byte() == end && is_definition("julia", x) {
            return Some(x);
        }
        n = x.parent();
    }
    None
}

/// Resolves and identifies a whole module with the crate, and builds
/// records. A record's bytes are the canonical parts, re-derived from the
/// crate's references (the same input gives the same encoding).
pub fn ingest(d: &Discovered) -> Result<Ingested, ModuleError> {
    let mut trees = Vec::new();
    for f in &d.files {
        trees.push(parse("julia", &f.text, &mut Budget::new())?);
    }
    let files: Vec<ModuleFile> = d
        .files
        .iter()
        .zip(&trees)
        .map(|(f, t)| ModuleFile {
            text: &f.text,
            tree: t,
            module: f.base_module.clone(),
        })
        .collect();
    let dynamic: Vec<Vec<String>> = d.dynamic.iter().map(|(_, m)| m.clone()).collect();
    let jm = julia::module(&files, &dynamic)?;
    let ids: HashMap<DefKey, Identity> = jm
        .definitions
        .iter()
        .filter_map(|x| x.identity.as_ref().ok().map(|i| (x.key, i.clone())))
        .collect();
    let mut refused = BTreeMap::new();
    for x in &jm.definitions {
        if let Err(e) = &x.identity {
            *refused.entry(format!("{e:?}")).or_default() += 1;
        }
    }
    // Sophia's view of each definition (kind, name), by span.
    let mine: Vec<HashMap<(usize, usize), Def>> = d
        .files
        .iter()
        .zip(&trees)
        .map(|(f, t)| {
            definitions("julia", t.root_node(), &f.text)
                .into_iter()
                .map(|(x, _)| ((x.start, x.end), x))
                .collect()
        })
        .collect();
    // Modules and `import`s across all files: which function a method
    // extends depends on them (a generic is (module, name), not a name).
    let mut scopes = JuliaScopes::default();
    for (f, t) in d.files.iter().zip(&trees) {
        julia_scopes(t.root_node(), &f.text, &f.base_module, &mut scopes);
    }
    let norm = normaliser();
    let mut out: Vec<(String, Vec<(Def, Record)>)> = d
        .files
        .iter()
        .map(|f| (f.path.clone(), Vec::new()))
        .collect();
    let mut budget = Budget::with_steps(
        MODULE_STEPS_BASE
            + MODULE_STEPS_PER_BYTE * d.files.iter().map(|f| f.text.len()).sum::<usize>(),
    );
    for x in &jm.definitions {
        if !ids.contains_key(&x.key) {
            continue;
        }
        let (f, start, end) = (x.key.0 as usize, x.key.1, x.key.2);
        let node = node_at(&trees[f], start, end)
            .ok_or_else(|| ModuleError::Io(format!("no definition at {start}:{end}")))?;
        let refs: HashMap<(usize, usize), DefKey> = x.references.iter().copied().collect();
        let parts = definition("julia", node, &d.files[f].text, &refs, &mut budget)?;
        let mut def = mine[f].get(&(start, end)).cloned().unwrap_or(Def {
            language: "julia".into(),
            name: x.name.clone().unwrap_or_default(),
            kind: node.kind().to_string(),
            start,
            end,
            name_span: None,
            qualified: x.name.is_none(),
            module: Vec::new(),
            extends: None,
            path_derived: false,
            diagnostic: None,
        });
        def.module = x.module.clone();
        julia_extends(&mut def, &scopes);
        out[f].1.push((
            def.clone(),
            to_record("julia", &def, &parts, &ids, x.key, &norm),
        ));
    }
    // Which definition each generic use is in: the innermost one around
    // its span. Since v6 the crate reports only uses the encoding read as
    // non-local names, so parameters and type parameters are not listed.
    let mut uses_generic: HashMap<sophia_hash::Digest, Vec<Vec<String>>> = HashMap::new();
    for (f, span, name) in &jm.calls_generic {
        let around = jm
            .definitions
            .iter()
            .filter(|x| x.key.0 == *f && x.key.1 <= span.0 && span.1 <= x.key.2)
            .min_by_key(|x| x.key.2 - x.key.1);
        let Some(around) = around else { continue };
        if let Some(id) = ids.get(&around.key) {
            let mut g = around.module.clone();
            g.push(name.clone());
            let v = uses_generic
                .entry(sophia_hash::Digest(id.digest))
                .or_default();
            if !v.contains(&g) {
                v.push(g);
            }
        }
    }
    let references = jm.definitions.iter().map(|x| x.references.len()).sum();
    let cross_file_references = jm
        .definitions
        .iter()
        .flat_map(|x| x.references.iter().filter(move |(_, t)| t.0 != x.key.0))
        .count();
    Ok(Ingested {
        files: out,
        refused,
        references,
        cross_file_references,
        calls_generic: jm.calls_generic.clone(),
        module: jm,
        uses_generic,
    })
}
