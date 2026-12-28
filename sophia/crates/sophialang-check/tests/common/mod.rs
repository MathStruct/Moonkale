use std::collections::HashMap;

use sophia_hash::{Digest, Record};
use sophialang_check::{Checker, STEPS, Verdict};
use sophialang_core::{Definition, Records, normalise_batch};
use sophialang_syntax::{EmptyEnv, parse_text};

pub struct Program {
    pub records: Vec<Record>,
    pub names: Vec<String>,
}

pub fn program(text: &str) -> Program {
    let (items, _) = parse_text(&EmptyEnv, "", text, Default::default())
        .unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    let defs: Vec<Definition> = items.iter().map(|i| i.definition().clone()).collect();
    Program {
        records: normalise_batch(&defs, &mut Default::default()).unwrap(),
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
            .chain(&["vect", "getindex"])
        {
            named.insert(sophialang_core::samples::builtin(t), t.to_string());
        }
        let names = |d: &Digest| named.get(d).cloned().unwrap_or_else(|| d.short(8));
        let (defs, prims) = (Records::new(&self.records), HashMap::new());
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
