//! Ordered-port graph canonicalization. Every candidate root is compared;
//! automorphic members share one class (the smallest index among equal
//! encodings), and the component is stored with one member per class.
use super::{field, Budget, ContentIdError, Identity, Part, Result, NORMALIZER_VERSION};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

fn bounded_field(budget: &mut Budget, out: &mut Vec<u8>, tag: &[u8], value: &[u8]) -> Result<()> {
    budget.retain(8 + tag.len() + value.len())?;
    field(out, tag, value);
    Ok(())
}

fn targets<K: Copy>(parts: &[Part<K>]) -> impl DoubleEndedIterator<Item = K> + '_ {
    parts.iter().filter_map(|p| match p {
        Part::Reference(id) => Some(*id),
        _ => None,
    })
}

/// Identities of every definition in `units` (each definition's encoding
/// from [`definition`](crate::definition)). Every referenced key must be a
/// unit too; the result does not depend on the map's iteration order.
pub fn identities<K: Copy + Eq + Hash>(
    units: &HashMap<K, Vec<Part<K>>>,
    budget: &mut Budget,
) -> Result<HashMap<K, Identity>> {
    // Validate and account for caller-owned input before allocating graph copies.
    for parts in units.values() {
        budget.step()?;
        for part in parts {
            budget.step()?;
            if let Part::Bytes(bytes) = part {
                budget.retain(bytes.len())?;
            }
            if let Part::Reference(target) = part {
                if !units.contains_key(target) {
                    return Err(ContentIdError::MalformedSyntax);
                }
            }
        }
    }
    // Iterative Kosaraju: no native stack use proportional to component size.
    let mut visited = HashSet::new();
    let mut finish = Vec::new();
    let mut reverse: HashMap<K, Vec<K>> = HashMap::new();
    for (&id, parts) in units {
        for target in targets(parts) {
            budget.step()?;
            reverse.entry(target).or_default().push(id);
        }
    }
    for &root in units.keys() {
        let mut stack = vec![(root, false)];
        while let Some((id, exit)) = stack.pop() {
            budget.step()?;
            if exit {
                finish.push(id);
                continue;
            }
            if !visited.insert(id) {
                continue;
            }
            stack.push((id, true));
            for target in targets(&units[&id]).rev() {
                stack.push((target, false));
            }
        }
    }
    let mut groups = Vec::new();
    visited.clear();
    while let Some(root) = finish.pop() {
        if visited.contains(&root) {
            continue;
        }
        let mut group = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            budget.step()?;
            if !visited.insert(id) {
                continue;
            }
            group.push(id);
            stack.extend(reverse.get(&id).into_iter().flatten().copied());
        }
        groups.push(group);
    }
    // SCCs are source-first; dependencies are needed first.
    let mut done: HashMap<K, Identity> = HashMap::new();
    for group in groups.into_iter().rev() {
        // The component's bytes: `size`, then each of `order`'s members with
        // references inside the component written as `number`'s indices.
        let encode = |budget: &mut Budget,
                      done: &HashMap<K, Identity>,
                      order: &[K],
                      number: &HashMap<K, u32>,
                      alias: &HashMap<K, K>,
                      size: u32|
         -> Result<Vec<u8>> {
            let mut bytes = Vec::new();
            bounded_field(
                budget,
                &mut bytes,
                b"moonkale-component",
                &NORMALIZER_VERSION.to_le_bytes(),
            )?;
            bounded_field(budget, &mut bytes, b"size", &size.to_le_bytes())?;
            for id in order {
                bounded_field(budget, &mut bytes, b"member", &[])?;
                for part in &units[id] {
                    budget.step()?;
                    match part {
                        Part::Bytes(value) => bounded_field(budget, &mut bytes, b"syntax", value)?,
                        Part::Reference(target) => {
                            if let Some(index) = alias.get(target).and_then(|a| number.get(a)) {
                                bounded_field(
                                    budget,
                                    &mut bytes,
                                    b"internal",
                                    &index.to_le_bytes(),
                                )?;
                            } else {
                                let target =
                                    done.get(target).ok_or(ContentIdError::MalformedSyntax)?;
                                bounded_field(budget, &mut bytes, b"external", &target.digest)?;
                            }
                        }
                    }
                }
                bounded_field(budget, &mut bytes, b"end-member", &[])?;
            }
            Ok(bytes)
        };
        // Each member's representative in the current round, and the
        // members being ordered. Automorphic members tie on the smallest
        // index; like sophia-hash, they collapse into classes (dense class
        // numbers, references written as classes, one member per class,
        // size = the number of classes). The collapsed group is what gets
        // stored, so it is ordered again, as a group of its own, until
        // nothing collapses: the tie's class numbers are not its canonical
        // order (G-BUG-01). Each round has fewer members, so this ends.
        let mut alias: HashMap<K, K> = group.iter().map(|&id| (id, id)).collect();
        let mut current: Vec<K> = group.clone();
        let (best, indices) = loop {
            let members: HashSet<K> = current.iter().copied().collect();
            let mut best: Option<Vec<u8>> = None;
            let mut indices: HashMap<K, u32> = HashMap::new();
            for &root in &current {
                let mut order = Vec::new();
                let mut numbered = HashMap::new();
                let mut stack = vec![root];
                while let Some(id) = stack.pop() {
                    budget.step()?;
                    if numbered.contains_key(&id) {
                        continue;
                    }
                    numbered.insert(id, order.len() as u32);
                    order.push(id);
                    // The syntax/reference order, never HashMap iteration order.
                    for target in targets(&units[&id]).rev() {
                        if let Some(&target) = alias.get(&target).filter(|t| members.contains(*t)) {
                            stack.push(target);
                        }
                    }
                }
                let size = current.len() as u32;
                let bytes = encode(budget, &done, &order, &numbered, &alias, size)?;
                match &best {
                    Some(previous) if bytes > *previous => {}
                    Some(previous) if bytes == *previous => {
                        for (id, index) in numbered {
                            let entry = indices.entry(id).or_insert(index);
                            *entry = (*entry).min(index);
                        }
                    }
                    _ => {
                        best = Some(bytes);
                        indices = numbered;
                    }
                }
            }
            let best = best.ok_or(ContentIdError::MalformedSyntax)?;
            let mut distinct: Vec<u32> = indices.values().copied().collect();
            distinct.sort_unstable();
            distinct.dedup();
            if distinct.len() == current.len() {
                break (best, indices);
            }
            // The first member of each class, in `current`'s order, found in
            // one pass; every step is charged to the budget.
            let class: HashMap<K, usize> = current
                .iter()
                .map(|id| (*id, distinct.binary_search(&indices[id]).unwrap()))
                .collect();
            let mut first: Vec<Option<K>> = vec![None; distinct.len()];
            for id in &current {
                budget.step()?;
                first[class[id]].get_or_insert(*id);
            }
            let representatives: Vec<K> = first
                .into_iter()
                .collect::<Option<_>>()
                .ok_or(ContentIdError::MalformedSyntax)?;
            for representative in alias.values_mut() {
                budget.step()?;
                *representative = representatives[class[representative]];
            }
            current = representatives;
        };
        let size = current.len() as u32;
        let digest = *blake3::hash(&best).as_bytes();
        for id in group.iter() {
            let index = indices[&alias[id]];
            let mut bytes = Vec::new();
            bounded_field(budget, &mut bytes, b"moonkale-member", &digest)?;
            bounded_field(budget, &mut bytes, b"index", &index.to_le_bytes())?;
            let member_digest = *blake3::hash(&bytes).as_bytes();
            done.insert(
                *id,
                Identity {
                    digest: member_digest,
                    normalizer_version: NORMALIZER_VERSION,
                    component_digest: digest,
                    component_index: index,
                    component_size: size,
                },
            );
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    type Units = HashMap<u8, Vec<Part<u8>>>;
    fn id(n: u8) -> u8 {
        n
    }
    fn bytes(n: u8) -> Part<u8> {
        Part::Bytes(vec![n])
    }
    #[test]
    fn dependency_diamond_and_disconnected_units_do_not_depend_on_insertion_order() {
        let mut graph = Units::new();
        graph.insert(
            id(1),
            vec![bytes(1), Part::Reference(id(2)), Part::Reference(id(3))],
        );
        graph.insert(id(2), vec![bytes(2), Part::Reference(id(4))]);
        graph.insert(id(3), vec![bytes(3), Part::Reference(id(4))]);
        graph.insert(id(4), vec![bytes(4)]);
        graph.insert(id(5), vec![bytes(5)]);
        let first = identities(&graph, &mut Budget::default()).unwrap();
        let reversed = graph
            .clone()
            .into_iter()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        assert_eq!(
            first,
            identities(&reversed, &mut Budget::default()).unwrap()
        );
        graph.insert(id(4), vec![bytes(8)]);
        let changed = identities(&graph, &mut Budget::default()).unwrap();
        for n in 1..5 {
            assert_ne!(first[&id(n)].digest, changed[&id(n)].digest);
        }
        assert_eq!(first[&id(5)], changed[&id(5)]);
    }
    #[test]
    fn ordered_ports_distinguish_different_wiring_and_component_members() {
        let graph = Units::from([
            (
                id(1),
                vec![bytes(1), Part::Reference(id(2)), Part::Reference(id(1))],
            ),
            (id(2), vec![bytes(2), Part::Reference(id(1))]),
        ]);
        let first = identities(&graph, &mut Budget::default()).unwrap();
        assert_ne!(first[&id(1)].digest, first[&id(2)].digest);
        assert_eq!(
            first[&id(1)].component_digest,
            first[&id(2)].component_digest
        );
        let mut other = graph.clone();
        other.insert(
            id(1),
            vec![bytes(1), Part::Reference(id(1)), Part::Reference(id(2))],
        );
        assert_ne!(first, identities(&other, &mut Budget::default()).unwrap());
    }
    #[test]
    fn automorphic_members_share_one_class_and_the_component_counts_classes() {
        // Sophia's probe (2026-11-08): `fn f() { g() }` and `fn g() { f() }`
        // have identical bodies up to each other. Both get index 0, so the
        // component must have size 1, or Sophia's verify sees one of two.
        let pair = Units::from([
            (id(1), vec![bytes(9), Part::Reference(id(2))]),
            (id(2), vec![bytes(9), Part::Reference(id(1))]),
        ]);
        let got = identities(&pair, &mut Budget::default()).unwrap();
        assert_eq!(got[&id(1)], got[&id(2)]);
        assert_eq!(got[&id(1)].component_index, 0);
        assert_eq!(got[&id(1)].component_size, 1);
        // A self-recursive singleton with the same body is the same component.
        let single = Units::from([(id(3), vec![bytes(9), Part::Reference(id(3))])]);
        assert_eq!(
            identities(&single, &mut Budget::default()).unwrap()[&id(3)],
            got[&id(1)]
        );
        // Three identical members in a cycle collapse to one class as well.
        let cycle = Units::from([
            (id(1), vec![bytes(9), Part::Reference(id(2))]),
            (id(2), vec![bytes(9), Part::Reference(id(3))]),
            (id(3), vec![bytes(9), Part::Reference(id(1))]),
        ]);
        let got = identities(&cycle, &mut Budget::default()).unwrap();
        assert!(got
            .values()
            .all(|i| i.component_size == 1 && i.component_index == 0));
        // Members that differ keep their own classes and the full size.
        let mixed = Units::from([
            (id(1), vec![bytes(1), Part::Reference(id(2))]),
            (id(2), vec![bytes(2), Part::Reference(id(1))]),
        ]);
        let got = identities(&mixed, &mut Budget::default()).unwrap();
        assert_ne!(got[&id(1)].digest, got[&id(2)].digest);
        assert_eq!(got[&id(1)].component_size, 2);
        let mut indices = [got[&id(1)].component_index, got[&id(2)].component_index];
        indices.sort_unstable();
        assert_eq!(indices, [0, 1]);
    }
    /// Quotient invariance (G-BUG-01 of the Gemini review of Sophia,
    /// 2026-12-04): a group is stored as one member per class, with
    /// references written as classes. Ordering that stored quotient must give
    /// the same identities, or saving an unchanged group mints new ones. The
    /// groups are two-sheet covers of random base graphs, so swapping the
    /// sheets is an automorphism.
    #[test]
    fn every_quotient_has_its_groups_identities() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |k: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % k as u64) as usize
        };
        let (mut failures, mut collapsed) = (0, 0);
        for _ in 0..5_000 {
            let b = 1 + next(4);
            let base: Vec<(u8, Vec<(usize, usize)>)> = (0..b)
                .map(|m| {
                    let mut r: Vec<(usize, usize)> =
                        (0..next(3)).map(|_| (next(b), next(2))).collect();
                    r.insert(next(r.len() + 1), ((m + 1) % b, next(2)));
                    (next(2) as u8, r)
                })
                .collect();
            let n = 2 * b;
            let parts = |label: u8, targets: Vec<usize>, tail_last: bool| {
                let mut p: Vec<Part<u8>> = targets
                    .into_iter()
                    .map(|t| Part::Reference(t as u8))
                    .collect();
                if tail_last {
                    p.push(bytes(label))
                } else {
                    p.insert(0, bytes(label))
                }
                p
            };
            for tail_last in [false, true] {
                let group: Units = (0..n)
                    .map(|m| {
                        let (label, r) = &base[m % b];
                        let t = r.iter().map(|&(j, f)| j + ((m / b) ^ f) * b).collect();
                        (m as u8, parts(*label, t, tail_last))
                    })
                    .collect();
                // Only connected covers: every member reaches member 0 and is
                // reached from it. (Two disjoint copies of one group share a
                // component digest, so the digests cannot tell.)
                let reach = |forward: bool| {
                    let mut seen = vec![false; n];
                    let mut stack = vec![0usize];
                    while let Some(m) = stack.pop() {
                        if std::mem::replace(&mut seen[m], true) {
                            continue;
                        }
                        for (from, parts) in &group {
                            for part in parts {
                                if let Part::Reference(to) = part {
                                    let (a, b) = if forward { (*from, *to) } else { (*to, *from) };
                                    if a as usize == m {
                                        stack.push(b as usize);
                                    }
                                }
                            }
                        }
                    }
                    seen.into_iter().all(|x| x)
                };
                if !(reach(true) && reach(false)) {
                    continue;
                }
                let got = identities(&group, &mut Budget::default()).unwrap();
                // The same group under other keys gives each member the same
                // identity (input order and representative choice; GLM's
                // review of the fix).
                let mut perm: Vec<u8> = (0..n as u8).collect();
                for i in (1..n).rev() {
                    perm.swap(i, next(i + 1));
                }
                let relabelled: Units = group
                    .iter()
                    .map(|(m, parts)| {
                        let parts = parts
                            .iter()
                            .map(|part| match part {
                                Part::Reference(t) => Part::Reference(perm[*t as usize]),
                                other => other.clone(),
                            })
                            .collect();
                        (perm[*m as usize], parts)
                    })
                    .collect();
                let moved = identities(&relabelled, &mut Budget::default()).unwrap();
                if (0..n as u8).any(|m| moved[&perm[m as usize]] != got[&m]) {
                    failures += 1;
                }
                let size = got[&0].component_size as usize;
                if size == n {
                    continue;
                }
                collapsed += 1;
                let rep = |c: u32| (0..n as u8).find(|m| got[m].component_index == c).unwrap();
                let quotient: Units = (0..size as u32)
                    .map(|c| {
                        let p = group[&rep(c)]
                            .iter()
                            .map(|part| match part {
                                Part::Reference(t) => Part::Reference(got[t].component_index as u8),
                                other => other.clone(),
                            })
                            .collect();
                        (c as u8, p)
                    })
                    .collect();
                let again = identities(&quotient, &mut Budget::default()).unwrap();
                // Every member, not only the representatives, keeps the id
                // of its class in the stored quotient.
                if (0..n as u8).any(|m| again[&(got[&m].component_index as u8)] != got[&m]) {
                    failures += 1;
                }
            }
        }
        assert!(
            collapsed > 100,
            "too few symmetric groups generated: {collapsed}"
        );
        assert_eq!(
            failures, 0,
            "groups whose stored quotient has other identities"
        );
    }
    #[test]
    fn canonicalization_budget_has_no_partial_success() {
        let graph = Units::from([(id(1), vec![Part::Reference(id(1))])]);
        assert_eq!(
            identities(
                &graph,
                &mut Budget {
                    steps: crate::MAX_STEPS,
                    ..Budget::new()
                }
            ),
            Err(ContentIdError::LimitExceeded)
        );
    }
}
