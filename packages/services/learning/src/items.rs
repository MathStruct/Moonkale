//! What the sites publish (§3 to §5, §9), and what a learner can choose of it.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The largest file of a site that is read.
pub const MAX_BYTES: usize = 16 * 1024 * 1024;

/// What this program can ask; an item of another kind is left out (§8.3).
const ASKS: [&str; 5] = ["recall", "fill", "solve", "prove", "state"];
const KINDS: [&str; 4] = ["flashcard", "exercise", "theorem", "definition"];
/// More gaps than this in one card are not asked.
const MAX_GAPS: u32 = 200;

/// `static/items.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ItemList {
    pub format: u32,
    pub site: String,
    pub title: String,
    #[serde(default)]
    pub moved: BTreeMap<String, String>,
    #[serde(default)]
    pub requires: BTreeMap<String, Vec<Required>>,
    pub pages: Vec<ListedPage>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Required {
    pub page: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListedPage {
    pub page: String,
    pub title: String,
    pub hash: String,
    pub items: Vec<ListedItem>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListedItem {
    pub id: String,
    pub kind: String,
}

/// `static/items/<page>.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ItemPage {
    pub format: u32,
    pub page: String,
    pub title: String,
    #[serde(default)]
    pub lang: String,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub ask: String,
    pub title: String,
    pub front: String,
    #[serde(default)]
    pub back: String,
    #[serde(default)]
    pub hints: Vec<String>,
    #[serde(default)]
    pub gaps: u32,
    #[serde(default)]
    pub hidden: bool,
    pub hash: String,
}

/// `static/decks.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeckList {
    pub format: u32,
    pub decks: Vec<Deck>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Deck {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub items: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Site {
    pub list: ItemList,
    pub decks: Vec<Deck>,
}

fn parse<T: for<'a> Deserialize<'a>>(text: &str) -> Result<T, String> {
    if text.len() > MAX_BYTES {
        return Err("the file is too large".into());
    }
    serde_json::from_str(text).map_err(|e| e.to_string())
}

fn known_format(format: u32) -> Result<(), String> {
    if format == 1 {
        return Ok(());
    }
    Err(format!("format {format} is newer than this program"))
}

/// A site from its two files; the list has to say the site it was asked of.
pub fn read_site(site: &str, list: &str, decks: Option<&str>) -> Result<Site, String> {
    let list: ItemList = parse(list)?;
    known_format(list.format)?;
    if list.site != site {
        return Err(format!("the list is of {}", list.site));
    }
    let decks = match decks {
        Some(text) => {
            let decks: DeckList = parse(text)?;
            known_format(decks.format)?;
            decks.decks
        }
        None => Vec::new(),
    };
    Ok(Site { list, decks })
}

pub fn read_page(page: &str, text: &str) -> Result<ItemPage, String> {
    let file: ItemPage = parse(text)?;
    known_format(file.format)?;
    if file.page != page {
        return Err(format!("the file is of {}", file.page));
    }
    Ok(file)
}

/// Something to ask: an item, or one gap of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// The id events have it by, with `~n` for a gap.
    pub id: String,
    pub item: Item,
    pub gap: Option<u32>,
    pub page: PageRef,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageRef {
    /// `site/page`.
    pub id: String,
    pub title: String,
    pub lang: String,
}

/// An id without its gap.
pub fn card_of(id: &str) -> &str {
    match id.rsplit_once('~') {
        Some((card, gap)) if !gap.is_empty() && gap.bytes().all(|c| c.is_ascii_digit()) => card,
        _ => id,
    }
}

/// What a page has to ask, in the order of its text.
pub fn cards_of(site: &str, page: &ItemPage) -> Vec<Card> {
    let on = PageRef {
        id: format!("{site}/{}", page.page),
        title: page.title.clone(),
        lang: page.lang.clone(),
    };
    let known = |i: &&Item| {
        ASKS.contains(&i.ask.as_str()) && KINDS.contains(&i.kind.as_str()) && i.gaps <= MAX_GAPS
    };
    let mut cards = Vec::new();
    for item in page.items.iter().filter(known) {
        let id = format!("{}#{}", on.id, item.id);
        let mut add = |id: String, gap: Option<u32>| {
            cards.push(Card {
                id,
                gap,
                item: item.clone(),
                page: on.clone(),
            });
        };
        if item.gaps == 0 {
            add(id, None);
        } else {
            (1..=item.gaps).for_each(|n| add(format!("{id}~{n}"), Some(n)));
        }
    }
    cards
}

/// What a learner can choose: a deck, or a page for all its items.
#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub id: String,
    pub title: String,
    pub description: String,
    pub count: usize,
}

/// Text with its numbers as numbers: "Chapter 2" before "Chapter 10".
fn by_number(text: &str) -> Vec<(String, u64)> {
    let mut parts = vec![(String::new(), 0_u64)];
    let mut digits = false;
    for c in text.to_lowercase().chars() {
        let last = parts.last_mut().expect("never empty");
        if let Some(n) = c.to_digit(10) {
            last.1 = last.1.saturating_mul(10).saturating_add(n.into());
            digits = true;
        } else {
            if digits {
                parts.push((String::new(), 0));
                digits = false;
            }
            parts.last_mut().expect("never empty").0.push(c);
        }
    }
    parts
}

/// The sites a learner has, and what follows from their lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub sites: Vec<Site>,
    /// By `site/page`.
    pub pages: HashMap<String, ItemPage>,
}

impl Site {
    /// Decks first, then pages with something this program can ask.
    pub fn collections(&self) -> Vec<Collection> {
        let mut pages: Vec<_> = self
            .list
            .pages
            .iter()
            .map(|p| Collection {
                id: format!("{}/{}", self.list.site, p.page),
                title: p.title.clone(),
                description: String::new(),
                count: p
                    .items
                    .iter()
                    .filter(|i| KINDS.contains(&i.kind.as_str()))
                    .count(),
            })
            .filter(|c| c.count > 0)
            .collect();
        pages.sort_by_cached_key(|c| by_number(&c.title));
        let decks = self.decks.iter().map(|d| Collection {
            id: d.id.clone(),
            title: d.title.clone(),
            description: d.description.clone(),
            count: d.items.len(),
        });
        decks.chain(pages).collect()
    }
}

impl Library {
    /// The site a page or an item is of: a site may lie within another's address.
    pub fn site_of(&self, id: &str) -> Option<&Site> {
        self.sites
            .iter()
            .filter(|s| {
                id.strip_prefix(&s.list.site)
                    .is_some_and(|r| r.starts_with('/'))
            })
            .max_by_key(|s| s.list.site.len())
    }

    /// The id of an item or a page today, by the sites' lists of pages that have moved.
    pub fn current(&self, id: &str) -> String {
        let (page, item) = match id.split_once('#') {
            Some((page, item)) => (page, Some(item)),
            None => (id, None),
        };
        let moved = self.site_of(page).and_then(|s| {
            let site = &s.list.site;
            let to = s.list.moved.get(&page[site.len() + 1..])?;
            Some(format!("{site}/{to}"))
        });
        let page = moved.as_deref().unwrap_or(page);
        match item {
            Some(item) => format!("{page}#{item}"),
            None => page.to_string(),
        }
    }

    fn entries(&self, collection: &str) -> Vec<String> {
        let deck = self
            .sites
            .iter()
            .flat_map(|s| &s.decks)
            .find(|d| d.id == collection);
        match deck {
            Some(deck) => deck.items.iter().map(|id| self.current(id)).collect(),
            None => vec![self.current(collection)],
        }
    }

    /// The pages a collection needs, by `site/page`.
    pub fn pages_of(&self, collection: &str) -> Vec<String> {
        let mut seen = HashSet::new();
        self.entries(collection)
            .iter()
            .map(|id| id.split('#').next().unwrap_or_default().to_string())
            .filter(|page| seen.insert(page.clone()))
            .collect()
    }

    /// The cards of the chosen collections, each once; those of a page after those of the pages
    /// it requires (§9).
    pub fn cards(&self, chosen: &[String]) -> Vec<Card> {
        let mut seen = HashSet::new();
        let mut cards = Vec::new();
        for entry in chosen.iter().flat_map(|c| self.entries(c)) {
            let page = entry.split('#').next().unwrap_or_default();
            let (Some(file), Some(site)) = (self.pages.get(page), self.site_of(page)) else {
                continue;
            };
            let whole = entry == page;
            cards.extend(
                cards_of(&site.list.site, file)
                    .into_iter()
                    .filter(|c| whole || card_of(&c.id) == entry)
                    .filter(|c| seen.insert(c.id.clone())),
            );
        }
        self.in_order(cards)
    }

    fn in_order(&self, cards: Vec<Card>) -> Vec<Card> {
        let mut by_page: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, card) in cards.iter().enumerate() {
            by_page.entry(card.page.id.clone()).or_default().push(i);
        }
        let (mut taken, mut order) = (HashSet::new(), Vec::new());
        let mut reached = HashSet::new();
        for (i, card) in cards.iter().enumerate() {
            if reached.insert(&card.page.id) {
                for needed in self.way_to(std::slice::from_ref(&card.page.id)) {
                    let of = by_page.get(&needed.page).into_iter().flatten();
                    order.extend(of.copied().filter(|n| taken.insert(*n)));
                }
            }
            if taken.insert(i) {
                order.push(i);
            }
        }
        let mut cards: Vec<_> = cards.into_iter().map(Some).collect();
        order.into_iter().filter_map(|i| cards[i].take()).collect()
    }

    /// What a page names itself as required, by `site/page`.
    pub fn required_by(&self, page: &str) -> Vec<Required> {
        let Some(list) = self.site_of(page).map(|s| &s.list) else {
            return Vec::new();
        };
        let needs = list.requires.get(&page[list.site.len() + 1..]);
        needs
            .into_iter()
            .flatten()
            .map(|r| Required {
                page: format!("{}/{}", list.site, r.page),
                title: r.title.clone(),
            })
            .collect()
    }

    /// All that pages require, each after what it requires itself. A circle is broken where it
    /// closes. Without recursion, since the lists come from outside.
    pub fn way_to(&self, pages: &[String]) -> Vec<Required> {
        let mut seen: HashSet<String> = pages.iter().cloned().collect();
        let mut way = Vec::new();
        for page in pages {
            let mut open = vec![(None, self.required_by(page).into_iter())];
            while let Some((_, needs)) = open.last_mut() {
                match needs.next() {
                    Some(need) if seen.insert(need.page.clone()) => {
                        let further = self.required_by(&need.page).into_iter();
                        open.push((Some(need), further));
                    }
                    Some(_) => {}
                    None => way.extend(open.pop().and_then(|(done, _)| done)),
                }
            }
        }
        way
    }

    /// What a collection builds on that has something to ask and is not among the chosen cards.
    pub fn missing_for(&self, collection: &str, chosen: &[Card]) -> Vec<Required> {
        let have: HashSet<&str> = chosen.iter().map(|c| c.page.id.as_str()).collect();
        let asks: HashSet<String> = self
            .sites
            .iter()
            .flat_map(|s| s.collections())
            .map(|c| c.id)
            .collect();
        self.way_to(&self.pages_of(collection))
            .into_iter()
            .filter(|r| asks.contains(&r.page) && !have.contains(r.page.as_str()))
            .collect()
    }
}
