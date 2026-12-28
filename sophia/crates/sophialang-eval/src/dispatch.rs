//! Which method a call runs, in the world the run was given. The rule is
//! [`sophialang_core::methods`]. See `sophialang_eval.md`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use sophia_hash::{Digest, NominalId};
use sophialang_core::Definitions;
use sophialang_core::methods::{
    Declared, Lattice, MethodType, Ty, Unseen, bounds, method_type, reaches,
};
pub use sophialang_core::methods::{NoMethods, World};

use crate::types::{TypeId, Types};

/// A call that looked at a table of methods.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dispatched {
    /// The definition whose code made the call; `None` when no definition did.
    pub caller: Option<Digest>,
    pub generic: NominalId,
    /// The types of the arguments, as a tuple.
    pub args: Ty,
    /// These types and those above them.
    pub types: BTreeMap<String, Declared>,
    /// One method, unless the run stopped here.
    pub reached: Vec<Digest>,
}

/// What a run read apart from content: another world may have it otherwise.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Trace {
    /// Each different call of a generic function once, in the order they ran.
    pub calls: Vec<Dispatched>,
    /// Generic functions it asked for and the world does not have, operators
    /// without a method included.
    pub absent: BTreeSet<NominalId>,
    /// The structs whose layout it used, and the structs and abstract types
    /// whose parent it looked at.
    pub structs: BTreeSet<NominalId>,
}

struct Method {
    id: Digest,
    ty: MethodType,
}

/// A run's table of one generic function.
struct Table {
    /// `None` when the world has no such function.
    methods: Option<Vec<Method>>,
    chosen: HashMap<Vec<TypeId>, Choice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    One(Digest),
    NoMethod,
    Ambiguous(usize),
    Unseen(Digest, Unseen),
}

pub(crate) enum Refused {
    NoGeneric,
    /// A method that is not in the store.
    Missing(Digest),
}

pub(crate) struct Tables<'d> {
    defs: &'d dyn Definitions,
    world: &'d dyn World,
    tables: HashMap<NominalId, Table>,
    seen: HashSet<(Option<Digest>, NominalId, Vec<TypeId>)>,
    pub trace: Trace,
}

impl<'d> Tables<'d> {
    pub fn new(defs: &'d dyn Definitions, world: &'d dyn World) -> Self {
        Tables {
            defs,
            world,
            tables: HashMap::new(),
            seen: HashSet::new(),
            trace: Trace::default(),
        }
    }

    /// The method for arguments of these types, and a note of the call.
    pub fn choose(
        &mut self,
        caller: Option<Digest>,
        generic: NominalId,
        args: Vec<TypeId>,
        types: &Types,
    ) -> Result<Choice, Refused> {
        if !self.tables.contains_key(&generic) {
            let table = self.table(&generic).map_err(Refused::Missing)?;
            self.tables.insert(generic, table);
        }
        let table = self.tables.get_mut(&generic).expect("just added");
        let Some(methods) = &table.methods else {
            self.trace.absent.insert(generic);
            return Err(Refused::NoGeneric);
        };
        let first = !self.seen.contains(&(caller, generic, args.clone()));
        if let (false, Some(c)) = (first, table.chosen.get(&args)) {
            return Ok(*c);
        }
        let call = Ty::Tuple(args.iter().map(|t| types.ty(*t)).collect());
        let mut lattice = Lattice::default();
        // The call rests on its own types and those above them.
        let above = lattice.declare_from(self.defs, &call);
        self.trace.structs.extend(&above);
        let types = lattice.declarations();
        let types = types.map(|(n, d)| (n.to_string(), d.clone())).collect();
        let named: Vec<_> = methods
            .iter()
            .map(|m| lattice.declare_from(self.defs, &m.ty.ty))
            .collect();
        let signatures: Vec<(Digest, Option<&Ty>)> =
            methods.iter().map(|m| (m.id, Some(&m.ty.ty))).collect();
        let reached = reaches(&lattice, &call, false, &signatures);
        // Those of a method that fits are among them, unless the call does
        // not say all of its types.
        for (m, named) in methods.iter().zip(named) {
            if reached.contains(&m.id) {
                self.trace.structs.extend(named);
            }
        }
        let unseen = methods
            .iter()
            .filter(|m| reached.contains(&m.id))
            .find_map(|m| {
                // Reached, and perhaps not for this call: its arguments do
                // not say all that the method asks for.
                let hidden = || Unseen::from("a type that an argument does not say");
                let unsure = || (!lattice.subtype(&call, &m.ty.ty)).then(hidden);
                Some(Choice::Unseen(m.id, m.ty.unseen.or_else(unsure)?))
            });
        let choice = unseen.unwrap_or(match reached[..] {
            [] => Choice::NoMethod,
            [m] => Choice::One(m),
            _ => Choice::Ambiguous(reached.len()),
        });
        table.chosen.insert(args.clone(), choice);
        self.seen.insert((caller, generic, args));
        self.trace.calls.push(Dispatched {
            caller,
            generic,
            args: call,
            types,
            reached,
        });
        Ok(choice)
    }

    /// Whether a value whose type is seen as `seen` may be of the type
    /// `written`, or within it.
    pub fn fits(&mut self, seen: TypeId, written: TypeId, types: &Types) -> bool {
        if types.agrees(written, seen) {
            return true;
        }
        let [seen, written] = [seen, written].map(|t| types.ty(t));
        let mut lattice = Lattice::default();
        for t in [&seen, &written] {
            // The answer rests on where they are declared to be.
            self.trace
                .structs
                .extend(lattice.declare_from(self.defs, t));
        }
        lattice.overlap(&seen, &written)
    }

    /// Whether the type `t` is within the bound of a type parameter; `None`
    /// when `t` is not known well enough.
    pub fn within_bound(&mut self, t: &Ty, bound: &Ty) -> Option<bool> {
        let mut lattice = Lattice::default();
        for t in [t, bound] {
            let read = lattice.declare_from(self.defs, t);
            self.trace.structs.extend(read);
        }
        lattice.within_bound(t, bound)
    }

    /// The bounds of the type parameters of a `data`, a struct or an abstract
    /// type.
    pub fn bounds(&mut self, of: &Digest) -> Vec<(usize, Ty)> {
        let declaration = self.defs.declaration(of);
        if declaration.is_some() {
            self.trace.structs.insert(*of);
        }
        match self.defs.load(&declaration.unwrap_or(*of)) {
            Some((d, group)) => d.ty.map(|ty| bounds(self.defs, &ty, &group)),
            None => None,
        }
        .unwrap_or_default()
    }

    fn table(&self, generic: &NominalId) -> Result<Table, Digest> {
        let method = |id: Digest| {
            let (def, group) = self.defs.load(&id).ok_or(id)?;
            let ty = method_type(self.defs, &def, &group);
            Ok(Method { id, ty })
        };
        let ids = self.world.methods(generic);
        let methods = ids.map(|ids| ids.into_iter().map(method).collect::<Result<_, _>>());
        Ok(Table {
            methods: methods.transpose()?,
            chosen: HashMap::new(),
        })
    }
}
