//! What to ask today. The order is the learning app's; the dates are §7's.

use crate::dates::{Day, ItemState, States};
use crate::items::{card_of, Card};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Due,
    Open,
    New,
}

/// A card to ask, by its place in the list it is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked {
    pub card: usize,
    pub why: Why,
    /// It was put off today.
    pub put_off: bool,
}

/// Its text is not what was graded last (§7.7).
pub fn is_changed(card: &Card, state: Option<&ItemState>) -> bool {
    state
        .and_then(|s| s.hash.as_ref())
        .is_some_and(|hash| *hash != card.item.hash)
}

/// The open items, due or not, those open longest first.
pub fn open(cards: &[Card], states: &States) -> Vec<usize> {
    let mut open: Vec<_> = (0..cards.len())
        .filter_map(|i| {
            let state = states.get(&cards[i].id)?;
            (state.open > 0).then_some((state.open_since, i))
        })
        .collect();
    open.sort();
    open.into_iter().map(|(_, i)| i).collect()
}

/// First what is due, the longest overdue first, open items among it; then new items in the order
/// of the cards; last what was put off today. Of a card with gaps one is asked a day, since each
/// shows the others.
pub fn queue(cards: &[Card], states: &States, today: Day, new_per_day: usize) -> Vec<Asked> {
    let state = |i: usize| states.get(&cards[i].id);
    let mut taken: HashSet<&str> = states
        .iter()
        .filter(|(_, s)| s.graded == Some(today) || s.opened == Some(today))
        .map(|(id, _)| card_of(id))
        .collect();
    let begun = states.values().filter(|s| s.begun == Some(today)).count();

    let mut due: Vec<_> = (0..cards.len())
        .filter_map(|i| Some((state(i)?.due.filter(|d| *d <= today)?, i)))
        .collect();
    due.sort();
    let mut asked: Vec<usize> = due
        .into_iter()
        .map(|(_, i)| i)
        .filter(|&i| taken.insert(card_of(&cards[i].id)))
        .collect();
    let fresh: Vec<usize> = (0..cards.len())
        .filter(|&i| state(i).is_none_or(|s| s.begun.is_none()))
        .filter(|&i| taken.insert(card_of(&cards[i].id)))
        .take(new_per_day.saturating_sub(begun))
        .collect();
    asked.extend(fresh);

    let deferred = |i: usize| state(i)?.deferred.filter(|(day, _)| *day == today);
    asked.sort_by_key(|&i| deferred(i).map(|(_, order)| order));
    asked
        .into_iter()
        .map(|i| Asked {
            card: i,
            why: match state(i) {
                Some(s) if s.begun.is_some() && s.open > 0 => Why::Open,
                Some(s) if s.begun.is_some() => Why::Due,
                _ => Why::New,
            },
            put_off: deferred(i).is_some(),
        })
        .collect()
}
