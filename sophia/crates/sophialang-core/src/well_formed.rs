//! The mandatory checks of a stored definition (SPEC-003 §7): its shape,
//! scoping, constructors, erasure and arity. No types. See `well_formed.md`.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::LazyLock;

use sophia_hash::{Digest, NominalId};

use crate::definition::{Body, Definition, Kind, Place};
use crate::load::Definitions;
use crate::samples::builtin;
use crate::term::{Binder, Lit, Term, Usage};

/// The most faults reported for one definition.
pub const MAX_FAULTS: usize = 20;

/// The built-in types.
pub const TYPES: [&str; 15] = [
    "Any",
    "Bool",
    "Char",
    "Float64",
    "Int64",
    "Nothing",
    "Ptr",
    "String",
    "UInt64",
    "Vector",
    "Matrix",
    "Number",
    "Real",
    "Integer",
    "AbstractFloat",
];

/// The abstract ones of [`TYPES`], but for `Any`.
pub const ABSTRACT: [&str; 4] = ["Number", "Real", "Integer", "AbstractFloat"];

/// The abstract type that a built-in type is directly within, as in Julia.
/// `Bool` is no number: `true + true` stays an error.
pub fn builtin_parent(name: &str) -> Option<&'static str> {
    Some(match name {
        "Int64" | "UInt64" => "Integer",
        "Float64" => "AbstractFloat",
        "Integer" | "AbstractFloat" => "Real",
        "Real" => "Number",
        _ => return None,
    })
}

/// `Below(T)`, the types within `T`: as the type of a type parameter its
/// bound, and at the end of a type's declared type its parent.
pub const BELOW: &str = "Below";

/// The `T` of `Below(T)`.
pub fn below(t: &Term) -> Option<&Term> {
    match t {
        Term::App(head, args) => match (&**head, &args[..]) {
            (Term::Nominal(id), [t]) if *id == builtin(BELOW) => Some(t),
            _ => None,
        },
        _ => None,
    }
}

/// Whether what has this type is a type: `Type` or `Below(T)`.
pub fn is_sort(t: &Term) -> bool {
    matches!(t, Term::Type(_)) || below(t).is_some()
}

/// What a declared type gives in the end.
fn end(mut t: &Term) -> &Term {
    while let Term::Pi { codomain, .. } = t {
        t = codomain;
    }
    t
}

/// The built-in functions that take values only.
const OPERATORS: [&str; 11] = ["+", "-", "*", "/", "==", "!=", "<", "<=", ">", ">=", "vect"];

/// A definition, a struct, or a constructor of a `data`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Callee {
    Definition(Digest),
    Constructor(String),
}

/// A broken rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// Its record or a member of its recursive group is missing or broken.
    Unreadable,
    /// The kind does not go with the declared type or the body.
    Shape {
        kind: Kind,
        wants: &'static str,
    },
    /// A rule's weight is no number.
    Weight,
    /// `Var(i)` with fewer than `i + 1` binders around it.
    Unbound(u32),
    /// `Member(k)` of a smaller group.
    NoMember(u32),
    /// A reference to an unhashed definition.
    Draft,
    Missing(Digest),
    /// A constructor, or a `match`, of something that is no `data` type.
    NotData,
    /// `Con(Bool, j)`: the literals are its only values.
    BoolConstructor,
    NoConstructor {
        index: u32,
        of: usize,
    },
    SameCase(Callee),
    Fields {
        constructor: Callee,
        expected: usize,
        found: usize,
    },
    /// What a type says it is within is no abstract type.
    NoParent,
    /// A type is within itself, by way of its parents.
    ParentCycle,
    /// A variable with usage 0 in a place that computes.
    ErasedUsed(String),
    /// A function's parameter, or a field in a pattern, says another usage
    /// than the type does.
    Usage {
        name: String,
        says: Usage,
        declared: Usage,
    },
    TooMany {
        callee: Callee,
        takes: usize,
        given: usize,
    },
}

impl Fault {
    /// As text. `name` names a definition or a nominal entity.
    pub fn message(&self, name: &dyn Fn(&Digest) -> String) -> String {
        match self {
            Fault::Unreadable => "it cannot be read".into(),
            Fault::Shape { kind, wants } => format!("a {} needs {wants}", kind.as_str()),
            Fault::Weight => "a rule's weight must be a number".into(),
            Fault::Unbound(i) => format!("nothing binds the variable {i}"),
            Fault::NoMember(k) => format!("its recursive group has no member {k}"),
            Fault::Draft => "it refers to a definition without an id".into(),
            Fault::Missing(d) => format!("it refers to {}, which is not there", name(d)),
            Fault::NotData => "a constructor or a `match` of something that is no `data`".into(),
            Fault::BoolConstructor => "`Bool` has no constructors, only `true` and `false`".into(),
            Fault::NoConstructor { index, of } => {
                format!("there is no constructor {index}: the type has {of}")
            }
            Fault::SameCase(c) => format!("two cases for `{}`", callee(c, name)),
            Fault::Fields {
                constructor,
                expected,
                found,
            } => {
                format!(
                    "the case for `{}` names {found} fields, and it has {expected}",
                    callee(constructor, name)
                )
            }
            Fault::NoParent => "its parent is no abstract type".into(),
            Fault::ParentCycle => "its parents lead back to one of them".into(),
            Fault::ErasedUsed(n) => {
                format!("`{n}` is erased (usage 0), and is used where a value is computed")
            }
            Fault::Usage {
                name,
                says,
                declared,
            } => format!(
                "`{name}` is {}, and the declared type says {}",
                usage(*says),
                usage(*declared)
            ),
            Fault::TooMany {
                callee: c,
                takes,
                given,
            } => format!(
                "`{}` gets {given} arguments, and takes {takes}",
                callee(c, name)
            ),
        }
    }
}

fn callee(c: &Callee, name: &dyn Fn(&Digest) -> String) -> String {
    match c {
        Callee::Definition(d) => name(d),
        Callee::Constructor(c) => c.clone(),
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message(&|d| d.short(12)))
    }
}

fn usage(u: Usage) -> &'static str {
    match u {
        Usage::Zero => "erased",
        Usage::One => "linear",
        Usage::Many => "unrestricted",
    }
}

/// A fault and where it is; of several the same, the first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    pub fault: Fault,
    /// `None`: about the definition as a whole.
    pub at: Option<Place>,
}

/// What others see of a definition. References to its group are by id.
struct Interface {
    kind: Kind,
    ty: Option<Term>,
    constructors: Vec<(String, Term)>,
}

/// Checks definitions, and keeps the interfaces it has read.
pub struct Checker<'d> {
    defs: &'d dyn Definitions,
    known: HashMap<Digest, Option<Rc<Interface>>>,
    nominals: HashMap<NominalId, Declares>,
}

/// What is known of a nominal entity.
#[derive(Clone)]
enum Declares {
    Struct(Rc<Struct>),
    /// An abstract type's declared type.
    Abstract(Option<Term>),
    Other,
}

/// What others see of a struct.
struct Struct {
    /// The type of its constructor, of one with type parameters: these say
    /// what a call erases.
    ty: Option<Term>,
    /// How many type parameters it has. The constructor takes them first.
    params: usize,
    /// How many fields.
    fields: usize,
}

type Near = HashMap<Digest, Rc<Interface>>;

impl<'d> Checker<'d> {
    pub fn new(defs: &'d dyn Definitions) -> Self {
        Checker {
            defs,
            known: HashMap::new(),
            nominals: HashMap::new(),
        }
    }

    /// The faults of a definition, each once, at most [`MAX_FAULTS`].
    pub fn check(&mut self, id: &Digest) -> Vec<Fault> {
        self.check_at(id).into_iter().map(|f| f.fault).collect()
    }

    /// [`Checker::check`], with the place of each fault.
    pub fn check_at(&mut self, id: &Digest) -> Vec<Located> {
        let Some((def, group)) = self.defs.load(id) else {
            return vec![Located {
                fault: Fault::Unreadable,
                at: None,
            }];
        };
        let def = by_id(def, &group);
        // What it mentions, and what the interfaces of these mention.
        let mut near = Near::new();
        let mut refs = Vec::new();
        def.walk(&mut |t| refs.extend(reference(t)));
        for d in std::mem::take(&mut refs) {
            if let Some(i) = self.interface(&d)
                && near.insert(d, i.clone()).is_none()
            {
                let types = i.ty.iter().chain(i.constructors.iter().map(|c| &c.1));
                types.for_each(|t| t.walk(&mut |t| refs.extend(reference(t))));
            }
        }
        for d in refs {
            if !near.contains_key(&d)
                && let Some(i) = self.interface(&d)
            {
                near.insert(d, i);
            }
        }
        let parent = self.parent_fault(&def);
        let mut abstracts = HashSet::new();
        let mut structs = HashMap::new();
        def.walk(&mut |t| {
            let Term::Nominal(id) = t else { return };
            match self.nominal(id) {
                Declares::Struct(n) => drop(structs.insert(*id, n)),
                Declares::Abstract(_) => drop(abstracts.insert(*id)),
                Declares::Other => {}
            }
        });
        let mut w = Walk {
            near: &near,
            structs: &structs,
            abstracts: &abstracts,
            env: Vec::new(),
            work: Vec::new(),
            part: None,
            trail: Vec::new(),
            here: ROOT,
            faults: Vec::new(),
        };
        w.definition(&def);
        parent.into_iter().for_each(|f| w.fault(f));
        w.faults
    }

    fn nominal(&mut self, id: &NominalId) -> Declares {
        if let Some(n) = self.nominals.get(id) {
            return n.clone();
        }
        let declared = self.defs.declaration(id).and_then(|l| self.defs.load(&l));
        let n = match declared {
            Some((def, group)) if def.kind == Kind::Abstract => {
                Declares::Abstract(by_id(def, &group).ty)
            }
            Some((def, group)) => {
                let def = by_id(def, &group);
                match (def.struct_constructor(*id), &def.body) {
                    (Some(ty), Body::Fields(fs)) => {
                        let params = def.type_parameters().len();
                        Declares::Struct(Rc::new(Struct {
                            ty: (params > 0).then_some(ty),
                            params,
                            fields: fs.len(),
                        }))
                    }
                    _ => Declares::Other,
                }
            }
            None => Declares::Other,
        };
        self.nominals.insert(*id, n.clone());
        n
    }

    /// What is wrong with a type's parent. One that is not known here is
    /// left to the call that needs it.
    fn parent_fault(&mut self, def: &Definition) -> Option<Fault> {
        let last = end(def.ty.as_ref()?).clone();
        match def.kind {
            // Not shaped as one: that is the fault.
            Kind::Layout if !matches!(def.body, Body::Fields(_)) => return None,
            Kind::Abstract if !matches!(def.body, Body::None) => return None,
            // Without a parameter and a parent it has no declared type.
            Kind::Layout if def.ty.as_ref() == Some(&last) => {}
            Kind::Layout if matches!(last, Term::Type(0)) => return None,
            Kind::Layout => {}
            Kind::Data | Kind::Abstract if below(&last).is_some() => {}
            Kind::Abstract if !matches!(last, Term::Type(_)) => return Some(Fault::NoParent),
            _ => return None,
        }
        let mut seen = HashSet::new();
        let mut last = last;
        let mut first = true;
        loop {
            let Some(parent) = below(&last) else {
                return first.then_some(Fault::NoParent);
            };
            let id = match head(parent) {
                Term::Nominal(id) => *id,
                Term::Hole(_) | Term::Unresolved(_) => return None,
                _ => return Some(Fault::NoParent),
            };
            if ABSTRACT.iter().any(|n| builtin(n) == id) {
                return None;
            }
            if !seen.insert(id) {
                return Some(Fault::ParentCycle);
            }
            let ty = match self.nominal(&id) {
                Declares::Abstract(ty) => ty?,
                Declares::Other if self.defs.declaration(&id).is_none() => {
                    return is_builtin_type(&id).then_some(Fault::NoParent);
                }
                _ => return Some(Fault::NoParent),
            };
            last = end(&ty).clone();
            first = false;
        }
    }

    fn interface(&mut self, id: &Digest) -> Option<Rc<Interface>> {
        if let Some(i) = self.known.get(id) {
            return i.clone();
        }
        let i = self.defs.load(id).map(|(mut def, group)| {
            if let Body::Term(_) = def.body {
                def.body = Body::None;
            }
            let def = by_id(def, &group);
            Rc::new(Interface {
                kind: def.kind,
                ty: def.ty,
                constructors: match def.body {
                    Body::Constructors(cs) => cs.into_iter().map(|c| (c.name, c.ty)).collect(),
                    _ => Vec::new(),
                },
            })
        });
        self.known.insert(*id, i.clone());
        i
    }
}

/// With `Member(k)` as the member's id. One that does not exist stays.
fn by_id(def: Definition, group: &[Digest]) -> Definition {
    def.map_terms(&mut |t| match t {
        Term::Member(k) => match group.get(k as usize) {
            Some(d) => Term::Ref(*d),
            None => Term::Member(k),
        },
        t => t,
    })
}

fn reference(t: &Term) -> Option<Digest> {
    match t {
        Term::Ref(d) => Some(*d),
        _ => None,
    }
}

/// How a function's parameters are known: from its type, or from itself.
/// Only the outermost binders are read, so the term may come from another
/// scope.
#[derive(Clone, Copy)]
enum Spine<'t> {
    Type(&'t Term),
    Value(&'t Term),
}

impl<'t> Spine<'t> {
    /// The next parameter, its type, and what follows.
    fn step(self) -> Option<(&'t Binder, Option<Spine<'t>>, Spine<'t>)> {
        match self {
            Spine::Type(Term::Pi {
                binder,
                domain,
                codomain,
            }) => Some((binder, Some(Spine::Type(domain)), Spine::Type(codomain))),
            Spine::Value(Term::Lam {
                binder,
                domain,
                body,
            }) => {
                let domain = domain.as_deref().map(Spine::Type);
                Some((binder, domain, Spine::Value(body)))
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
struct Bound<'t> {
    name: &'t str,
    erased: bool,
    ty: Option<Spine<'t>>,
}

struct Task<'t> {
    term: &'t Term,
    /// How many binders are around the term, without `binds`.
    depth: usize,
    /// The binders between it and the term before, outermost first.
    binds: Vec<Bound<'t>>,
    /// Whether its value is computed at run time.
    computes: bool,
    expected: Option<Spine<'t>>,
    /// Its place, in the walk's trail.
    at: u32,
}

/// The place of a part's own term, which is no step of the trail.
const ROOT: u32 = u32::MAX;

#[derive(Clone, Copy)]
enum Matched<'t> {
    Data(&'t [(String, Term)]),
    /// Its one constructor has number 0.
    Struct(NominalId, &'t Struct),
    Bool,
    /// Not known here: incomplete, missing (reported there), or a struct
    /// without a known layout.
    Unknown,
    No,
}

struct Walk<'t> {
    near: &'t Near,
    structs: &'t HashMap<NominalId, Rc<Struct>>,
    abstracts: &'t HashSet<NominalId>,
    env: Vec<Bound<'t>>,
    work: Vec<Task<'t>>,
    /// Which of the definition's terms is being walked.
    part: Option<usize>,
    /// (the place above, the step from it). A place is its index here, so
    /// each node costs the same at any depth, and a path is built for a
    /// fault only.
    trail: Vec<(u32, u32)>,
    /// The place of the term being visited.
    here: u32,
    faults: Vec<Located>,
}

impl<'t> Walk<'t> {
    fn fault(&mut self, fault: Fault) {
        if self.faults.len() < MAX_FAULTS && !self.faults.iter().any(|f| f.fault == fault) {
            let mut path = Vec::new();
            let mut at = self.here;
            while at != ROOT {
                let (above, step) = self.trail[at as usize];
                path.push(step);
                at = above;
            }
            path.reverse();
            let at = self.part.map(|part| Place { part, path });
            self.faults.push(Located { fault, at });
        }
    }

    /// The place of the child `step` of the place `above`.
    fn step(&mut self, above: u32, step: usize) -> u32 {
        self.trail.push((above, step as u32));
        (self.trail.len() - 1) as u32
    }

    fn definition(&mut self, def: &'t Definition) {
        let wants = match (def.kind, &def.ty, &def.body) {
            (Kind::Method | Kind::Constant, Some(_), Body::Term(_))
            | (Kind::Data, Some(_), Body::Constructors(_))
            | (Kind::Layout, _, Body::Fields(_))
            | (Kind::Abstract | Kind::Relation | Kind::Postulate, Some(_), Body::None)
            | (Kind::Rule, None, Body::Rule { .. })
            | (Kind::Test, None, Body::Term(_)) => None,
            (Kind::Method | Kind::Constant, ..) => Some("a declared type and a term"),
            (Kind::Data, ..) => Some("a declared type and constructors"),
            (Kind::Layout, ..) => Some("fields"),
            (Kind::Abstract | Kind::Relation | Kind::Postulate, ..) => {
                Some("a declared type, and no body")
            }
            (Kind::Rule, ..) => Some("a head and premises, and no declared type"),
            (Kind::Test, ..) => Some("a term, and no declared type"),
        };
        if let Some(wants) = wants {
            self.fault(Fault::Shape {
                kind: def.kind,
                wants,
            });
        }
        if let Some(t) = &def.ty {
            self.run(0, t, Vec::new(), false, None);
        }
        // Parts are numbered as `Definition::terms` lists them.
        let first = usize::from(def.ty.is_some());
        match &def.body {
            Body::None => {}
            Body::Term(t) => {
                let declared = def.ty.as_ref().map(Spine::Type);
                self.run(first, t, Vec::new(), true, declared);
            }
            Body::Constructors(cs) => {
                for (i, c) in cs.iter().enumerate() {
                    self.run(first + i, &c.ty, Vec::new(), false, None);
                }
            }
            Body::Fields(fs) => {
                let params = def.type_parameters().into_iter();
                self.env
                    .extend(params.map(|(b, domain)| bound(b, Some(Spine::Type(domain)))));
                for (i, f) in fs.iter().enumerate() {
                    self.run(first + i, &f.ty, Vec::new(), false, None);
                }
                self.env.clear();
            }
            Body::Rule {
                vars,
                head,
                premises,
                weight,
            } => {
                match weight {
                    None | Some(Lit::Int64(_) | Lit::UInt64(_)) => {}
                    Some(Lit::Float64(x)) if !f64::from_bits(*x).is_nan() => {}
                    Some(_) => self.fault(Fault::Weight),
                }
                // A rule is matched, not run: nothing in it is erased.
                let vars: Vec<Bound> = vars.iter().map(|b| bound(b, None)).collect();
                self.run(first, head, vars.clone(), false, None);
                for (i, t) in premises.iter().enumerate() {
                    self.run(first + 1 + i, t, vars.clone(), false, None);
                }
            }
        }
    }

    /// Walks a term with a list of work: any depth. A subterm is finished
    /// before its siblings begin, so one environment serves all.
    fn run(
        &mut self,
        part: usize,
        term: &'t Term,
        binds: Vec<Bound<'t>>,
        computes: bool,
        expected: Option<Spine<'t>>,
    ) {
        self.part = Some(part);
        self.trail.clear();
        let depth = self.env.len();
        self.work.push(Task {
            term,
            depth,
            binds,
            computes,
            expected,
            at: ROOT,
        });
        while let Some(task) = self.work.pop() {
            self.env.truncate(task.depth);
            self.env.extend(task.binds);
            let first = self.work.len();
            self.here = task.at;
            self.visit(task.term, task.computes, task.expected);
            self.work[first..].reverse();
        }
        self.env.truncate(depth);
        // What is found next is about no term, until the next part.
        self.part = None;
        self.here = ROOT;
    }

    /// Adds a subterm to the work.
    fn child(
        &mut self,
        step: usize,
        term: &'t Term,
        binds: Vec<Bound<'t>>,
        computes: bool,
        expected: Option<Spine<'t>>,
    ) {
        let at = self.step(self.here, step);
        self.queue(at, term, binds, computes, expected);
    }

    /// Adds the term at the place `at` to the work.
    fn queue(
        &mut self,
        at: u32,
        term: &'t Term,
        binds: Vec<Bound<'t>>,
        computes: bool,
        expected: Option<Spine<'t>>,
    ) {
        self.work.push(Task {
            term,
            depth: self.env.len(),
            binds,
            computes,
            expected,
            at,
        });
    }

    fn visit(&mut self, t: &'t Term, computes: bool, expected: Option<Spine<'t>>) {
        match t {
            Term::Var(i) => match self.var(*i) {
                None => self.fault(Fault::Unbound(*i)),
                Some(b) if computes && b.erased => {
                    self.fault(Fault::ErasedUsed(b.name.into()));
                }
                Some(_) => {}
            },
            Term::Ref(d) => {
                if !self.near.contains_key(d) {
                    self.fault(Fault::Missing(*d));
                }
            }
            Term::Member(k) => self.fault(Fault::NoMember(*k)),
            Term::Draft(_) => self.fault(Fault::Draft),
            Term::Con { ty, index } => {
                match self.matched(ty) {
                    Matched::Data(cs) if *index as usize >= cs.len() => {
                        self.fault(Fault::NoConstructor {
                            index: *index,
                            of: cs.len(),
                        });
                    }
                    Matched::Struct(..) if *index > 0 => {
                        self.fault(Fault::NoConstructor {
                            index: *index,
                            of: 1,
                        });
                    }
                    Matched::Data(_) | Matched::Struct(..) | Matched::Unknown => {}
                    Matched::Bool => self.fault(Fault::BoolConstructor),
                    Matched::No => self.fault(Fault::NotData),
                }
                self.child(0, ty, Vec::new(), false, None);
            }
            Term::Lam {
                binder,
                domain,
                body,
            } => {
                let declared = expected.and_then(Spine::step);
                if let Some(d) = domain {
                    self.child(0, d, Vec::new(), false, None);
                }
                let own = domain.as_deref().map(Spine::Type);
                let ty = own.or(declared.and_then(|d| d.1));
                let b = self.agree(binder, declared.map(|d| d.0), ty);
                let at = usize::from(domain.is_some());
                self.child(at, body, vec![b], computes, declared.map(|d| d.2));
            }
            Term::App(..) => self.application(t, computes),
            Term::Pi {
                binder,
                domain,
                codomain,
            } => {
                self.child(0, domain, Vec::new(), false, None);
                let b = bound(binder, Some(Spine::Type(domain)));
                self.child(1, codomain, vec![b], false, None);
            }
            Term::Let {
                binder,
                ty,
                value,
                body,
            } => {
                if let Some(ty) = ty {
                    self.child(0, ty, Vec::new(), false, None);
                }
                let declared = ty.as_deref().map(Spine::Type);
                let b = bound(binder, declared.or(Some(Spine::Value(value))));
                let at = usize::from(ty.is_some());
                self.child(at, value, Vec::new(), computes && !b.erased, declared);
                self.child(at + 1, body, vec![b], computes, expected);
            }
            Term::Match {
                scrutinee,
                data,
                motive,
                cases,
            } => {
                self.child(0, scrutinee, Vec::new(), computes, None);
                let mut first = 1;
                for t in data.iter().chain(motive) {
                    self.child(first, t, Vec::new(), false, None);
                    first += 1;
                }
                let above = self.here;
                let of = data
                    .as_deref()
                    .map_or(Matched::Unknown, |d| self.matched(d));
                if let Matched::No = of {
                    self.fault(Fault::NotData);
                }
                let mut seen = HashSet::new();
                for (i, c) in cases.iter().enumerate() {
                    // A fault of a case is at its body, which its pattern
                    // is written beside.
                    self.here = self.step(above, first + i);
                    let j = c.constructor;
                    let numbered = || Callee::Constructor(j.to_string());
                    let (name, ty, count) = match of {
                        Matched::Data(cs) => match cs.get(j as usize) {
                            Some((n, ty)) => (
                                Callee::Constructor(n.clone()),
                                Some(Spine::Type(ty)),
                                cs.len(),
                            ),
                            None => (numbered(), None, cs.len()),
                        },
                        Matched::Struct(id, s) => {
                            (Callee::Definition(id), s.ty.as_ref().map(Spine::Type), 1)
                        }
                        Matched::Bool if j < 2 => {
                            (Callee::Constructor((j == 1).to_string()), None, 2)
                        }
                        Matched::Bool => (numbered(), None, 2),
                        Matched::Unknown | Matched::No => (numbered(), None, usize::MAX),
                    };
                    if j as usize >= count {
                        self.fault(Fault::NoConstructor {
                            index: j,
                            of: count,
                        });
                    } else {
                        let fields = match of {
                            Matched::Data(_) => ty.map(|t| self.arity(t).0),
                            Matched::Struct(_, s) => Some(s.params + s.fields),
                            Matched::Bool => Some(0),
                            _ => None,
                        };
                        if let Some(expected) = fields.filter(|n| *n != c.binders.len()) {
                            self.fault(Fault::Fields {
                                constructor: name.clone(),
                                expected,
                                found: c.binders.len(),
                            });
                        }
                    }
                    if !seen.insert(j) {
                        self.fault(Fault::SameCase(name));
                    }
                    let mut rest = ty;
                    let mut binds = Vec::with_capacity(c.binders.len());
                    for b in &c.binders {
                        let field = rest.and_then(Spine::step);
                        rest = field.map(|f| f.2);
                        binds.push(self.agree(b, field.map(|f| f.0), field.and_then(|f| f.1)));
                    }
                    self.here = above;
                    self.child(first + i, &c.body, binds, computes, expected);
                }
            }
            Term::Hole(ty) => self.child(0, ty, Vec::new(), false, None),
            Term::Unsafe(_, t) => self.child(0, t, Vec::new(), computes, expected),
            Term::Nominal(_)
            | Term::Type(_)
            | Term::Prop
            | Term::Lit(_)
            | Term::Prim(_)
            | Term::Unresolved(_) => {}
        }
    }

    /// A whole chain of calls, `f(a)(b, c)`, at once.
    fn application(&mut self, t: &'t Term, computes: bool) {
        let mut head = t;
        let mut groups = Vec::new();
        // The place of `head` as it goes down.
        let outer = self.here;
        let mut down = outer;
        loop {
            match head {
                Term::App(h, args) => {
                    groups.push((down, args));
                    head = h;
                }
                Term::Unsafe(_, t) => head = t,
                _ => break,
            }
            down = self.step(down, 0);
        }
        self.queue(down, head, Vec::new(), computes, None);
        let given = groups.iter().map(|g| g.1.len()).sum();
        // `Point(1, 2)`; in a type, `Point(A)` would be something else.
        let made = match head {
            Term::Con { ty, .. } => self.matched(ty),
            Term::Nominal(_) if computes => self.matched(head),
            _ => Matched::No,
        };
        let (ty, callee) = match head {
            _ if let Matched::Struct(_, s) = made => (s.ty.as_ref().map(Spine::Type), None),
            Term::Ref(d) => {
                let ty = self.near.get(d).and_then(|i| i.ty.as_ref());
                (ty.map(Spine::Type), Some(Callee::Definition(*d)))
            }
            Term::Con { ty, index } => match self.matched(ty) {
                Matched::Data(cs) => match cs.get(*index as usize) {
                    Some((n, ty)) => (Some(Spine::Type(ty)), Some(Callee::Constructor(n.clone()))),
                    None => (None, None),
                },
                _ => (None, None),
            },
            Term::Var(i) => (self.var(*i).and_then(|b| b.ty), None),
            Term::Hole(ty) => (Some(Spine::Type(ty)), None),
            Term::Lam { .. } => (Some(Spine::Value(head)), None),
            _ => (None, None),
        };
        if let Matched::Struct(id, s) = made
            && given > s.params + s.fields
        {
            self.fault(Fault::TooMany {
                callee: Callee::Definition(id),
                takes: s.params + s.fields,
                given,
            });
        }
        if let (Some(ty), Some(callee)) = (ty, callee) {
            let (takes, exact) = self.arity(ty);
            if exact && given > takes {
                self.fault(Fault::TooMany {
                    callee,
                    takes,
                    given,
                });
            }
        }
        // Which parameters a generic function's method erases is not known
        // here. A type can always be given to it: `size(A, xs)`.
        let generic = matches!(head, Term::Nominal(id)
            if matches!(self.matched(head), Matched::Unknown)
                && !OPERATORS.iter().any(|op| builtin(op) == *id));
        // A type that `getindex` is given first is the element type of a
        // vector, which the run computes.
        let typed = matches!(head, Term::Nominal(id) if *id == builtin("getindex"));
        let mut rest = ty;
        for (at, args) in groups.into_iter().rev() {
            for (i, arg) in args.iter().enumerate() {
                let p = rest.and_then(Spine::step);
                rest = p.map(|p| p.2);
                let erased = p.is_some_and(|p| p.0.usage == Usage::Zero)
                    || generic
                        && !(typed && i == 0)
                        && (self.is_type_parameter(arg) || self.is_type(arg));
                self.here = at;
                self.child(
                    i + 1,
                    arg,
                    Vec::new(),
                    computes && !erased,
                    p.and_then(|p| p.1),
                );
            }
        }
        self.here = outer;
    }

    /// How many arguments a function of this type takes, and whether it is
    /// sure that its result takes none.
    fn arity(&self, mut ty: Spine<'t>) -> (usize, bool) {
        let mut n = 0;
        while let Some((_, _, rest)) = ty.step() {
            n += 1;
            ty = rest;
        }
        let Spine::Type(t) = ty else {
            return (n, false);
        };
        let exact = match head(t) {
            Term::Type(_) | Term::Prop => true,
            Term::Nominal(id) if *id == builtin(BELOW) => true,
            Term::Nominal(id) => is_builtin_type(id) && *id != builtin("Any"),
            Term::Ref(d) => self.is_data(d),
            _ => false,
        };
        (n, exact)
    }

    /// A binder of a function or a pattern, where the type may declare one
    /// too. The text form leaves the usage to the type, so "unrestricted"
    /// here says nothing.
    fn agree(
        &mut self,
        b: &'t Binder,
        declared: Option<&'t Binder>,
        ty: Option<Spine<'t>>,
    ) -> Bound<'t> {
        let mut out = bound(b, ty);
        if let Some(d) = declared {
            if b.usage != Usage::Many && b.usage != d.usage {
                self.fault(Fault::Usage {
                    name: b.name.clone(),
                    says: b.usage,
                    declared: d.usage,
                });
            }
            out.erased |= d.usage == Usage::Zero;
        }
        out
    }

    fn var(&self, i: u32) -> Option<Bound<'t>> {
        let at = self.env.len().checked_sub(i as usize + 1)?;
        Some(self.env[at])
    }

    /// Whether it is an erased variable that stands for a type.
    fn is_type_parameter(&self, t: &Term) -> bool {
        let Term::Var(i) = t else { return false };
        let ty = self.var(*i).filter(|b| b.erased).and_then(|b| b.ty);
        matches!(ty, Some(Spine::Type(t)) if is_sort(t))
    }

    /// Whether it is a `data` or a built-in type, whatever it is applied to,
    /// or a struct with parameters that is given them and no field.
    fn is_type(&self, t: &Term) -> bool {
        match head(t) {
            Term::Ref(d) => self.is_data(d),
            Term::Nominal(id) if let Some(s) = self.structs.get(id) => {
                let mut given = 0;
                let mut t = t;
                while let Term::App(h, args) = t {
                    given += args.len();
                    t = h;
                }
                s.params > 0 && given == s.params
            }
            Term::Nominal(id) => is_builtin_type(id) || self.abstracts.contains(id),
            _ => false,
        }
    }

    fn is_data(&self, d: &Digest) -> bool {
        self.near.get(d).is_some_and(|i| i.kind == Kind::Data)
    }

    /// The constructors of a type, whatever it is applied to.
    fn matched(&self, ty: &Term) -> Matched<'t> {
        match head(ty) {
            Term::Ref(d) => match self.near.get(d) {
                Some(i) if i.kind == Kind::Data => Matched::Data(&i.constructors),
                Some(_) => Matched::No,
                None => Matched::Unknown,
            },
            Term::Nominal(id) if *id == builtin("Bool") => Matched::Bool,
            Term::Nominal(id) if is_builtin_type(id) || self.abstracts.contains(id) => Matched::No,
            Term::Nominal(id) => match self.structs.get(id) {
                Some(s) => Matched::Struct(*id, s),
                None => Matched::Unknown,
            },
            Term::Hole(_) | Term::Unresolved(_) | Term::Member(_) | Term::Draft(_) => {
                Matched::Unknown
            }
            _ => Matched::No,
        }
    }
}

fn bound<'t>(b: &'t Binder, ty: Option<Spine<'t>>) -> Bound<'t> {
    Bound {
        name: &b.name,
        erased: b.usage == Usage::Zero,
        ty,
    }
}

fn head(mut t: &Term) -> &Term {
    while let Term::App(h, _) = t {
        t = h;
    }
    t
}

/// Whether `id` is one of [`TYPES`].
pub fn is_builtin_type(id: &Digest) -> bool {
    static IDS: LazyLock<HashSet<Digest>> =
        LazyLock::new(|| TYPES.iter().map(|n| builtin(n)).collect());
    IDS.contains(id)
}
