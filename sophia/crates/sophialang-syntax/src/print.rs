//! Printer: core definitions → text in a rendering profile. Every name it
//! prints is checked to resolve back to the same thing (otherwise it prints
//! a hash literal), so text from an editable profile parses back to the same
//! content (SPEC-005 §5). See `print.md`.

use std::collections::{HashMap, HashSet};

use sophia_hash::{Digest, NominalId};
use sophialang_core::builtin_methods::extensible;
use sophialang_core::well_formed::below;
use sophialang_core::{Binder, Body, Case, Definition, Kind, Lit, Term, Usage};

use crate::lexer::{is_ident, quote_str};
use crate::profile::{Blocks, Profile};
use crate::resolve::{
    BOOL_CASES, Env, Found, INDEX_TYPE, KEYWORDS, builtin_name, infix_prec, is_bool, is_index_type,
    resolve_global, segment, spell_path, spell_segment, spellings,
};

/// One definition to print, with its short name. `index` is its canonical
/// index in its recursive group (for `Term::Member`), `id` its content id.
#[derive(Debug, Clone)]
pub struct ToPrint<'a> {
    pub name: &'a str,
    pub def: &'a Definition,
    pub id: Option<Digest>,
    pub index: u32,
    /// The definition is the member of the nominal entity of this name: a
    /// relation's signature prints as `relation NAME :: T` (S-ADR-0009), a
    /// struct's layout as `struct NAME`.
    pub nominal: bool,
}

pub struct Printer<'a> {
    env: &'a dyn Env,
    ns: &'a str,
    p: &'a Profile,
    group: &'a [ToPrint<'a>],
    scope: Scope,
    indent: usize,
    /// Whether each binder is used, from one pass over the item (see
    /// [`Uses`]). Saves an `occurs` walk per binder, which was quadratic in
    /// depth.
    uses: Uses,
    /// The item is a method of this generic function.
    method_of: Option<NominalId>,
}

/// What binds a variable. A case and the term in it can share an address,
/// so the kind of node is part of the key.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Site {
    Term(usize),
    Case(usize),
}

impl Site {
    fn term(t: &Term) -> Site {
        Site::Term(t as *const Term as usize)
    }
    fn case(c: &Case) -> Site {
        Site::Case(c as *const Case as usize)
    }
}

/// What one pass over an item's terms finds out ([`binder_uses`]).
#[derive(Default)]
struct Uses {
    /// Whether the binder in a slot of a binding node is used.
    used: HashMap<(Site, u32), bool>,
    /// Unresolved names of one segment: no binder may take one, or it would
    /// capture the name when the text is read back.
    free: HashSet<String>,
}

/// The names in scope, innermost last, with a count per name and, per base
/// name, the smallest suffix that might be free (`x_3`): all smaller ones
/// are taken. Lookups and fresh names cost O(1) amortised instead of a scan
/// of the scope, which made deep printing cubic (SP-015). Same results as
/// the scan.
#[derive(Default)]
struct Scope {
    names: Vec<String>,
    count: HashMap<String, usize>,
    hint: std::cell::RefCell<HashMap<String, usize>>,
}

impl Scope {
    fn contains(&self, n: &str) -> bool {
        self.count.get(n).is_some_and(|c| *c > 0)
    }
    fn len(&self) -> usize {
        self.names.len()
    }
    fn push(&mut self, n: String) {
        *self.count.entry(n.clone()).or_default() += 1;
        self.names.push(n);
    }
    fn pop(&mut self) {
        let Some(n) = self.names.pop() else { return };
        if let Some(c) = self.count.get_mut(&n) {
            *c -= 1;
        }
        // `base_k` is free again: the smallest free suffix may now be k.
        if let Some((base, k)) = n.rsplit_once('_')
            && let Ok(k) = k.parse::<usize>()
        {
            let mut h = self.hint.borrow_mut();
            if let Some(old) = h.get_mut(base) {
                *old = (*old).min(k);
            }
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
}

impl std::ops::Index<usize> for Scope {
    type Output = String;
    fn index(&self, i: usize) -> &String {
        &self.names[i]
    }
}

/// For every binder in `t`, whether its body uses it: one pass with an
/// explicit stack, any depth. Lam, Pi and Let bind slot 0; a match case
/// binds slot k. Also collects the unresolved names.
fn binder_uses(t: &Term, out: &mut Uses) {
    enum W<'t> {
        Visit(&'t Term),
        /// Open `n` binders.
        Bind(usize),
        /// Close `n` binders, recording each under (`key`, slot).
        Unbind(Site, usize),
    }
    let at = Site::term;
    let mut used: Vec<bool> = Vec::new();
    let mut work = vec![W::Visit(t)];
    while let Some(w) = work.pop() {
        match w {
            W::Bind(n) => used.extend(std::iter::repeat_n(false, n)),
            W::Unbind(key, n) => {
                for slot in (0..n).rev() {
                    let u = used.pop().unwrap_or(true);
                    out.used.insert((key, slot as u32), u);
                }
            }
            W::Visit(t) => {
                // Pushed in reverse: the last pushed runs first.
                match t {
                    Term::Var(i) => {
                        let n = used.len();
                        if (*i as usize) < n {
                            used[n - 1 - *i as usize] = true;
                        }
                    }
                    Term::Unresolved(path) => {
                        if let [name] = path.as_slice() {
                            out.free.insert(name.clone());
                        }
                    }
                    Term::Con { ty, .. } | Term::Hole(ty) | Term::Unsafe(_, ty) => {
                        work.push(W::Visit(ty))
                    }
                    Term::Lam { domain, body, .. } => {
                        work.extend([W::Unbind(at(t), 1), W::Visit(body), W::Bind(1)]);
                        work.extend(domain.iter().map(|d| W::Visit(d)));
                    }
                    Term::App(h, args) => {
                        work.extend(args.iter().rev().map(W::Visit));
                        work.push(W::Visit(h));
                    }
                    Term::Pi {
                        domain, codomain, ..
                    } => {
                        work.extend([
                            W::Unbind(at(t), 1),
                            W::Visit(codomain),
                            W::Bind(1),
                            W::Visit(domain),
                        ]);
                    }
                    Term::Let {
                        ty, value, body, ..
                    } => {
                        work.extend([
                            W::Unbind(at(t), 1),
                            W::Visit(body),
                            W::Bind(1),
                            W::Visit(value),
                        ]);
                        work.extend(ty.iter().map(|x| W::Visit(x)));
                    }
                    Term::Match {
                        scrutinee,
                        data,
                        motive,
                        cases,
                    } => {
                        for c in cases.iter().rev() {
                            let k = c.binders.len();
                            work.extend([
                                W::Unbind(Site::case(c), k),
                                W::Visit(&c.body),
                                W::Bind(k),
                            ]);
                        }
                        work.extend(motive.iter().chain(data.iter()).map(|x| W::Visit(x)));
                        work.push(W::Visit(scrutinee));
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Indentation stops growing after this many columns: nested blocks keep
/// their line breaks, but a text nested n levels deep stays O(n) in size
/// instead of O(n²) (SP-015). The parser ignores indentation.
const MAX_INDENT: usize = 64 * 4;

/// Prints definitions as one text.
pub fn print(env: &dyn Env, ns: &str, profile: &Profile, items: &[ToPrint]) -> String {
    if profile.core {
        return items
            .iter()
            .map(|i| format!("{} = {:#?}\n", i.name, i.def))
            .collect::<Vec<_>>()
            .join("\n");
    }
    let mut out = String::new();
    for (k, it) in items.iter().enumerate() {
        if k > 0 {
            out.push('\n');
        }
        let mut uses = Uses::default();
        for t in it.def.terms() {
            binder_uses(t, &mut uses);
        }
        let mut pr = Printer {
            env,
            ns,
            p: profile,
            group: items,
            scope: Scope::default(),
            indent: 0,
            uses,
            method_of: None,
        };
        out.push_str(&pr.item(it));
        out.push('\n');
    }
    out
}

/// One method of the generic function `generic`, as `method NAME(…)`, the
/// name as it is written from `ns`; that name is returned too.
pub fn print_method(
    env: &dyn Env,
    ns: &str,
    profile: &Profile,
    generic: NominalId,
    def: &Definition,
) -> (String, String) {
    let mut uses = Uses::default();
    for t in def.terms() {
        binder_uses(t, &mut uses);
    }
    let mut pr = Printer {
        env,
        ns,
        p: profile,
        group: &[],
        scope: Scope::default(),
        indent: 0,
        uses,
        method_of: Some(generic),
    };
    let name = pr.method_name(&generic);
    if profile.core {
        return (name.clone(), format!("method {name} = {def:#?}\n"));
    }
    let item = ToPrint {
        name: &name,
        def,
        id: None,
        index: 0,
        nominal: false,
    };
    let text = pr.item(&item);
    (name, text + "\n")
}

const ARROW: u8 = 0;
const ATOM: u8 = 4;

fn valid_ident(s: &str) -> bool {
    is_ident(s) && !KEYWORDS.contains(&s)
}

/// A name that is not a path (a field, a constructor, a primitive): as a
/// segment when it can be written as one, else as a string.
fn label(s: &str) -> String {
    spell_segment(s).unwrap_or_else(|| quote_str(s, '"'))
}

/// Whether `Var(depth)` occurs free in `t`, with an explicit stack: any
/// depth (SP-015).
fn occurs(t: &Term, depth: u32) -> bool {
    let mut stack = vec![(t, depth)];
    while let Some((t, d)) = stack.pop() {
        match t {
            Term::Var(i) if *i == d => return true,
            Term::Con { ty, .. } | Term::Hole(ty) | Term::Unsafe(_, ty) => stack.push((ty, d)),
            Term::Lam { domain, body, .. } => {
                stack.extend(domain.iter().map(|x| (x.as_ref(), d)));
                stack.push((body, d + 1));
            }
            Term::App(h, args) => {
                stack.push((h, d));
                stack.extend(args.iter().map(|a| (a, d)));
            }
            Term::Pi {
                domain, codomain, ..
            } => {
                stack.push((domain, d));
                stack.push((codomain, d + 1));
            }
            Term::Let {
                ty, value, body, ..
            } => {
                stack.extend(ty.iter().map(|x| (x.as_ref(), d)));
                stack.push((value, d));
                stack.push((body, d + 1));
            }
            Term::Match {
                scrutinee,
                data,
                motive,
                cases,
            } => {
                stack.push((scrutinee, d));
                stack.extend(data.iter().chain(motive.iter()).map(|x| (x.as_ref(), d)));
                stack.extend(cases.iter().map(|c| (&c.body, d + c.binders.len() as u32)));
            }
            _ => {}
        }
    }
    false
}

/// The printer's output before it is joined: a tree of pieces, so a parent
/// takes its children's text without copying it.
enum Doc {
    Text(String),
    Cat(Vec<Doc>),
}

/// Joins a [`Doc`] with an explicit stack: any depth, linear time.
fn flatten(d: Doc) -> String {
    let mut out = String::new();
    let mut stack = vec![d];
    while let Some(d) = stack.pop() {
        match d {
            Doc::Text(s) => out.push_str(&s),
            Doc::Cat(mut v) => {
                while let Some(x) = v.pop() {
                    stack.push(x);
                }
            }
        }
    }
    out
}

fn paren(d: Doc, level: u8, min: u8) -> Doc {
    if level < min {
        Doc::Cat(vec![Doc::Text("(".into()), d, Doc::Text(")".into())])
    } else {
        d
    }
}

/// A part of a node's text: literal text or the text of its k-th child.
enum Piece {
    Text(String),
    Child(usize),
}

/// One step of the printer's machine ([`Printer::doc`]).
enum Step<'t> {
    /// Print this term at this minimum level, pushing its text.
    Eval(&'t Term, u8),
    Push(String),
    Pop,
    Truncate(usize),
    Indent(isize),
    /// Pop `children` texts, join them with `pieces`, parenthesise if
    /// `level < min`, push the result.
    Combine {
        pieces: Vec<Piece>,
        children: usize,
        level: u8,
        min: u8,
    },
    /// Pop a type's text and push the constructor `j` of that type.
    Con {
        names: Option<Vec<String>>,
        j: u32,
        min: u8,
    },
}

impl Printer<'_> {
    fn nl(&self) -> String {
        format!("\n{}", " ".repeat(self.indent.min(MAX_INDENT)))
    }

    /// Whether the binder in `slot` of the node at `at` is used, from the
    /// precomputed table, else by walking.
    fn used(&self, at: Site, slot: u32, walk: impl FnOnce() -> bool) -> bool {
        match self.uses.used.get(&(at, slot)) {
            Some(u) => *u,
            None => walk(),
        }
    }

    // ---- names ----

    fn fresh(&self, name: &str, used: bool) -> String {
        let base = if name.is_empty() || name == "_" {
            if used {
                "x".to_string()
            } else {
                return "_".into();
            }
        } else if valid_ident(name) {
            name.to_string()
        } else {
            "x".to_string()
        };
        let taken = |n: &str| {
            self.scope.contains(n)
                || self.uses.free.contains(n)
                || self.group.iter().any(|g| g.name == n)
                || crate::resolve::builtin_named(n).is_some()
        };
        if !taken(&base) {
            return base;
        }
        // The smallest free suffix, searched from the hint (all below it are taken).
        let start = self.scope.hint.borrow().get(&base).copied().unwrap_or(1);
        let i = (start..).find(|i| !taken(&format!("{base}_{i}"))).unwrap();
        self.scope.hint.borrow_mut().insert(base.clone(), i);
        format!("{base}_{i}")
    }

    /// What the parser would make of a non-local path (its segments, not
    /// their spelling: see [`spell_path`]).
    fn resolves(&self, spelling: &str) -> Option<Found> {
        let segs = crate::split_path(spelling);
        if self.scope.contains(segs[0]) {
            return None;
        }
        if segs.len() == 1 && self.group.iter().any(|g| g.name == segs[0]) {
            return None;
        }
        resolve_global(self.env, self.ns, spelling)
    }

    fn group_name_for(&self, id: &Digest) -> Option<String> {
        let g = self.group.iter().find(|g| g.id.as_ref() == Some(id))?;
        (!self.scope.contains(g.name)).then(|| Self::name(g))
    }

    fn ref_name(&self, d: &Digest) -> String {
        if let Some(n) = self.group_name_for(d) {
            return n;
        }
        let mut names = self.env.names_of(d);
        names.sort_by_key(|n| (n.len(), n.clone()));
        for abs in names {
            for s in spellings(&abs) {
                if self.resolves(&s) == Some(Found::Content(*d))
                    && let Some(text) = spell_path(&s)
                {
                    return text;
                }
            }
        }
        format!("#{}", d.to_hex())
    }

    fn nominal_name(&self, id: &Digest) -> String {
        if let Some(b) = builtin_name(id) {
            let s = if valid_ident(b) {
                b.to_string()
            } else {
                format!("`{b}`")
            };
            if self.resolves(&s) == Some(Found::Nominal(*id)) {
                return s;
            }
        }
        let mut names = self.env.names_of(id);
        names.sort_by_key(|n| (n.len(), n.clone()));
        for abs in names {
            for s in spellings(&abs) {
                if self.resolves(&s) == Some(Found::Nominal(*id))
                    && let Some(text) = spell_path(&s)
                {
                    return text;
                }
            }
        }
        format!("##{}", id.to_hex())
    }

    /// How a method names its generic function: an operator by itself.
    fn method_name(&self, id: &Digest) -> String {
        let name = self.nominal_name(id);
        match builtin_name(id) {
            Some(op) if extensible(id) == Some(op) && name == format!("`{op}`") => op.into(),
            _ => name,
        }
    }

    fn member_name(&self, k: u32) -> String {
        match self.group.iter().find(|g| g.index == k && g.id.is_some()) {
            Some(g) if !self.scope.contains(g.name) => Self::name(g),
            _ => format!("@member({k})"),
        }
    }

    /// Constructor names of the data type a term denotes.
    fn ctor_names(&self, ty: &Term) -> Option<Vec<String>> {
        let from_def = |d: &Definition| match &d.body {
            Body::Constructors(cs) => Some(cs.iter().map(|c| c.name.clone()).collect()),
            _ => None,
        };
        match ty {
            Term::Ref(d) => match self.group.iter().find(|g| g.id.as_ref() == Some(d)) {
                Some(g) => from_def(g.def),
                None => self.env.constructors(d),
            },
            Term::Member(k) => self
                .group
                .iter()
                .find(|g| g.index == *k)
                .and_then(|g| from_def(g.def)),
            Term::Draft(i) => self.group.get(*i as usize).and_then(|g| from_def(g.def)),
            _ => None,
        }
    }

    /// A struct's one case is named as the struct is; the parser takes any
    /// of its names.
    fn struct_case(&self, ty: &Term) -> Option<Vec<String>> {
        let Term::Nominal(id) = ty else {
            return None;
        };
        self.env.struct_fields(id)?;
        let name = self.env.names_of(id).into_iter().min()?;
        Some(vec![crate::split_path(&name).pop()?.to_string()])
    }

    /// A constructor's text from its type's text: `T.name` when that
    /// spelling is unique and resolves back, else `@con(T, j)`.
    fn con_text(&self, t: &str, names: Option<Vec<String>>, j: u32) -> String {
        if let Some(c) = Self::ctor_spelling(names.as_deref(), j)
            && !t.starts_with('#')
            && !t.starts_with('@')
        {
            // The path as the parser reads it: identifiers lose their quotes.
            let spelled = format!("{t}.{c}");
            let path: Vec<String> = crate::split_path(&spelled)
                .into_iter()
                .map(|s| match s.strip_prefix('`') {
                    Some(q) => segment(q.trim_end_matches('`')),
                    None => s.to_string(),
                })
                .collect();
            if self.resolves(&path.join(".")).is_none() {
                return spelled;
            }
        }
        format!("@con({t}, {j})")
    }

    /// Constructor `j`'s name as written, if that name reads back as `j`:
    /// of constructors with the same name, only the first does.
    fn ctor_spelling(names: Option<&[String]>, j: u32) -> Option<String> {
        let names = names?;
        let c = names.get(j as usize)?;
        let first = names.iter().position(|x| x == c) == Some(j as usize);
        if first { spell_segment(c) } else { None }
    }

    // ---- terms ----

    fn binder_prefix(b: &Binder) -> &'static str {
        match (b.usage, b.implicit) {
            (Usage::Zero, false) => "@erased ",
            (Usage::One, _) => "@linear ",
            (Usage::Many, true) => "@many ",
            (Usage::Zero, true) | (Usage::Many, false) => "",
        }
    }

    /// What follows a binder's name: `::T`, or `<:P` for a type parameter with
    /// a bound. Gives the separator and the term after it.
    fn typed<'t>(&self, domain: &'t Term) -> (&'static str, &'t Term) {
        match below(domain) {
            Some(p) => ("<:", p),
            None => (self.p.ann(), domain),
        }
    }

    /// A binder without a type in a list: a pattern or rule variable.
    fn bare_binder(b: &Binder, name: &str) -> String {
        let pre = Self::binder_prefix(b);
        if b.implicit {
            format!("{{{pre}{name}}}")
        } else {
            format!("{pre}{name}")
        }
    }

    /// An unresolved name: its path, unless that would not read back as the
    /// same name (a segment no token spells, or a binder that captures it).
    /// A path that the store or the text resolves by now is printed as it
    /// is, so that saving the text resolves it (SPEC-005 §5).
    fn unresolved(&self, path: &[String]) -> String {
        let captured = matches!(path, [n] if self.scope.contains(n));
        let segs: Option<Vec<String>> = path.iter().map(|s| spell_segment(s)).collect();
        match segs {
            Some(segs) if !segs.is_empty() && !captured => segs.join("."),
            _ => {
                let segs: Vec<String> = path.iter().map(|s| quote_str(s, '"')).collect();
                format!("@unresolved({})", segs.join(", "))
            }
        }
    }

    /// The `k` of `@index(k)`, if this application is one that reads back:
    /// the constructor of the pinned type, around an offset that counts from
    /// zero and fits after the reader's base is added.
    fn position(&self, head: &Term, args: &[Term]) -> Option<i64> {
        let Term::Con { ty, index: 0 } = head else {
            return None;
        };
        let (Term::Ref(d), [Term::Lit(Lit::Int64(offset))]) = (ty.as_ref(), args) else {
            return None;
        };
        let pinned = is_index_type(d) && self.env.lookup(INDEX_TYPE) == Some(Found::Content(*d));
        if !pinned || *offset < 0 {
            return None;
        }
        offset.checked_add(self.p.index_base.into())
    }

    fn lit(&self, l: &Lit) -> (String, u8) {
        match l {
            Lit::Int64(v) if *v < 0 => (format!("(-{})", v.unsigned_abs()), ATOM),
            Lit::Int64(v) => (v.to_string(), ATOM),
            Lit::UInt64(v) => (format!("0x{v:016x}"), ATOM),
            Lit::Float64(bits) => {
                let x = f64::from_bits(*bits);
                let s = if x.is_nan() {
                    if *bits == f64::NAN.to_bits() {
                        "NaN".into()
                    } else {
                        format!("@float(0x{bits:016x})")
                    }
                } else if x.is_infinite() {
                    if x > 0.0 {
                        "Inf".into()
                    } else {
                        "(-Inf)".into()
                    }
                } else {
                    let mut r = format!("{:?}", x.abs());
                    if !r.contains(['.', 'e', 'E']) {
                        r.push_str(".0");
                    }
                    if x.is_sign_negative() {
                        format!("(-{r})")
                    } else {
                        r
                    }
                };
                (s, ATOM)
            }
            Lit::String(s) => (quote_str(s, '"'), ATOM),
            Lit::Bool(b) => (b.to_string(), ATOM),
            Lit::Char(c) => (quote_str(&c.to_string(), '\''), ATOM),
        }
    }

    /// A term's text, parenthesised when its level is below `min`.
    pub fn term(&mut self, t: &Term, min: u8) -> String {
        flatten(self.doc(t, min))
    }

    /// Prints a term with an explicit stack of steps instead of recursion
    /// (SP-015): any depth on every target, wasm included, and linear time,
    /// since children's text is assembled as a tree of pieces ([`Doc`]) and
    /// joined once ([`flatten`]) instead of being copied into every parent.
    /// Each node is planned when its `Eval` step runs, so the scope and the
    /// indentation are exactly those the recursive printer saw.
    fn doc(&mut self, t: &Term, min: u8) -> Doc {
        let mut steps: Vec<Step> = vec![Step::Eval(t, min)];
        let mut vals: Vec<Doc> = Vec::new();
        while let Some(step) = steps.pop() {
            match step {
                Step::Eval(t, min) => self.plan(t, min, &mut steps, &mut vals),
                Step::Push(n) => self.scope.push(n),
                Step::Pop => self.scope.pop(),
                Step::Truncate(n) => self.scope.truncate(n),
                Step::Indent(d) => self.indent = self.indent.wrapping_add_signed(d),
                Step::Combine {
                    pieces,
                    children,
                    level,
                    min,
                } => {
                    let mut args: Vec<Option<Doc>> = vals
                        .split_off(vals.len() - children)
                        .into_iter()
                        .map(Some)
                        .collect();
                    let parts = pieces
                        .into_iter()
                        .map(|p| match p {
                            Piece::Text(s) => Doc::Text(s),
                            Piece::Child(i) => args[i].take().unwrap_or(Doc::Text(String::new())),
                        })
                        .collect();
                    vals.push(paren(Doc::Cat(parts), level, min));
                }
                Step::Con { names, j, min } => {
                    let ty = flatten(vals.pop().unwrap_or(Doc::Text(String::new())));
                    vals.push(paren(Doc::Text(self.con_text(&ty, names, j)), ATOM, min));
                }
            }
        }
        vals.pop().unwrap_or(Doc::Text(String::new()))
    }

    /// Plans one node: a leaf's text goes to `vals`; an inner node pushes
    /// its steps (children, scope changes, the combination) onto `steps`.
    fn plan<'t>(&mut self, t: &'t Term, min: u8, steps: &mut Vec<Step<'t>>, vals: &mut Vec<Doc>) {
        let leaf =
            |vals: &mut Vec<Doc>, s: String, level: u8| vals.push(paren(Doc::Text(s), level, min));
        // Steps are run first to last; the stack wants them reversed.
        let mut seq: Vec<Step<'t>> = Vec::new();
        match t {
            Term::Var(i) => {
                let n = self.scope.len();
                match (*i as usize).checked_add(1).and_then(|k| n.checked_sub(k)) {
                    Some(at) => leaf(vals, self.scope[at].clone(), ATOM),
                    None => leaf(vals, format!("@var({i})"), ATOM),
                }
                return;
            }
            Term::Ref(d) => return leaf(vals, self.ref_name(d), ATOM),
            Term::Member(k) => return leaf(vals, self.member_name(*k), ATOM),
            Term::Draft(i) => {
                let s = match self.group.get(*i as usize) {
                    Some(g) if !self.scope.contains(g.name) => Self::name(g),
                    _ => format!("@member({i})"),
                };
                return leaf(vals, s, ATOM);
            }
            Term::Nominal(n) => return leaf(vals, self.nominal_name(n), ATOM),
            Term::Type(0) => return leaf(vals, "Type".into(), ATOM),
            Term::Type(l) => return leaf(vals, format!("Type{{{l}}}"), ATOM),
            Term::Prop => return leaf(vals, "Prop".into(), ATOM),
            Term::Lit(l) => {
                let (s, level) = self.lit(l);
                return leaf(vals, s, level);
            }
            Term::Prim(n) => return leaf(vals, format!("@prim({})", label(n)), ATOM),
            Term::Unresolved(path) => return leaf(vals, self.unresolved(path), ATOM),
            Term::Con { ty, index } => {
                seq.push(Step::Eval(ty, ATOM));
                seq.push(Step::Con {
                    names: self.ctor_names(ty),
                    j: *index,
                    min,
                });
            }
            Term::Lam {
                binder,
                domain,
                body,
            } => {
                let name = self.fresh(
                    &binder.name,
                    self.used(Site::term(t), 0, || occurs(body, 0)),
                );
                let mut pieces = Vec::new();
                let pre = Self::binder_prefix(binder);
                let mut children = 0;
                match domain {
                    None if binder.usage == Usage::Many && !binder.implicit => {
                        pieces.push(Piece::Text(name.clone()))
                    }
                    None if binder.implicit => pieces.push(Piece::Text(format!("{{{pre}{name}}}"))),
                    None => pieces.push(Piece::Text(format!("({pre}{name})"))),
                    Some(d) => {
                        let (sep, d) = self.typed(d);
                        seq.push(Step::Eval(d, 1));
                        let (open, close) = if binder.implicit {
                            ("{", "}")
                        } else {
                            ("(", ")")
                        };
                        pieces.push(Piece::Text(format!("{open}{pre}{name}{sep}")));
                        pieces.push(Piece::Child(0));
                        pieces.push(Piece::Text(close.into()));
                        children = 1;
                    }
                }
                pieces.push(Piece::Text(" -> ".into()));
                pieces.push(Piece::Child(children));
                seq.push(Step::Push(name));
                seq.push(Step::Eval(body, ARROW));
                seq.push(Step::Pop);
                seq.push(Step::Combine {
                    pieces,
                    children: children + 1,
                    level: ARROW,
                    min,
                });
            }
            Term::Pi {
                binder,
                domain,
                codomain,
            } => {
                let used = self.used(Site::term(t), 0, || occurs(codomain, 0));
                let plain = !used && binder.usage == Usage::Many && !binder.implicit;
                let (sep, shown) = if plain {
                    ("", domain.as_ref())
                } else {
                    self.typed(domain)
                };
                seq.push(Step::Eval(shown, if plain { 1 } else { ARROW }));
                let mut pieces = Vec::new();
                let name = if plain {
                    pieces.push(Piece::Child(0));
                    "_".to_string()
                } else {
                    let name = self.fresh(&binder.name, true);
                    let (open, close) = if binder.implicit {
                        ("{", "}")
                    } else {
                        ("(", ")")
                    };
                    pieces.push(Piece::Text(format!(
                        "{open}{}{name}{sep}",
                        Self::binder_prefix(binder),
                    )));
                    pieces.push(Piece::Child(0));
                    pieces.push(Piece::Text(close.into()));
                    name
                };
                pieces.push(Piece::Text(format!(" {} ", self.p.pi_arrow())));
                pieces.push(Piece::Child(1));
                seq.push(Step::Push(name));
                seq.push(Step::Eval(codomain, ARROW));
                seq.push(Step::Pop);
                seq.push(Step::Combine {
                    pieces,
                    children: 2,
                    level: ARROW,
                    min,
                });
            }
            Term::App(h, args) => {
                if let Some(k) = self.position(h, args) {
                    return leaf(vals, format!("@index({k})"), ATOM);
                }
                if let Some(p) = below(t) {
                    seq.push(Step::Eval(p, 2));
                    seq.push(Step::Combine {
                        pieces: vec![Piece::Text("Type <: ".into()), Piece::Child(0)],
                        children: 1,
                        level: 1,
                        min,
                    });
                    steps.extend(seq.into_iter().rev());
                    return;
                }
                let infix = match (h.as_ref(), args.as_slice()) {
                    (Term::Nominal(id), [l, r]) => builtin_name(id)
                        .filter(|o| infix_prec(o).is_some())
                        .map(|op| (op, l, r)),
                    _ => None,
                };
                let builtin = match h.as_ref() {
                    Term::Nominal(id) => builtin_name(id),
                    _ => None,
                };
                if builtin == Some("vect") || builtin == Some("getindex") && !args.is_empty() {
                    // `[a, b]`, and `v[i]` or `T[a]` for `getindex(v, i)`.
                    let indexed = usize::from(builtin == Some("getindex"));
                    let mut pieces = Vec::new();
                    if indexed == 1 {
                        seq.push(Step::Eval(&args[0], ATOM));
                        pieces.push(Piece::Child(0));
                    }
                    pieces.push(Piece::Text("[".into()));
                    for (k, a) in args.iter().enumerate().skip(indexed) {
                        seq.push(Step::Eval(a, ARROW));
                        if k > indexed {
                            pieces.push(Piece::Text(", ".into()));
                        }
                        pieces.push(Piece::Child(k));
                    }
                    pieces.push(Piece::Text("]".into()));
                    seq.push(Step::Combine {
                        pieces,
                        children: args.len(),
                        level: ATOM,
                        min,
                    });
                } else if let Some((op, l, r)) = infix {
                    let prec = infix_prec(op).unwrap();
                    let op = match (self.p.unicode, op) {
                        (true, "<=") => "≤",
                        (true, ">=") => "≥",
                        (true, "!=") => "≠",
                        (_, o) => o,
                    };
                    seq.push(Step::Eval(l, if prec == 1 { 2 } else { prec }));
                    seq.push(Step::Eval(r, prec + 1));
                    let pieces = vec![
                        Piece::Child(0),
                        Piece::Text(format!(" {op} ")),
                        Piece::Child(1),
                    ];
                    seq.push(Step::Combine {
                        pieces,
                        children: 2,
                        level: prec,
                        min,
                    });
                } else {
                    seq.push(Step::Eval(h, ATOM));
                    let mut pieces = vec![Piece::Child(0), Piece::Text("(".into())];
                    for (k, a) in args.iter().enumerate() {
                        seq.push(Step::Eval(a, ARROW));
                        if k > 0 {
                            pieces.push(Piece::Text(", ".into()));
                        }
                        pieces.push(Piece::Child(k + 1));
                    }
                    pieces.push(Piece::Text(")".into()));
                    seq.push(Step::Combine {
                        pieces,
                        children: args.len() + 1,
                        level: ATOM,
                        min,
                    });
                }
            }
            Term::Let {
                binder,
                ty,
                value,
                body,
            } => {
                let name = self.fresh(
                    &binder.name,
                    self.used(Site::term(t), 0, || occurs(body, 0)),
                );
                let pre = Self::binder_prefix(binder);
                let (open_b, close_b) = if binder.implicit {
                    ("{", "}")
                } else if binder.usage != Usage::Many {
                    ("(", ")")
                } else {
                    ("", "")
                };
                seq.push(Step::Eval(value, ARROW));
                let mut pieces = vec![Piece::Text(format!("let {open_b}{pre}{name}"))];
                let mut children = 1;
                if let Some(ty) = ty {
                    seq.push(Step::Eval(ty, 1));
                    pieces.push(Piece::Text(self.p.ann().to_string()));
                    pieces.push(Piece::Child(1));
                    children = 2;
                }
                let nl = self.nl();
                let (open, close) = match self.p.blocks {
                    Blocks::End => (String::new(), format!("{nl}end")),
                    Blocks::Braces => (" {".into(), format!("{nl}}}")),
                    Blocks::Indent => (":".into(), String::new()),
                };
                pieces.push(Piece::Text(format!("{close_b} = ")));
                pieces.push(Piece::Child(0));
                pieces.push(Piece::Text(format!("{open}{nl}    ")));
                pieces.push(Piece::Child(children));
                pieces.push(Piece::Text(close));
                seq.push(Step::Push(name));
                seq.push(Step::Indent(4));
                seq.push(Step::Eval(body, ARROW));
                seq.push(Step::Indent(-4));
                seq.push(Step::Pop);
                seq.push(Step::Combine {
                    pieces,
                    children: children + 1,
                    level: ARROW,
                    min,
                });
            }
            Term::Match {
                scrutinee,
                data,
                motive,
                cases,
            } => {
                let names = data
                    .as_ref()
                    .map(|d| crate::elab::applied(d))
                    .and_then(|d| self.ctor_names(d).or_else(|| self.struct_case(d)));
                let is_bool = data.as_ref().is_some_and(|d| is_bool(d));
                seq.push(Step::Eval(scrutinee, 1));
                let mut pieces = vec![Piece::Text("match ".into()), Piece::Child(0)];
                let mut children = 1;
                if let Some(d) = data {
                    seq.push(Step::Eval(d, 1));
                    pieces.push(Piece::Text(
                        if self.p.annotation == ":" {
                            ": "
                        } else {
                            " :: "
                        }
                        .into(),
                    ));
                    pieces.push(Piece::Child(1));
                    children = 2;
                }
                if let Some(m) = motive {
                    seq.push(Step::Eval(m, ARROW));
                    pieces.push(Piece::Text(" @motive(".into()));
                    pieces.push(Piece::Child(children));
                    pieces.push(Piece::Text(")".into()));
                    children += 1;
                }
                pieces.push(Piece::Text(
                    match self.p.blocks {
                        Blocks::End => "",
                        Blocks::Braces => " {",
                        Blocks::Indent => ":",
                    }
                    .into(),
                ));
                let outer = self.nl();
                self.indent += 4;
                let inner = self.nl();
                for c in cases {
                    let pat = match BOOL_CASES.get(c.constructor as usize) {
                        // Keywords, but a pattern reads them as names.
                        Some(b) if is_bool => Some(b.to_string()),
                        _ => Self::ctor_spelling(names.as_deref(), c.constructor),
                    }
                    .unwrap_or_else(|| format!("@ctor({})", c.constructor));
                    // Binder names as the recursive printer chose them: each
                    // sees the ones before it in scope.
                    let n0 = self.scope.len();
                    let mut bs = Vec::new();
                    let mut shown = Vec::new();
                    for (k, b) in c.binders.iter().enumerate() {
                        let depth_from_body = (c.binders.len() - 1 - k) as u32;
                        let name = self.fresh(
                            &b.name,
                            self.used(Site::case(c), k as u32, || occurs(&c.body, depth_from_body)),
                        );
                        self.scope.push(name.clone());
                        shown.push(Self::bare_binder(b, &name));
                        bs.push(name);
                    }
                    self.scope.truncate(n0);
                    let args = if bs.is_empty() {
                        String::new()
                    } else {
                        format!("({})", shown.join(", "))
                    };
                    pieces.push(Piece::Text(format!("{inner}{pat}{args} => ")));
                    pieces.push(Piece::Child(children));
                    children += 1;
                    seq.push(Step::Indent(4));
                    for b in bs {
                        seq.push(Step::Push(b));
                    }
                    seq.push(Step::Eval(&c.body, ARROW));
                    seq.push(Step::Truncate(n0));
                    seq.push(Step::Indent(-4));
                }
                self.indent -= 4;
                match self.p.blocks {
                    Blocks::End => pieces.push(Piece::Text(format!("{outer}end"))),
                    Blocks::Braces => pieces.push(Piece::Text(format!("{outer}}}"))),
                    Blocks::Indent => {}
                }
                seq.push(Step::Combine {
                    pieces,
                    children,
                    level: ARROW,
                    min,
                });
            }
            Term::Hole(t) => {
                seq.push(Step::Eval(t, ARROW));
                let pieces = vec![
                    Piece::Text("?(".into()),
                    Piece::Child(0),
                    Piece::Text(")".into()),
                ];
                seq.push(Step::Combine {
                    pieces,
                    children: 1,
                    level: ATOM,
                    min,
                });
            }
            Term::Unsafe(a, t) => {
                seq.push(Step::Eval(t, ARROW));
                let pieces = vec![
                    Piece::Text(format!("@unsafe({}, ", a.as_str())),
                    Piece::Child(0),
                    Piece::Text(")".into()),
                ];
                seq.push(Step::Combine {
                    pieces,
                    children: 1,
                    level: ATOM,
                    min,
                });
            }
        }
        steps.extend(seq.into_iter().rev());
    }

    // ---- definitions ----

    fn open_block(&self) -> &'static str {
        match self.p.blocks {
            Blocks::End => "",
            Blocks::Braces => " {",
            Blocks::Indent => ":",
        }
    }

    fn close_block(&self) -> &'static str {
        match self.p.blocks {
            Blocks::End => "\nend",
            Blocks::Braces => "\n}",
            Blocks::Indent => "",
        }
    }

    fn body_block(&mut self, body: &Term) -> String {
        self.indent = 4;
        let b = self.term(body, ARROW);
        self.indent = 0;
        format!("{}\n    {b}{}", self.open_block(), self.close_block())
    }

    fn decls(&mut self, rows: Vec<(String, &Term)>) -> String {
        let mut out = String::from(self.open_block());
        for (n, t) in rows {
            let ts = self.term(t, ARROW);
            let sep = if self.p.blocks == Blocks::Braces {
                ","
            } else {
                ""
            };
            out.push_str(&format!("\n    {n}{}{ts}{sep}", self.p.ann()));
        }
        out.push_str(self.close_block());
        out
    }

    /// ` <: P` of a type that is within `P`.
    fn parent(&mut self, ty: Option<&Term>) -> String {
        match ty.and_then(below) {
            Some(p) => format!(" <: {}", self.term(p, ARROW)),
            None => String::new(),
        }
    }

    /// `(T <: Real, {A::Type})` after a type's name: each parameter's marks,
    /// name and type. They stay in scope.
    fn type_parameters<'t>(
        &mut self,
        params: impl Iterator<Item = ((&'t Binder, &'t str), &'t Term)>,
    ) -> String {
        let mut out = Vec::new();
        for ((marks, name), domain) in params {
            let name = self.fresh(name, true);
            let (sep, domain) = self.typed(domain);
            let inner = format!("{name}{sep}{}", self.term(domain, ARROW));
            out.push(Self::bare_binder(marks, &inner));
            self.scope.push(name);
        }
        match out.is_empty() {
            true => String::new(),
            false => format!("({})", out.join(", ")),
        }
    }

    /// How many parameters of a `data` a list after its name can say: those
    /// that each constructor takes first, all with the same marks, and gives
    /// back in their places. Without constructors, those that have a name.
    fn shared_parameters(&self, d: &Definition) -> usize {
        let Body::Constructors(cs) = &d.body else {
            return 0;
        };
        let mut rows: Vec<(Vec<(&Binder, &Term)>, &[Term])> = Vec::new();
        for c in cs {
            let mut taken = Vec::new();
            let mut t = &c.ty;
            while let Term::Pi {
                binder,
                domain,
                codomain,
            } = t
            {
                taken.push((binder, domain.as_ref()));
                t = codomain;
            }
            let args = match t {
                Term::App(_, args) => &args[..],
                _ => &[],
            };
            rows.push((taken, args));
        }
        let marks = |b: &Binder| (b.usage, b.implicit);
        let mut n = 0;
        let mut rest = d.ty.as_ref();
        while let Some(
            pi @ Term::Pi {
                binder,
                domain,
                codomain,
            },
        ) = rest
        {
            let first = rows.first().and_then(|r| r.0.get(n));
            // One that is used gets a name when it is printed.
            let named = || {
                !matches!(binder.name.as_str(), "" | "_")
                    || self.used(Site::term(pi), 0, || occurs(codomain, 0))
            };
            let shared = marks(binder) == (Usage::Many, false)
                && (first.is_some() || rows.is_empty() && named())
                && rows.iter().all(|(taken, args)| {
                    let own = taken.get(n);
                    own.is_some_and(|o| o.1 == domain.as_ref())
                        && own.map(|o| marks(o.0)) == first.map(|o| marks(o.0))
                        && matches!(args.get(n), Some(Term::Var(i))
                            if *i as usize + n + 1 == taken.len())
                });
            if !shared {
                break;
            }
            n += 1;
            rest = Some(codomain);
        }
        n
    }

    fn name(it: &ToPrint) -> String {
        spell_segment(it.name).unwrap_or_else(|| format!("`{}`", it.name.trim_matches('`')))
    }

    /// The `function f(params)::R` form applies when the body is n plain
    /// lambdas and the type has at least n binders.
    fn sugar(def: &Definition) -> Option<usize> {
        let (Some(ty), Body::Term(body)) = (&def.ty, &def.body) else {
            return None;
        };
        let mut n = 0;
        let mut b = body;
        while let Term::Lam {
            binder,
            domain: None,
            body,
        } = b
        {
            if binder.usage != Usage::Many || binder.implicit {
                break;
            }
            n += 1;
            b = body;
        }
        let mut t = ty;
        for _ in 0..n {
            match t {
                Term::Pi { codomain, .. } => t = codomain,
                _ => return None,
            }
        }
        (n > 0).then_some(n)
    }

    fn item(&mut self, it: &ToPrint) -> String {
        let (kw, name) = match self.method_of {
            Some(g) => ("method".to_string(), self.method_name(&g)),
            None => (self.p.kw_function.clone(), Self::name(it)),
        };
        let d = it.def;
        let semi = if self.p.blocks == Blocks::Braces {
            ";"
        } else {
            ""
        };
        if it.nominal && !matches!(d.kind, Kind::Layout | Kind::Abstract) {
            let t = self.term(d.ty.as_ref().unwrap_or(&Term::Prop), ARROW);
            return format!("relation {name}{}{t}{semi}", self.p.ann());
        }
        match (d.kind, &d.body) {
            (Kind::Method, Body::Term(body)) => {
                if let Some(n) = Self::sugar(d) {
                    let mut ty = d.ty.as_ref().unwrap();
                    let mut b = body;
                    let mut params = Vec::new();
                    for _ in 0..n {
                        let (
                            Term::Pi {
                                binder,
                                domain,
                                codomain,
                            },
                            Term::Lam {
                                binder: lb,
                                body: lbody,
                                ..
                            },
                        ) = (ty, b)
                        else {
                            unreachable!()
                        };
                        let used = self.used(Site::term(ty), 0, || occurs(codomain, 0))
                            || self.used(Site::term(b), 0, || occurs(lbody, 0));
                        let pname = self.fresh(&lb.name, used);
                        let is_any = matches!(domain.as_ref(), Term::Nominal(id) if builtin_name(id) == Some("Any"));
                        let p = if is_any && !binder.implicit && binder.usage == Usage::Many {
                            pname.clone()
                        } else {
                            let (sep, domain) = self.typed(domain);
                            let dom = self.term(domain, ARROW);
                            let inner = format!("{pname}{sep}{dom}");
                            Self::bare_binder(binder, &inner)
                        };
                        params.push(p);
                        self.scope.push(pname);
                        ty = codomain;
                        b = lbody;
                    }
                    let ret = self.term(ty, ARROW);
                    let ret_sep = if self.p.annotation == ":" {
                        " -> "
                    } else {
                        "::"
                    };
                    let head = format!("{kw} {name}({}){ret_sep}{ret}", params.join(", "));
                    let block = self.body_block(b);
                    self.scope.clear();
                    format!("{head}{block}")
                } else {
                    let t = self.term(d.ty.as_ref().unwrap_or(&Term::Prop), ARROW);
                    let block = self.body_block(body);
                    format!("{kw} {name}{}{t}{block}", self.p.ann())
                }
            }
            (Kind::Constant, Body::Term(v)) => {
                let t = self.term(d.ty.as_ref().unwrap_or(&Term::Prop), ARROW);
                let v = self.term(v, ARROW);
                format!("const {name}{}{t} = {v}{semi}", self.p.ann())
            }
            (Kind::Data, Body::Constructors(cs)) => {
                let n = self.shared_parameters(d);
                let universe = Term::Type(0);
                let mut rest = d.ty.as_ref().unwrap_or(&universe);
                let mut types: Vec<&Term> = cs.iter().map(|c| &c.ty).collect();
                let mut params = Vec::new();
                for _ in 0..n {
                    let Term::Pi {
                        binder, codomain, ..
                    } = rest
                    else {
                        break;
                    };
                    rest = codomain;
                    let mut marks = None;
                    for t in &mut types {
                        if let Term::Pi {
                            binder, codomain, ..
                        } = t
                        {
                            marks.get_or_insert(binder);
                            *t = codomain;
                        }
                    }
                    let marks = marks.unwrap_or(binder);
                    let name = match binder.name.as_str() {
                        "" | "_" => &marks.name,
                        name => name,
                    };
                    params.push((marks, name));
                }
                let domains = d.type_parameters();
                let domains = domains.into_iter().map(|(_, domain)| domain);
                let list = self.type_parameters(params.into_iter().zip(domains));
                let rest = match rest {
                    Term::Type(0) if n > 0 => String::new(),
                    t if n > 0 && below(t).is_some() => self.parent(Some(t)),
                    t => format!("{}{}", self.p.ann(), self.term(t, ARROW)),
                };
                let rows = cs.iter().map(|c| label(&c.name)).zip(types).collect();
                let block = self.decls(rows);
                self.scope.clear();
                format!("data {name}{list}{rest}{block}")
            }
            (Kind::Layout, Body::Fields(fs)) => {
                let rows = fs.iter().map(|f| (label(&f.name), &f.ty)).collect();
                let kw = if it.nominal { "struct" } else { "layout" };
                let params = d.type_parameters();
                let marked = params.iter().map(|(b, t)| ((*b, b.name.as_str()), *t));
                let list = self.type_parameters(marked);
                let mut end = d.ty.as_ref();
                while let Some(Term::Pi { codomain, .. }) = end {
                    end = Some(codomain);
                }
                let parent = self.parent(end);
                let block = self.decls(rows);
                self.scope.clear();
                format!("{kw} {name}{list}{parent}{block}")
            }
            (Kind::Abstract, _) => {
                let rest = match &d.ty {
                    None | Some(Term::Type(0)) => String::new(),
                    Some(t) if below(t).is_some() => self.parent(Some(t)),
                    Some(t) => format!("{}{}", self.p.ann(), self.term(t, ARROW)),
                };
                format!("abstract {name}{rest}{semi}")
            }
            (Kind::Relation, _) => {
                let t = self.term(d.ty.as_ref().unwrap_or(&Term::Prop), ARROW);
                format!("relation {name}{}{t}{semi}", self.p.ann())
            }
            (Kind::Postulate, _) => {
                let t = self.term(d.ty.as_ref().unwrap_or(&Term::Prop), ARROW);
                format!("postulate {name}{}{t}{semi}", self.p.ann())
            }
            (Kind::Test, Body::Term(b)) => {
                let b = self.term(b, ARROW);
                format!("test {name} = {b}{semi}")
            }
            (
                Kind::Rule,
                Body::Rule {
                    vars,
                    head,
                    premises,
                    weight,
                },
            ) => {
                let mut names = Vec::new();
                for v in vars {
                    let n = self.fresh(&v.name, true);
                    names.push(Self::bare_binder(v, &n));
                    self.scope.push(n);
                }
                let h = self.term(head, 1);
                let ps: Vec<String> = premises.iter().map(|p| self.term(p, 1)).collect();
                self.scope.clear();
                let w = weight
                    .as_ref()
                    .map(|w| format!(" @weight({})", self.lit(w).0))
                    .unwrap_or_default();
                let tail = if ps.is_empty() {
                    String::new()
                } else {
                    format!(" :- {}", ps.join(", "))
                };
                format!("rule {name}({}){w} = {h}{tail}{semi}", names.join(", "))
            }
            _ => format!(
                "#! {name}: a {} definition this printer cannot show\n#! {d:?}",
                d.kind.as_str()
            ),
        }
    }
}
