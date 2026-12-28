//! Elaboration: surface items → core definitions. Resolves names (locals,
//! the items of the same text, the store, built-ins, constructors), turns
//! binders into de Bruijn indices, and reports what did not resolve as
//! warnings (unresolved names are allowed: SPEC-003 §4). See `elab.md`.

use std::collections::HashMap;

use crate::places::Places;
use sophia_hash::Digest;
use sophialang_core::builtin_methods::extensible;
use sophialang_core::methods::parameters;
use sophialang_core::samples::builtin;
use sophialang_core::well_formed::BELOW;
use sophialang_core::{
    Aspect, Binder, Body, Case, Constructor, Definition, Field, Kind, Lit, NominalKind, Term,
};

use crate::ast::*;
use crate::diagnostic::{Diagnostic, Span};
use crate::resolve::{
    BOOL_CASES, Env, Found, INDEX_TYPE, builtin_name, builtin_named, candidates, is_bool,
    is_index_type, resolve_global,
};

/// One parsed definition. `Term::Draft(i)` refers to the i-th item.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Definition {
        name: String,
        def: Definition,
    },
    /// A relation is nominal (S-ADR-0009): the store creates it, and its
    /// signature joins it.
    Relation {
        name: String,
        signature: Definition,
    },
    /// A generic function is a nominal entity with methods and no
    /// definition of its own: `none` stands where one would be.
    Generic {
        name: String,
        none: Definition,
    },
    /// A method has no name of its own: `name` tells it apart in its text.
    /// `generic` is `Term::Draft` of an item of the text or `Term::Nominal`.
    Method {
        name: String,
        generic: Term,
        def: Definition,
    },
    /// An abstract type is nominal: its record joins the entity.
    Abstract {
        name: String,
        record: Definition,
    },
    /// A struct is nominal too: its layout joins the entity.
    Struct {
        name: String,
        layout: Definition,
    },
}

impl Item {
    pub fn name(&self) -> &str {
        match self {
            Item::Definition { name, .. }
            | Item::Relation { name, .. }
            | Item::Generic { name, .. }
            | Item::Method { name, .. }
            | Item::Abstract { name, .. }
            | Item::Struct { name, .. } => name,
        }
    }

    pub fn definition(&self) -> &Definition {
        match self {
            Item::Definition { def, .. } => def,
            Item::Relation { signature, .. } => signature,
            Item::Struct { layout, .. } => layout,
            Item::Abstract { record, .. } => record,
            Item::Generic { none, .. } => none,
            Item::Method { def, .. } => def,
        }
    }

    /// The generic function this is a method of.
    pub fn method_of(&self) -> Option<&Term> {
        match self {
            Item::Method { generic, .. } => Some(generic),
            _ => None,
        }
    }

    /// The kind of nominal entity the name stands for, with [`Item::definition`]
    /// as the entity's member. `None`: the name is the definition itself.
    pub fn nominal_kind(&self) -> Option<NominalKind> {
        match self {
            Item::Definition { .. } | Item::Method { .. } => None,
            Item::Generic { .. } => Some(NominalKind::Generic),
            Item::Relation { .. } => Some(NominalKind::Relation),
            Item::Struct { .. } => Some(NominalKind::Struct),
            Item::Abstract { .. } => Some(NominalKind::Abstract),
        }
    }
}

pub struct Elab<'a> {
    pub env: &'a dyn Env,
    pub ns: &'a str,
    items: &'a [SItem],
    scope: Scope,
    pub warnings: Vec<Diagnostic>,
    /// Set when `items` are those of a whole source tree ([`crate::tree`]).
    tree: Option<TreeNames<'a>>,
    /// Where the current item's nodes are written.
    places: Places,
    /// The node of the last expression elaborated.
    place: u32,
    /// Whether the current item writes `@index`.
    indexed: bool,
}

/// How paths resolve in a source tree: to its items by full name, and to
/// nothing in a store.
struct TreeNames<'a> {
    by_name: &'a HashMap<String, u32>,
    /// Every path looked up for the current item, as written.
    uses: std::cell::RefCell<Vec<String>>,
}

/// The name the `k`-th leading lambda of `t` binds.
fn lambda_name(mut t: &Term, k: usize) -> &str {
    for _ in 0..k {
        if let Term::Lam { body, .. } = t {
            t = body;
        }
    }
    match t {
        Term::Lam { binder, .. } => &binder.name,
        _ => "_",
    }
}

/// The parameter types of a method: what tells the methods of one generic
/// function apart.
pub fn signature(def: &Definition) -> Vec<&Term> {
    let params = parameters(def);
    params.into_iter().map(|p| p.1).collect()
}

/// What elaborating one item of a source tree gives.
pub(crate) struct InTree {
    pub item: Item,
    pub places: Places,
    pub warnings: Vec<Diagnostic>,
    /// The non-local paths it was resolved with, sorted.
    pub uses: Vec<String>,
    /// Whether it writes `@index`.
    pub indexed: bool,
}

/// Elaborates the `k`-th of a source tree's items, written in `ns`.
pub(crate) fn elaborate_in_tree(
    items: &[SItem],
    by_name: &HashMap<String, u32>,
    ns: &str,
    k: usize,
) -> R<InTree> {
    let mut e = Elab {
        env: &crate::resolve::EmptyEnv,
        ns,
        items,
        scope: Scope::default(),
        warnings: Vec::new(),
        tree: Some(TreeNames {
            by_name,
            uses: Default::default(),
        }),
        places: Places::default(),
        place: 0,
        indexed: false,
    };
    let item = e.item(&items[k])?;
    let mut uses = e.tree.map(|t| t.uses.into_inner()).unwrap_or_default();
    uses.sort();
    uses.dedup();
    Ok(InTree {
        item,
        places: e.places,
        warnings: e.warnings,
        uses,
        indexed: e.indexed,
    })
}

/// Names in scope, innermost last, indexed by name, so a variable's de
/// Bruijn index costs O(1) instead of a scan of the scope (SP-015: deep
/// chains of binders).
#[derive(Default)]
struct Scope {
    names: Vec<String>,
    at: HashMap<String, Vec<usize>>,
}

impl Scope {
    fn push(&mut self, n: String) {
        self.at.entry(n.clone()).or_default().push(self.names.len());
        self.names.push(n);
    }
    fn pop(&mut self) {
        if let Some(n) = self.names.pop()
            && let Some(v) = self.at.get_mut(&n)
        {
            v.pop();
        }
    }
    fn truncate(&mut self, len: usize) {
        while self.names.len() > len {
            self.pop();
        }
    }
    fn clear(&mut self) {
        self.truncate(0);
    }
    fn len(&self) -> usize {
        self.names.len()
    }
    /// The de Bruijn index of the innermost binder named `name`.
    fn index(&self, name: &str) -> Option<u32> {
        let i = *self.at.get(name)?.last()?;
        Some((self.names.len() - 1 - i) as u32)
    }
}

type R<T> = Result<T, Diagnostic>;

pub fn elaborate(env: &dyn Env, ns: &str, items: &[SItem]) -> R<(Vec<Item>, Vec<Diagnostic>)> {
    for (i, a) in items.iter().enumerate() {
        if items[..i].iter().any(|b| b.name == a.name) {
            return Err(Diagnostic::error(
                a.name_span,
                format!("`{}` is defined twice in this text", a.name),
            ));
        }
    }
    let mut e = Elab {
        env,
        ns,
        items,
        scope: Scope::default(),
        warnings: Vec::new(),
        tree: None,
        places: Places::default(),
        place: 0,
        indexed: false,
    };
    let out = items.iter().map(|it| e.item(it)).collect::<R<Vec<_>>>()?;
    Ok((out, e.warnings))
}

/// What a path outside any binder means in a text of `items`, or `None`.
pub(crate) fn resolve_path(
    env: &dyn Env,
    ns: &str,
    items: &[SItem],
    path: &[String],
) -> Option<Term> {
    Elab {
        env,
        ns,
        items,
        scope: Scope::default(),
        warnings: Vec::new(),
        tree: None,
        places: Places::default(),
        place: 0,
        indexed: false,
    }
    .path(path)
}

/// What a type is applied to: `List` of `List(Int64)`.
pub(crate) fn applied(mut t: &Term) -> &Term {
    while let Term::App(head, _) = t {
        t = head;
    }
    t
}

fn any() -> Term {
    Term::Nominal(builtin("Any"))
}

impl Elab<'_> {
    fn item(&mut self, it: &SItem) -> R<Item> {
        self.scope.clear();
        self.places = Places::new(it.span);
        let name = it.name.clone();
        let def = match &it.body {
            SBody::Generic => {
                return Ok(Item::Generic {
                    name,
                    none: Definition {
                        kind: Kind::Relation,
                        ty: None,
                        body: Body::None,
                    },
                });
            }
            SBody::Method { generic, body } => return self.method(it, generic, body),
            SBody::Sugar { params, ret, body } => {
                let mut binders = Vec::new();
                let mut domains = Vec::new();
                let mut domain_places = Vec::new();
                for p in params {
                    let (domain, place) = match &p.ty {
                        Some(t) => (self.expr(t)?, self.place),
                        None => (any(), self.places.node(it.span, Vec::new())),
                    };
                    domains.push(domain);
                    domain_places.push(place);
                    binders.push(Binder {
                        name: p.name.clone(),
                        usage: p.usage,
                        implicit: p.implicit,
                    });
                    self.scope.push(p.name.clone());
                }
                let ret = self.expr(ret)?;
                let mut type_place = self.place;
                let body = self.expr(body)?;
                let mut body_place = self.place;
                self.scope.clear();
                // The Π and λ chains around them are written nowhere.
                for domain in domain_places.into_iter().rev() {
                    type_place = self.places.node(it.span, vec![domain, type_place]);
                    body_place = self.places.node(it.span, vec![body_place]);
                }
                self.places.part(type_place);
                self.places.part(body_place);
                let mut ty = ret;
                for (b, d) in binders.iter().zip(domains).rev() {
                    ty = Term::Pi {
                        binder: b.clone(),
                        domain: Box::new(d),
                        codomain: Box::new(ty),
                    };
                }
                let mut value = body;
                for b in binders.iter().rev() {
                    value = Term::Lam {
                        binder: Binder::named(b.name.clone()),
                        domain: None,
                        body: Box::new(value),
                    };
                }
                Definition::method(ty, value)
            }
            SBody::Typed { ty, body } => {
                let ty = self.part(ty)?;
                Definition::method(ty, self.part(body)?)
            }
            SBody::Constant { ty, value } => {
                let ty = self.part(ty)?;
                Definition::constant(ty, self.part(value)?)
            }
            SBody::Data { ty, constructors } => {
                let ty = self.part(ty)?;
                let cs = constructors
                    .iter()
                    .map(|(n, t)| {
                        Ok(Constructor {
                            name: n.clone(),
                            ty: self.part(t)?,
                        })
                    })
                    .collect::<R<Vec<_>>>()?;
                Definition::data(ty, cs)
            }
            SBody::Layout { ty, fields } => Definition {
                kind: Kind::Layout,
                ty: self.struct_type(ty.as_ref())?,
                body: Body::Fields(
                    fields
                        .iter()
                        .map(|(n, t)| {
                            Ok(Field {
                                name: n.clone(),
                                ty: self.part(t)?,
                            })
                        })
                        .collect::<R<_>>()?,
                ),
            },
            SBody::Abstract { ty } => {
                let record = Definition {
                    kind: Kind::Abstract,
                    ty: Some(self.part(ty)?),
                    body: Body::None,
                };
                return Ok(Item::Abstract { name, record });
            }
            SBody::Struct { ty, fields } => {
                let ty = self.struct_type(ty.as_ref())?;
                let mut seen = std::collections::HashSet::new();
                let mut out = Vec::new();
                for (n, t) in fields {
                    if !seen.insert(n) {
                        return Err(Diagnostic::error(
                            t.span,
                            format!("`{name}` has two fields named `{n}`"),
                        ));
                    }
                    out.push(Field {
                        name: n.clone(),
                        ty: self.part(t)?,
                    });
                }
                let layout = Definition {
                    kind: Kind::Layout,
                    ty,
                    body: Body::Fields(out),
                };
                return Ok(Item::Struct { name, layout });
            }
            SBody::Relation { ty } => {
                let signature = Definition {
                    kind: Kind::Relation,
                    ty: Some(self.part(ty)?),
                    body: Body::None,
                };
                return Ok(Item::Relation { name, signature });
            }
            SBody::Postulate { ty } => Definition::postulate(self.part(ty)?),
            SBody::Test { body } => Definition::test(self.part(body)?),
            SBody::Rule {
                vars,
                weight,
                head,
                premises,
            } => {
                let weight = match weight {
                    None => None,
                    Some(w) => match &self.expr(w)? {
                        Term::Lit(l @ (Lit::Int64(_) | Lit::UInt64(_) | Lit::Float64(_))) => {
                            Some(l.clone())
                        }
                        _ => {
                            return Err(Diagnostic::error(
                                w.span,
                                "a rule weight must be a number",
                            ));
                        }
                    },
                };
                for v in vars {
                    self.scope.push(v.name.clone());
                }
                let head = self.part(head)?;
                let premises = premises
                    .iter()
                    .map(|p| self.part(p))
                    .collect::<R<Vec<_>>>()?;
                let vars = vars.iter().map(Self::binder).collect();
                Definition {
                    kind: Kind::Rule,
                    ty: None,
                    body: Body::Rule {
                        vars,
                        head,
                        premises,
                        weight,
                    },
                }
            }
        };
        Ok(Item::Definition { name, def })
    }

    /// A struct's declared type. Its parameters are in scope from here on.
    fn struct_type(&mut self, ty: Option<&SExpr>) -> R<Option<Term>> {
        let Some(mut at) = ty else { return Ok(None) };
        let ty = self.part(at)?;
        while let SKind::Pi(b, rest) = &at.kind {
            self.scope.push(b.name.clone());
            at = rest;
        }
        Ok(Some(ty))
    }

    /// [`Elab::expr`] for the next of the definition's terms.
    fn part(&mut self, e: &SExpr) -> R<Term> {
        let t = self.expr(e)?;
        self.places.part(self.place);
        Ok(t)
    }

    fn local(&self, name: &str) -> Option<u32> {
        self.scope.index(name)
    }

    fn item_index(&self, name: &str) -> Option<u32> {
        self.items
            .iter()
            .position(|it| it.name == name)
            .map(|i| i as u32)
    }

    fn found(f: Found) -> Term {
        match f {
            Found::Content(d) => Term::Ref(d),
            Found::Nominal(n) => Term::Nominal(n),
        }
    }

    /// Constructor names of a data type given as a term.
    fn ctor_names(&self, ty: &Term) -> Option<Vec<String>> {
        match ty {
            Term::Draft(i) => match &self.items.get(*i as usize)?.body {
                SBody::Data { constructors, .. } => {
                    Some(constructors.iter().map(|c| c.0.clone()).collect())
                }
                _ => None,
            },
            Term::Ref(d) => self.env.constructors(d),
            _ => None,
        }
    }

    /// The names a `match` on a struct may give its one case: the struct's
    /// own.
    fn struct_case(&self, ty: &Term) -> Option<Vec<String>> {
        let last = |p: &str| p.rsplit('.').next().unwrap_or(p).to_string();
        match ty {
            Term::Draft(i) => {
                let it = self.items.get(*i as usize)?;
                matches!(it.body, SBody::Struct { .. }).then(|| vec![last(&it.name)])
            }
            Term::Nominal(id) => {
                self.env.struct_fields(id)?;
                Some(self.env.names_of(id).iter().map(|p| last(p)).collect())
            }
            _ => None,
        }
    }

    /// Resolves a non-local path to a term, or `None`.
    fn path(&self, path: &[String]) -> Option<Term> {
        let joined = path.join(".");
        if let Some(tree) = &self.tree {
            tree.uses.borrow_mut().push(joined.clone());
            let found = candidates(self.ns, &joined)
                .iter()
                .find_map(|c| tree.by_name.get(c));
            if let Some(i) = found {
                return Some(Term::Draft(*i));
            }
            if let Some(b) = builtin_named(&joined) {
                return Some(Term::Nominal(b));
            }
        } else {
            if path.len() == 1
                && let Some(i) = self.item_index(&path[0])
            {
                return Some(Term::Draft(i));
            }
            if let Some(f) = resolve_global(self.env, self.ns, &joined) {
                return Some(Self::found(f));
            }
        }
        // `T.c`: constructor `c` of data type `T`.
        if path.len() >= 2 {
            let (last, init) = path.split_last().unwrap();
            if let Some(ty) = self.path(init)
                && let Some(j) = self
                    .ctor_names(&ty)
                    .and_then(|cs| cs.iter().position(|c| c == last))
            {
                return Some(Term::Con {
                    ty: Box::new(ty),
                    index: j as u32,
                });
            }
        }
        None
    }

    /// `@index(k)`: the offset of position `k`, as a value of
    /// [`INDEX_TYPE`], which must be the type that the constant names. In a
    /// tree the type is still a draft; the build compares it once it is
    /// hashed.
    fn position(&mut self, k: u64, span: Span) -> R<Term> {
        let base = u64::from(self.env.index_base());
        let fail = |message: String| Err(Diagnostic::error(span, message));
        let offset = match i64::try_from(k).ok().zip(k.checked_sub(base)) {
            Some((_, offset)) => offset as i64,
            None => {
                return fail(format!(
                    "`@index({k})` is no position: they count from {base} to {}",
                    i64::MAX
                ));
            }
        };
        let ty = if let Some(tree) = &self.tree {
            tree.uses.borrow_mut().push(INDEX_TYPE.into());
            match tree.by_name.get(INDEX_TYPE) {
                Some(i) => Term::Draft(*i),
                None => {
                    return fail(format!(
                        "`@index` needs `{INDEX_TYPE}`, which these files do not define"
                    ));
                }
            }
        } else {
            match self.env.lookup(INDEX_TYPE) {
                Some(Found::Content(d)) if is_index_type(&d) => Term::Ref(d),
                Some(_) => {
                    return fail(format!(
                        "`@index` needs the `{INDEX_TYPE}` it was made for, and the store's is another"
                    ));
                }
                None => {
                    return fail(format!(
                        "`@index` needs `{INDEX_TYPE}`, which the store does not have"
                    ));
                }
            }
        };
        self.indexed = true;
        Ok(Term::App(
            Box::new(Term::Con {
                ty: Box::new(ty),
                index: 0,
            }),
            vec![Term::Lit(Lit::Int64(offset))],
        ))
    }

    /// A method: a function, and the generic its path names.
    fn method(&mut self, it: &SItem, path: &[String], body: &SBody) -> R<Item> {
        let function = SItem {
            name: it.name.clone(),
            body: body.clone(),
            ..it.clone()
        };
        let Item::Definition { name, def } = self.item(&function)? else {
            return Err(Diagnostic::error(it.name_span, "a method is a function"));
        };
        // `y -> …` under the parameters is the same term as one parameter
        // more, so a call would have to give it: only the text can tell.
        // The typed form writes no parameters, so there they all count.
        if let SBody::Sugar { params, .. } = body
            && parameters(&def).len() > params.len()
        {
            let extra = match &def.body {
                Body::Term(t) => lambda_name(t, params.len()),
                _ => "_",
            };
            return Err(Diagnostic::error(
                it.name_span,
                format!(
                    "`{}` would take `{extra}` as one more parameter: write it as a parameter, \
                     or bind the function with `let` first",
                    path.join(".")
                ),
            ));
        }
        self.scope.clear();
        if let [op @ ("==" | "!=")] = path.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            return Err(Diagnostic::error(
                it.name_span,
                format!("methods of `{op}` are not supported yet: it compares values by structure"),
            ));
        }
        let generic = match self.path(path) {
            Some(Term::Draft(i))
                if matches!(
                    self.items.get(i as usize).map(|x| &x.body),
                    Some(SBody::Generic)
                ) =>
            {
                Term::Draft(i)
            }
            // An operator or a built-in function. Which parameter types it
            // may have is checked once the types are known.
            Some(Term::Nominal(n)) if extensible(&n).is_some() => Term::Nominal(n),
            // The interface asks the store what kind of entity it is.
            Some(Term::Nominal(n)) if self.tree.is_none() && builtin_name(&n).is_none() => {
                Term::Nominal(n)
            }
            _ => {
                return Err(Diagnostic::error(
                    it.name_span,
                    format!("`{}` is not a generic function", path.join(".")),
                ));
            }
        };
        Ok(Item::Method { name, generic, def })
    }

    fn binder(b: &SBinder) -> Binder {
        Binder {
            name: b.name.clone(),
            usage: b.usage,
            implicit: b.implicit,
        }
    }

    /// Elaborates an expression with an explicit stack of steps instead of
    /// recursion (SP-015): any depth on every target, wasm included. Steps
    /// run in order; `Eval` pushes a term, `Build` pops its subterms.
    pub fn expr(&mut self, e: &SExpr) -> R<Term> {
        let mut steps: Vec<Step> = vec![Step::Eval(e)];
        let mut vals: Vec<Term> = Vec::new();
        // The node of each value, in step with `vals`.
        let mut at: Vec<u32> = Vec::new();
        while let Some(step) = steps.pop() {
            match step {
                Step::Eval(e) => {
                    self.plan(e, &mut steps, &mut vals)?;
                    if vals.len() > at.len() {
                        // `T.c` is one name and a `Con` around its type.
                        let mut term = vals.last();
                        let mut depth = 0;
                        while let Some(Term::Con { ty, .. }) = term {
                            depth += 1;
                            term = Some(ty);
                        }
                        let mut node = self.places.node(e.span, Vec::new());
                        for _ in 0..depth {
                            node = self.places.node(e.span, vec![node]);
                        }
                        // `@index(k)`: the constructor around its type, and
                        // the offset.
                        if let Some(Term::App(..)) = vals.last() {
                            let ty = self.places.node(e.span, Vec::new());
                            let con = self.places.node(e.span, vec![ty]);
                            let offset = self.places.node(e.span, Vec::new());
                            node = self.places.node(e.span, vec![con, offset]);
                        }
                        at.push(node);
                    }
                }
                Step::Push(n) => self.scope.push(n),
                Step::Pop => self.scope.pop(),
                Step::Truncate(n) => self.scope.truncate(n),
                Step::MatchCases(e) => self.plan_cases(e, &mut steps, &vals)?,
                Step::Build(b, span) => {
                    let t = self.build(b, &mut vals);
                    let mut children = at.split_off(vals.len().min(at.len()));
                    // A child the text does not write comes first: the
                    // function of `a + b`, the domain of a bare arrow.
                    for _ in children.len()..t.children().len() {
                        children.insert(0, self.places.node(span, Vec::new()));
                    }
                    at.push(self.places.node(span, children));
                    vals.push(t);
                }
            }
        }
        self.place = match at.pop() {
            Some(place) => place,
            None => self.places.node(e.span, Vec::new()),
        };
        Ok(vals.pop().unwrap_or_default())
    }

    /// Plans one syntax node: a leaf's term goes to `vals`; an inner node
    /// pushes its steps.
    fn plan<'e>(&mut self, e: &'e SExpr, steps: &mut Vec<Step<'e>>, vals: &mut Vec<Term>) -> R<()> {
        let mut seq: Vec<Step<'e>> = Vec::new();
        let leaf = |vals: &mut Vec<Term>, t: Term| {
            vals.push(t);
            Ok(())
        };
        match &e.kind {
            SKind::Path(p) => {
                if p.len() == 1
                    && let Some(i) = self.local(&p[0])
                {
                    return leaf(vals, Term::Var(i));
                }
                let t = match self.path(p) {
                    Some(t) => t,
                    None => {
                        self.warnings.push(Diagnostic::warning(
                            e.span,
                            format!("`{}` is not defined; stored as unresolved", p.join(".")),
                        ));
                        Term::Unresolved(p.clone())
                    }
                };
                return leaf(vals, t);
            }
            SKind::Unresolved(p) => {
                self.warnings.push(Diagnostic::warning(
                    e.span,
                    format!("`{}` is stored as unresolved", p.join(".")),
                ));
                return leaf(vals, Term::Unresolved(p.clone()));
            }
            SKind::HashRef(h) => {
                return leaf(
                    vals,
                    Term::Ref(
                        h.parse::<Digest>()
                            .map_err(|_| Diagnostic::error(e.span, "bad content id"))?,
                    ),
                );
            }
            SKind::NominalRef(h) => {
                return leaf(
                    vals,
                    Term::Nominal(
                        h.parse::<Digest>()
                            .map_err(|_| Diagnostic::error(e.span, "bad nominal id"))?,
                    ),
                );
            }
            SKind::Int(v) => return leaf(vals, Term::Lit(Lit::Int64(*v))),
            SKind::UInt(v) => return leaf(vals, Term::Lit(Lit::UInt64(*v))),
            SKind::Float(b) => return leaf(vals, Term::Lit(Lit::Float64(*b))),
            SKind::Str(s) => return leaf(vals, Term::Lit(Lit::String(s.clone()))),
            SKind::Char(c) => return leaf(vals, Term::Lit(Lit::Char(*c))),
            SKind::Bool(b) => return leaf(vals, Term::Lit(Lit::Bool(*b))),
            SKind::Type(l) => return leaf(vals, Term::Type(*l)),
            SKind::Prop => return leaf(vals, Term::Prop),
            SKind::Prim(n) => return leaf(vals, Term::Prim(n.clone())),
            SKind::Builtin(n) => return leaf(vals, Term::Nominal(builtin(n))),
            SKind::Member(k) => return leaf(vals, Term::Member(*k)),
            SKind::Index(k) => {
                let term = self.position(*k, e.span)?;
                return leaf(vals, term);
            }
            SKind::Hole(t) => seq.extend([Step::Eval(t), Step::Build(Build::Hole, e.span)]),
            SKind::Below(t) => seq.extend([Step::Eval(t), Step::Build(Build::Below, e.span)]),
            SKind::Unsafe(a, t) => {
                seq.extend([Step::Eval(t), Step::Build(Build::Unsafe(*a), e.span)])
            }
            SKind::ConIndex(t, j) => {
                seq.extend([Step::Eval(t), Step::Build(Build::Con(*j), e.span)])
            }
            SKind::Call(h, args) => {
                seq.push(Step::Eval(h));
                seq.extend(args.iter().map(Step::Eval));
                seq.push(Step::Build(Build::App(args.len()), e.span));
            }
            SKind::BinOp(op, l, r) => seq.extend([
                Step::Eval(l),
                Step::Eval(r),
                Step::Build(Build::BinOp(op), e.span),
            ]),
            SKind::Lam(b, body) => {
                seq.extend(b.ty.iter().map(|t| Step::Eval(t)));
                seq.extend([Step::Push(b.name.clone()), Step::Eval(body), Step::Pop]);
                seq.push(Step::Build(
                    Build::Lam(Self::binder(b), b.ty.is_some()),
                    e.span,
                ));
            }
            SKind::Pi(b, cod) => {
                seq.extend(b.ty.iter().map(|t| Step::Eval(t)));
                seq.extend([Step::Push(b.name.clone()), Step::Eval(cod), Step::Pop]);
                seq.push(Step::Build(
                    Build::Pi(Self::binder(b), b.ty.is_some()),
                    e.span,
                ));
            }
            SKind::Let(b, value, body) => {
                seq.extend(b.ty.iter().map(|t| Step::Eval(t)));
                seq.extend([
                    Step::Eval(value),
                    Step::Push(b.name.clone()),
                    Step::Eval(body),
                    Step::Pop,
                ]);
                seq.push(Step::Build(
                    Build::Let(Self::binder(b), b.ty.is_some()),
                    e.span,
                ));
            }
            SKind::Match {
                scrutinee,
                data,
                motive,
                ..
            } => {
                seq.push(Step::Eval(scrutinee));
                seq.extend(data.iter().chain(motive).map(|x| Step::Eval(x)));
                // Constructor names come from the elaborated data type.
                seq.push(Step::MatchCases(e));
            }
            SKind::Annot(..) | SKind::Implicit(_) | SKind::Usage(..) => {
                return Err(Diagnostic::error(
                    e.span,
                    "a binder form is only allowed before `->` or `-->`",
                ));
            }
        }
        steps.extend(seq.into_iter().rev());
        Ok(())
    }

    /// A match's cases, once its scrutinee, data type and motive are
    /// elaborated (on top of `vals`): constructors resolved by name, bodies scheduled.
    fn plan_cases<'e>(&mut self, e: &'e SExpr, steps: &mut Vec<Step<'e>>, vals: &[Term]) -> R<()> {
        let SKind::Match {
            data,
            motive,
            cases,
            ..
        } = &e.kind
        else {
            return Ok(());
        };
        let names = if data.is_some() {
            let below = usize::from(motive.is_some());
            vals.iter().nth_back(below).and_then(|d| {
                if is_bool(d) {
                    return Some(BOOL_CASES.map(String::from).to_vec());
                }
                self.ctor_names(applied(d))
            })
        } else {
            None
        };
        // A struct's one case goes by the struct's name, any of them.
        let of_struct = data.is_some().then(|| {
            let below = usize::from(motive.is_some());
            vals.iter()
                .nth_back(below)
                .and_then(|d| self.struct_case(applied(d)))
        });
        let of_struct = of_struct.flatten().unwrap_or_default();
        let mut seq: Vec<Step<'e>> = Vec::new();
        let mut meta = Vec::new();
        for c in cases {
            let constructor = match &c.pattern {
                Pattern::Index(j) => *j,
                Pattern::Name(n) if of_struct.contains(n) => 0,
                Pattern::Name(n) => names
                    .as_ref()
                    .and_then(|ns| ns.iter().position(|x| x == n))
                    .ok_or_else(|| {
                        Diagnostic::error(
                            c.span,
                            format!("`{n}` is not a constructor of the matched type"),
                        )
                    })? as u32,
            };
            let n0 = self.scope.len();
            seq.extend(c.binders.iter().map(|b| Step::Push(b.name.clone())));
            seq.extend([Step::Eval(&c.body), Step::Truncate(n0)]);
            let binders = c.binders.iter().map(Self::binder).collect();
            meta.push((constructor, binders));
        }
        seq.push(Step::Build(
            Build::Match {
                has_data: data.is_some(),
                has_motive: motive.is_some(),
                cases: meta,
            },
            e.span,
        ));
        steps.extend(seq.into_iter().rev());
        Ok(())
    }

    /// Pops a node's subterms (in evaluation order) and builds it.
    fn build(&mut self, b: Build, vals: &mut Vec<Term>) -> Term {
        let mut pop = || vals.pop().unwrap_or_default();
        match b {
            Build::Hole => Term::Hole(Box::new(pop())),
            Build::Below => Term::app(Term::Nominal(builtin(BELOW)), [pop()]),
            Build::Unsafe(a) => Term::Unsafe(a, Box::new(pop())),
            Build::Con(j) => Term::Con {
                ty: Box::new(pop()),
                index: j,
            },
            Build::App(n) => {
                let mut args: Vec<Term> = (0..n).map(|_| pop()).collect();
                args.reverse();
                let h = pop();
                Term::App(Box::new(h), args)
            }
            Build::BinOp(op) => {
                let r = pop();
                let l = pop();
                Term::App(Box::new(Term::Nominal(builtin(op))), vec![l, r])
            }
            Build::Lam(binder, has_domain) => {
                let body = pop();
                let domain = if has_domain {
                    Some(Box::new(pop()))
                } else {
                    None
                };
                Term::Lam {
                    binder,
                    domain,
                    body: Box::new(body),
                }
            }
            Build::Pi(binder, has_domain) => {
                let codomain = pop();
                let domain = if has_domain { pop() } else { any() };
                Term::Pi {
                    binder,
                    domain: Box::new(domain),
                    codomain: Box::new(codomain),
                }
            }
            Build::Let(binder, has_ty) => {
                let body = pop();
                let value = pop();
                let ty = if has_ty { Some(Box::new(pop())) } else { None };
                Term::Let {
                    binder,
                    ty,
                    value: Box::new(value),
                    body: Box::new(body),
                }
            }
            Build::Match {
                has_data,
                has_motive,
                cases,
            } => {
                let mut bodies: Vec<Term> = (0..cases.len()).map(|_| pop()).collect();
                bodies.reverse();
                let motive = has_motive.then(|| Box::new(pop()));
                let data = if has_data {
                    Some(Box::new(pop()))
                } else {
                    None
                };
                let scrutinee = pop();
                let cases = cases
                    .into_iter()
                    .zip(bodies)
                    .map(|((constructor, binders), body)| Case {
                        constructor,
                        binders,
                        body,
                    })
                    .collect();
                Term::Match {
                    scrutinee: Box::new(scrutinee),
                    data,
                    motive,
                    cases,
                }
            }
        }
    }
}

/// One step of the elaborator's machine ([`Elab::expr`]).
enum Step<'e> {
    Eval(&'e SExpr),
    Push(String),
    Pop,
    Truncate(usize),
    /// Resolve a match's constructors and schedule its case bodies.
    MatchCases(&'e SExpr),
    /// Build a node, written at the range.
    Build(Build<'e>, Span),
}

/// How to build a node from the subterms on top of the value stack.
enum Build<'e> {
    Hole,
    Below,
    Unsafe(Aspect),
    Con(u32),
    App(usize),
    BinOp(&'e str),
    Lam(Binder, bool),
    Pi(Binder, bool),
    Let(Binder, bool),
    Match {
        has_data: bool,
        has_motive: bool,
        cases: Vec<(u32, Vec<Binder>)>,
    },
}
