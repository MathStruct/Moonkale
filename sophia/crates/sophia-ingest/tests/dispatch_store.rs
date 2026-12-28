//! B-039: dispatch facts in a store, on the runs Julia recorded for E-3
//! (`julia-semantics/invalidation`, Julia 1.13.1). The generic functions,
//! their methods and signatures and every call's argument types go into a
//! store; the store resolves each call, the change's method is added, and the
//! store says which facts are stale. Scored against what Julia says each call
//! could reach before and after.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use sophia_hash::{Digest, NominalId};
use sophia_ingest::invalidation::{FactKind, Run, Score, Ty};
use sophia_store::sqlite::Sqlite;
use sophia_store::{Call, Signature, Store, TypeDecl};

const DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/julia-semantics/invalidation/truth"
);

/// The function a signature is of: its first argument's type, the function
/// itself or, for a constructor, the type constructed.
fn function(sig: &Ty) -> String {
    let Ty::Tuple(xs) = sig else {
        return format!("{sig:?}");
    };
    match xs.first() {
        Some(Ty::Named { name, .. }) => name.clone(),
        Some(Ty::Type(x)) => match x.as_ref() {
            Ty::Named { name, .. } => format!("Type {name}"),
            other => format!("Type {other:?}"),
        },
        other => format!("{other:?}"),
    }
}

#[derive(Debug, Default)]
struct Measured {
    calls: usize,
    /// Calls for which the store reached exactly Julia's methods.
    exact: usize,
    /// Methods Julia reaches that the store does not: unsound.
    missed: usize,
    /// Methods the store reaches that Julia does not.
    extra: usize,
    stale: Score,
}

fn measure(change: &str) -> Measured {
    let text = std::fs::read_to_string(Path::new(DIR).join(format!("{change}.tsv"))).unwrap();
    let run = Run::parse(&text).unwrap();
    let types: Vec<TypeDecl> = text
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f[0] == "type").then(|| TypeDecl {
                name: f[1].into(),
                abstract_: f[2] == "1",
                supers: f[3].split_whitespace().map(Into::into).collect(),
                parent: None,
            })
        })
        .collect();
    // Only the types a signature names, so a fact holds what it needs.
    let signature = |ty: &Ty| {
        let printed = format!("{ty:?}");
        Signature {
            ty: ty.clone(),
            types: types
                .iter()
                .filter(|t| printed.contains(&format!("\"{}\"", t.name)))
                .cloned()
                .collect(),
        }
    };

    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(Sqlite::open(dir.path().join("s")).unwrap());
    // A stand-in record for a method or a caller: its name is its content.
    let record = |name: &str| sophia_store::folder::source_record("", name);
    let id = |name: &str| record(name).id;
    let mut generics: HashMap<String, NominalId> = HashMap::new();
    let mut generic = |store: &Store<Sqlite>, name: String| {
        let n = generics.len();
        *generics.entry(name).or_insert_with(|| {
            store
                .new_nominal("julia", "generic", &format!("jl.g{n}"))
                .unwrap()
        })
    };

    let new: BTreeSet<&str> = run.new_methods.iter().map(|(m, _)| m.as_str()).collect();
    let mut tables: BTreeMap<NominalId, Vec<(Digest, Ty)>> = BTreeMap::new();
    let mut signatures = Vec::new();
    let mut old: Vec<(&String, &Ty)> = run.methods.iter().collect();
    old.sort_by_key(|(m, _)| *m);
    for (m, ty) in old {
        if new.contains(m.as_str()) {
            continue;
        }
        let g = generic(&store, function(ty));
        tables.entry(g).or_default().push((id(m), ty.clone()));
        signatures.push((id(m), signature(ty)));
    }
    let records: Vec<_> = run.methods.keys().map(|m| record(m)).collect();
    store.put_records(&records).unwrap();
    let records: Vec<_> = run.new_methods.iter().map(|(m, _)| record(m)).collect();
    store.put_records(&records).unwrap();
    store.record_signatures(&signatures).unwrap();
    for (g, methods) in &tables {
        let ids: Vec<Digest> = methods.iter().map(|m| m.0).collect();
        store.add_members(g, &ids).unwrap();
    }

    // Every call Julia could list the methods of, before and after.
    let asked: Vec<_> = run
        .facts
        .iter()
        .filter(|f| f.kind != FactKind::Own && f.before.is_some() && f.after.is_some())
        .collect();
    let calls: Vec<Call> = asked
        .iter()
        .map(|f| Call {
            caller: id(&f.caller),
            generic: generic(&store, function(&f.sig)),
            sig: signature(&f.sig),
            invoke: f.kind == FactKind::Invoke,
        })
        .collect();
    let (_, facts) = store.record_dispatch(&calls).unwrap();

    let mut m = Measured {
        calls: asked.len(),
        ..Measured::default()
    };
    for (julia, fact) in asked.iter().zip(&facts) {
        let ours: BTreeSet<Digest> = sophia_store::dispatch::decode_dispatch(fact)
            .unwrap()
            .reached
            .into_iter()
            .collect();
        let theirs: BTreeSet<Digest> = julia
            .before
            .as_ref()
            .unwrap()
            .iter()
            .map(|m| id(m))
            .collect();
        m.exact += usize::from(ours == theirs);
        m.missed += theirs.difference(&ours).count();
        m.extra += ours.difference(&theirs).count();
        assert!(!store.is_stale(fact).unwrap(), "fresh: {}", julia.caller);
    }

    // The change, as Julia makes it: a method of the same signature replaces
    // the old one.
    for (name, ty) in &run.new_methods {
        let g = generic(&store, function(ty));
        store
            .record_signatures(&[(id(name), signature(ty))])
            .unwrap();
        for (old, t) in tables.get(&g).into_iter().flatten() {
            if t == ty {
                store.remove_method(&g, old).unwrap();
            }
        }
        store.add_method(&g, &id(name)).unwrap();
    }

    let mut predicted = BTreeSet::new();
    let mut truth = BTreeSet::new();
    for (i, (julia, fact)) in asked.iter().zip(&facts).enumerate() {
        if store.is_stale(fact).unwrap() {
            predicted.insert(i);
        }
        if julia.changed() {
            truth.insert(i);
        }
    }
    m.stale = Score::of(&predicted, &truth);
    m
}

#[test]
fn the_store_resolves_and_invalidates_as_julia_does() {
    let changes = [
        "area_any",
        "area_circle_redefined",
        "area_shape_redefined",
        "area_shape_revised",
        "area_sq",
        "convert_meters_int",
        "first_or_int",
        "helper_h_int",
        "length_circle",
        "new_subtype",
        "perimeter_sq",
        "scale_int",
    ];
    let all: Vec<(&str, Measured)> = changes.iter().map(|c| (*c, measure(c))).collect();
    // The ledger of [[Dispatch Invalidation]]: every changed call is stale
    // and no other; no method Julia reaches is left out. The extra methods
    // are parametric ones the lattice cannot rule out (B-115).
    let stale = [1, 6, 7, 7, 6, 0, 1, 1, 0, 5, 0, 1];
    for ((c, m), expected) in all.iter().zip(stale) {
        assert_eq!((m.calls, m.exact), (218, 206), "{c}");
        assert_eq!((m.missed, m.extra), (0, 19), "{c}");
        let score = Score {
            tp: expected,
            fp: 0,
            fn_: 0,
        };
        assert_eq!(m.stale, score, "{c}");
    }
}
