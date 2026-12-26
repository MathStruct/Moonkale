//! What the printer's check of itself costs (B-110): printing the sample
//! program and a generated one, with and without reading the text back. See
//! `sophia-bench-print.md`.

use std::collections::{BTreeMap, HashMap};

use sophia_bench::{Shape, arg, at_least, generate, median_time};
use sophia_hash::Digest;
use sophialang_core::{Body, Definition, Kind, definition_of, normalise_batch, samples};
use sophialang_syntax::{Env, Found, Profile, ToPrint, print, print_checked, split_path};

/// The names in memory, so the times are the printer's and not a store's.
#[derive(Default)]
struct Names {
    found: HashMap<String, Found>,
    of: HashMap<Digest, Vec<String>>,
    constructors: HashMap<Digest, Vec<String>>,
}

impl Names {
    fn add(&mut self, path: &str, found: Found) {
        let (Found::Content(id) | Found::Nominal(id)) = found;
        self.found.insert(path.into(), found);
        self.of.entry(id).or_default().push(path.into());
    }
}

impl Env for Names {
    fn lookup(&self, path: &str) -> Option<Found> {
        self.found.get(path).copied()
    }
    fn constructors(&self, data: &Digest) -> Option<Vec<String>> {
        self.constructors.get(data).cloned()
    }
    fn names_of(&self, target: &Digest) -> Vec<String> {
        self.of.get(target).cloned().unwrap_or_default()
    }
}

fn measure(what: &str, ns: &str, program: Vec<(String, Definition)>, runs: usize) {
    let (paths, defs): (Vec<String>, Vec<Definition>) = program.into_iter().unzip();
    let records = normalise_batch(&defs, &mut Default::default()).expect("the program normalises");
    let mut env = Names::default();
    for (path, _, id) in samples::nominals() {
        env.add(path, Found::Nominal(id));
    }
    // One entry per component and member: equal definitions print once.
    let mut groups: BTreeMap<Digest, BTreeMap<u32, (String, Digest, Definition)>> = BTreeMap::new();
    for (path, r) in paths.iter().zip(&records) {
        let def = definition_of(r).expect("a record decodes");
        env.add(path, Found::Content(r.id));
        if let Body::Constructors(cs) = &def.body {
            let names = cs.iter().map(|c| c.name.clone()).collect();
            env.constructors.insert(r.id, names);
        }
        let name = split_path(path).pop().unwrap_or_default().to_string();
        groups
            .entry(r.component)
            .or_default()
            .insert(r.index, (name, r.id, def));
    }
    let groups: Vec<Vec<ToPrint>> = groups
        .values()
        .map(|g| {
            g.iter()
                .map(|(index, (name, id, def))| ToPrint {
                    name,
                    def,
                    id: Some(*id),
                    index: *index,
                    // A signature prints as the relation it belongs to.
                    relation: def.kind == Kind::Relation,
                })
                .collect()
        })
        .collect();
    let profile = Profile::julia();
    let bytes: usize = groups
        .iter()
        .map(|g| print(&env, ns, &profile, g).len())
        .sum();
    let faults: Vec<String> = groups
        .iter()
        .filter_map(|g| print_checked(&env, ns, &profile, g).mismatch)
        .map(|e| e.to_string())
        .collect();
    let plain = median_time(runs, || {
        for g in &groups {
            std::hint::black_box(print(&env, ns, &profile, g));
        }
    });
    let checked = median_time(runs, || {
        for g in &groups {
            std::hint::black_box(print_checked(&env, ns, &profile, g));
        }
    });
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1e3;
    println!(
        "| {what} | {} | {:.1} | {:.2} | {:.2} | {:.1} | {} |",
        paths.len(),
        bytes as f64 / 1e3,
        ms(plain),
        ms(checked),
        ms(checked.saturating_sub(plain)) * 1e3 / groups.len() as f64,
        faults.len()
    );
    for f in faults.iter().take(5) {
        eprintln!("{what}: {f}");
    }
}

fn main() {
    let n = arg("--n").map_or(10_000, |s| at_least("--n", &s, 2));
    let runs = arg("--runs").map_or(5, |s| at_least("--runs", &s, 1));
    println!(
        "| program | definitions | text (KB) | print (ms) | print and check (ms) | check per group (µs) | not read back |"
    );
    println!("|---|---|---|---|---|---|---|");
    let sample = samples::program()
        .into_iter()
        .map(|(n, d)| (n.to_string(), d))
        .collect();
    measure("sample", "sample", sample, runs);
    measure("generated", "gen", generate(1, n, Shape::default()), runs);
}
