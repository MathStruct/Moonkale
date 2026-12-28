use std::collections::HashMap;

use sophia_hash::{Digest, NominalId, Record};
use sophialang_check::{Checker, STEPS, Verdict};
use sophialang_core::{Definition, Records, Term, named_nominal, normalise_batch};
use sophialang_syntax::{EmptyEnv, parse_text};

pub struct Program {
    pub records: Vec<Record>,
    pub names: Vec<String>,
    /// The layouts of the structs, by the structs' own ids.
    pub declared: HashMap<NominalId, Digest>,
}

pub fn program(text: &str) -> Program {
    let (items, _) = parse_text(&EmptyEnv, "", text, Default::default())
        .unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    let nominal = |k: usize| {
        let kind = items[k].nominal_kind()?;
        Some(named_nominal(kind.as_str(), items[k].name()))
    };
    let named = |t: Term| match t {
        Term::Draft(k) => nominal(k as usize).map_or(Term::Draft(k), Term::Nominal),
        t => t,
    };
    let defs: Vec<Definition> = items
        .iter()
        .map(|i| i.definition().clone().map_terms(&mut { named }))
        .collect();
    let records = normalise_batch(&defs, &mut Default::default()).unwrap();
    let declared = (0..items.len()).filter_map(|k| Some((nominal(k)?, records[k].id)));
    Program {
        declared: declared.collect(),
        records,
        names: items.iter().map(|i| i.name().to_string()).collect(),
    }
}

impl Program {
    /// Each definition's answer, in the order of the text.
    pub fn verdicts(&self) -> Vec<(String, Verdict)> {
        let ids = self.records.iter().map(|r| r.id);
        let mut named: HashMap<Digest, String> = ids.zip(self.names.iter().cloned()).collect();
        for t in sophialang_core::well_formed::TYPES
            .iter()
            .chain(&["vect", "getindex", "size", "reshape"])
        {
            named.insert(sophialang_core::samples::builtin(t), t.to_string());
        }
        for (k, r) in self.records.iter().enumerate() {
            let own = self.declared.iter().filter(|d| *d.1 == r.id);
            named.extend(own.map(|d| (*d.0, self.names[k].clone())));
        }
        let names = |d: &Digest| named.get(d).cloned().unwrap_or_else(|| d.short(8));
        let (defs, prims) = (
            Records::new(&self.records).with_declarations(self.declared.clone()),
            HashMap::new(),
        );
        let checker = Checker {
            defs: &defs,
            prims: &prims,
            names: &names,
            steps: STEPS,
        };
        let all = self.records.iter().zip(&self.names);
        all.map(|(r, n)| (n.clone(), checker.check(&r.id)))
            .collect()
    }
}
