//! The store as the engine's facts: every base relation of [`Base`] read
//! through `ReadTx`'s access paths. See `facts.md`.

use sophia_datalog::Relations;
use sophia_hash::Digest;
use sophia_store::{ReadTx, Target};

use crate::Error;
use crate::ir::{Base, Val};

type Tuple = Vec<Val>;

/// One read transaction's base relations.
pub struct StoreFacts<'a>(pub &'a dyn ReadTx);

fn id(v: &Val) -> Option<&Digest> {
    match v {
        Val::Id(d) => Some(d),
        _ => None,
    }
}

fn text(v: &Val) -> Option<&str> {
    match v {
        Val::Text(s) => Some(s),
        _ => None,
    }
}

impl Relations for StoreFacts<'_> {
    type Schema = Base;
    type Error = Error;

    fn probe(&self, b: Base, col: usize, key: &Val) -> Result<Vec<Tuple>, Error> {
        let tx = self.0;
        let mut out: Vec<Tuple> = Vec::new();
        match (b, col) {
            (Base::Def, 0) => {
                if let Some(d) = id(key) {
                    out.extend(tx.kind_of(d)?.map(|k| vec![key.clone(), Val::Text(k)]));
                }
            }
            (Base::Def, 1) => {
                if let Some(k) = text(key) {
                    out.extend(
                        tx.records_of_kind(Some(k), usize::MAX)?
                            .into_iter()
                            .map(|d| vec![Val::Id(d), key.clone()]),
                    );
                }
            }
            (Base::Refs, 0) => {
                if let Some(d) = id(key) {
                    out.extend(
                        tx.refs_of(d)?
                            .into_iter()
                            .map(|r| vec![key.clone(), Val::Id(r)]),
                    );
                }
            }
            (Base::Refs, 1) => {
                if let Some(d) = id(key) {
                    out.extend(
                        tx.dependants(d)?
                            .into_iter()
                            .map(|r| vec![Val::Id(r), key.clone()]),
                    );
                }
            }
            (Base::Name, 0) => {
                if let Some(p) = text(key) {
                    out.extend(
                        tx.name(p)?
                            .map(|n| vec![key.clone(), Val::Id(n.target.digest())]),
                    );
                }
            }
            (Base::Name, 1) => {
                if let Some(d) = id(key) {
                    out.extend(
                        tx.names_of(d)?
                            .into_iter()
                            .map(|n| vec![Val::Text(n.path), key.clone()]),
                    );
                }
            }
            (Base::Member, 0) => {
                if let Some(d) = id(key) {
                    out.extend(
                        tx.relation(d)?
                            .into_iter()
                            .map(|e| vec![key.clone(), Val::Id(e.member)]),
                    );
                }
            }
            (Base::Member, 1) => {
                if let Some(d) = id(key) {
                    out.extend(
                        tx.memberships_of(d)?
                            .into_iter()
                            .map(|n| vec![Val::Id(n), key.clone()]),
                    );
                }
            }
            (Base::Nominal, 0) => {
                if let Some(d) = id(key) {
                    out.extend(tx.nominal(d)?.map(|n| vec![key.clone(), Val::Text(n.kind)]));
                }
            }
            (Base::Uses, 0) => {
                if let Some(d) = id(key)
                    && let Some(r) = tx.record(d)?
                {
                    out.extend(
                        r.nominal_refs
                            .into_iter()
                            .map(|n| vec![key.clone(), Val::Id(n)]),
                    );
                }
            }
            (Base::Annotation, 0) => {
                if let Some(d) = id(key)
                    && let Some(a) = tx.annotation(d)?
                {
                    out.extend(
                        a.subjects
                            .iter()
                            .map(|s| vec![key.clone(), Val::Text(a.kind.clone()), Val::Id(*s)]),
                    );
                }
            }
            (Base::Annotation, 2) => {
                if let Some(d) = id(key) {
                    out.extend(
                        tx.annotations_of(d)?
                            .into_iter()
                            .map(|a| vec![Val::Id(a.id), Val::Text(a.kind), key.clone()]),
                    );
                }
            }
            (Base::Fact, 2) => {
                if let Some(d) = id(key) {
                    out.extend(
                        tx.facts_of(d)?
                            .into_iter()
                            .map(|f| vec![Val::Id(f.id), Val::Text(f.kind), key.clone()]),
                    );
                }
            }
            _ => unreachable!("no access path for column {col} of {}", b.name()),
        }
        Ok(out)
    }

    fn scan(&self, b: Base) -> Result<Vec<Tuple>, Error> {
        let tx = self.0;
        Ok(match b {
            Base::Def => tx
                .all_kinds()?
                .into_iter()
                .map(|(d, k)| vec![Val::Id(d), Val::Text(k)])
                .collect(),
            Base::Refs => tx
                .all_refs()?
                .into_iter()
                .map(|(a, b)| vec![Val::Id(a), Val::Id(b)])
                .collect(),
            Base::Name => tx
                .names_under("", usize::MAX)?
                .into_iter()
                .map(|n| {
                    let t = match n.target {
                        Target::Content(d) | Target::Nominal(d) => d,
                    };
                    vec![Val::Text(n.path), Val::Id(t)]
                })
                .collect(),
            Base::Member => {
                let mut out = Vec::new();
                for n in tx.nominal_ids()? {
                    out.extend(
                        tx.relation(&n)?
                            .into_iter()
                            .map(|e| vec![Val::Id(n), Val::Id(e.member)]),
                    );
                }
                out
            }
            Base::Nominal => {
                let mut out = Vec::new();
                for n in tx.nominal_ids()? {
                    out.extend(tx.nominal(&n)?.map(|x| vec![Val::Id(n), Val::Text(x.kind)]));
                }
                out
            }
            Base::Uses => {
                let mut out = Vec::new();
                for d in tx.records_of_kind(None, usize::MAX)? {
                    if let Some(r) = tx.record(&d)? {
                        out.extend(
                            r.nominal_refs
                                .into_iter()
                                .map(|n| vec![Val::Id(d), Val::Id(n)]),
                        );
                    }
                }
                out
            }
            Base::Annotation => {
                let mut out = Vec::new();
                for s in tx.annotation_subjects()? {
                    out.extend(
                        tx.annotations_of(&s)?
                            .into_iter()
                            .map(|a| vec![Val::Id(a.id), Val::Text(a.kind), Val::Id(s)]),
                    );
                }
                out
            }
            Base::Fact => {
                let mut out = Vec::new();
                for s in tx.fact_subjects()? {
                    out.extend(
                        tx.facts_of(&s)?
                            .into_iter()
                            .map(|f| vec![Val::Id(f.id), Val::Text(f.kind), Val::Id(s)]),
                    );
                }
                out
            }
        })
    }

    /// Only `name` has a prefix column: the paths that start with `prefix`
    /// (any string, not only a namespace), read as a range: pages of
    /// [`ReadTx::names_from`] from `prefix` under its namespace, stopping at
    /// the first path past the range.
    fn prefix(&self, b: Base, p: &str) -> Result<Vec<Tuple>, Error> {
        debug_assert_eq!(b, Base::Name);
        let base = p.rfind('.').map_or("", |i| &p[..=i]);
        let mut out: Vec<Tuple> = Vec::new();
        let mut from = p.to_string();
        let mut page = 64;
        'pages: loop {
            let names = self.0.names_from(base, &from, page)?;
            let more = names.len() == page;
            for n in names {
                if !n.path.starts_with(p) {
                    break 'pages;
                }
                let t = match n.target {
                    Target::Content(d) | Target::Nominal(d) => d,
                };
                from.clear();
                from.push_str(&n.path);
                out.push(vec![Val::Text(n.path), Val::Id(t)]);
            }
            if !more {
                break;
            }
            // `from` is inclusive: the next path after the last one read.
            from.push('\0');
            page = (page * 2).min(4096);
        }
        Ok(out)
    }
}
