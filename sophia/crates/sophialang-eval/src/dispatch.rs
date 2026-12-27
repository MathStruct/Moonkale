//! Which method a call runs, in the world the run was given. The rule is
//! [`sophialang_core::methods`]. See `sophialang_eval.md`.

use std::collections::{BTreeSet, HashMap, HashSet};

use sophia_hash::{Digest, NominalId};
use sophialang_core::Definitions;
use sophialang_core::methods::{Lattice, MethodType, Ty, method_type, reaches};

/// The methods of generic functions, as one state of the store has them.
pub trait World {
    /// `None` when it has no such generic function.
    fn methods(&self, generic: &NominalId) -> Option<Vec<Digest>>;
}

/// The world without generic functions.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMethods;

impl World for NoMethods {
    fn methods(&self, _: &NominalId) -> Option<Vec<Digest>> {
        None
    }
}

impl World for HashMap<NominalId, Vec<Digest>> {
    fn methods(&self, generic: &NominalId) -> Option<Vec<Digest>> {
        self.get(generic).cloned()
    }
}

/// A call that looked at a table of methods.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dispatched {
    /// The definition whose code made the call; `None` when no definition did.
    pub caller: Option<Digest>,
    pub generic: NominalId,
    /// The types of the arguments, as a tuple.
    pub args: Ty,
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
    /// The structs whose layout it used.
    pub structs: BTreeSet<NominalId>,
}

/// The type of a value, as far as the value says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Class {
    /// Of a `data`, a struct or a built-in type.
    Value(Digest),
    Type,
    Function,
}

impl Class {
    fn ty(self) -> Ty {
        match self {
            Class::Value(id) => Ty::values_of(&id),
            Class::Type => Ty::types(),
            Class::Function => Ty::functions(),
        }
    }
}

struct Method {
    id: Digest,
    ty: MethodType,
}

/// A run's table of one generic function.
struct Table {
    /// `None` when the world has no such function.
    methods: Option<Vec<Method>>,
    chosen: HashMap<Vec<Class>, Choice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    One(Digest),
    NoMethod,
    Ambiguous(usize),
    Unseen(Digest, &'static str),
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
    seen: HashSet<(Option<Digest>, NominalId, Vec<Class>)>,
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
        args: Vec<Class>,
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
        let call = Ty::Tuple(args.iter().map(|c| c.ty()).collect());
        let mut lattice = Lattice::default();
        lattice.insert_concrete(&call);
        methods
            .iter()
            .for_each(|m| lattice.insert_concrete(&m.ty.ty));
        let signatures: Vec<(Digest, Option<&Ty>)> =
            methods.iter().map(|m| (m.id, Some(&m.ty.ty))).collect();
        let reached = reaches(&lattice, &call, false, &signatures);
        let unseen = methods
            .iter()
            .filter(|m| reached.contains(&m.id))
            .find_map(|m| Some(Choice::Unseen(m.id, m.ty.unseen?)));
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
            reached,
        });
        Ok(choice)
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
