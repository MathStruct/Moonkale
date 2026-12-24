//! The learner's desk: what was chosen, the history, and what follows from them.

use crate::keep::{self, PageRow, Setup};
use crate::{fetch, manifest, L};
use dioxus::prelude::*;
use moonkale_ext_api::{t, StateAccess, Workspace};
use moonkale_learning::dates::{day_of, due_after, states, Day, States};
use moonkale_learning::events::{read, stamp, unite, write, Answer, Event, Moment};
use moonkale_learning::items::{Card, Library, Site};
use moonkale_learning::queue::{queue, Asked};
use std::collections::{HashMap, HashSet};

/// The time now, as an event has it, and the learner's day.
pub fn now() -> (String, Day) {
    let now = chrono::Local::now();
    let at = stamp(now.timestamp_millis(), now.offset().local_minus_utc() / 60);
    let day = Moment::read(&at).map(day_of).unwrap_or_default();
    (at, day)
}

#[derive(Default)]
pub struct Desk {
    pub loaded: bool,
    /// Something is being got or stored.
    pub busy: bool,
    pub setup: Option<Setup>,
    pub events: Vec<Event>,
    pub library: Library,
    /// Of each page as it was got.
    hashes: HashMap<String, String>,
    /// All sites' lists, once the learner wants to choose.
    pub offers: Option<Vec<Site>>,
    pub cards: Vec<Card>,
    pub states: States,
    /// What went wrong, or what was done.
    pub said: String,
}

impl Desk {
    pub fn chosen(&self) -> &[String] {
        self.setup.as_ref().map_or(&[], |s| &s.chosen)
    }
    pub fn new_per_day(&self) -> usize {
        self.setup.as_ref().map_or(5, |s| s.new_per_day)
    }
    pub fn queue(&self) -> Vec<Asked> {
        queue(&self.cards, &self.states, now().1, self.new_per_day())
    }
    pub fn due_after(&self, card: &Card) -> [Day; 4] {
        due_after(&self.events, &card.id, &now().0, |id| {
            self.library.current(id)
        })
    }
    fn compute(&mut self) {
        self.cards = self.library.cards(self.chosen());
        self.states = states(&self.events, |id| self.library.current(id));
    }
    fn setup(&mut self) -> &mut Setup {
        self.setup.get_or_insert_with(Setup::new)
    }
}

/// The site of [`fetch::SITES`] a collection is of.
fn site_of(collection: &str) -> Option<&'static str> {
    let of = |site: &&&str| {
        let rest = collection.strip_prefix(**site);
        rest.is_some_and(|r| r.starts_with('/'))
    };
    fetch::SITES
        .iter()
        .filter(of)
        .max_by_key(|s| s.len())
        .copied()
}

/// A handle to the desk; every method that stores or gets something runs as one task.
#[derive(Clone, Copy, PartialEq)]
pub struct DeskHandle {
    pub desk: Signal<Desk>,
    pub ws: Workspace,
}

impl DeskHandle {
    fn store(&self) -> Option<StateAccess> {
        self.ws.client_state()
    }
    fn may_fetch(&self) -> Result<(), String> {
        let settings = self.ws.settings.resolved.peek();
        if settings.extensions.has(&manifest(), "network") {
            return Ok(());
        }
        Err(t!(self.ws, L, "review-no-network"))
    }
    /// Runs `work` unless something else is running, and shows what went wrong.
    pub fn run(mut self, work: impl std::future::Future<Output = Result<(), String>> + 'static) {
        if self.desk.peek().busy {
            return;
        }
        {
            let mut desk = self.desk.write();
            desk.busy = true;
            desk.said.clear();
        }
        moonkale_ext_api::crash::spawn_forever(async move {
            let done = work.await;
            let mut desk = self.desk;
            let mut desk = desk.write();
            desk.busy = false;
            if let Err(why) = done {
                desk.said = why;
            }
        });
    }

    /// What this device has, then what the sites have changed.
    pub async fn start(mut self) -> Result<(), String> {
        if let Some(store) = self.store() {
            let kept = keep::load(store).await?;
            let mut desk = self.desk.write();
            desk.setup = kept.setup;
            desk.events = kept.events;
            desk.library.sites = kept.sites;
            for (id, row) in kept.pages {
                desk.hashes.insert(id.clone(), row.hash);
                desk.library.pages.insert(id, row.page);
            }
            if kept.unreadable > 0 {
                desk.said = t!(self.ws, L, "review-unreadable", n = kept.unreadable);
            }
            desk.compute();
        }
        self.desk.write().loaded = true;
        let chosen = self.desk.peek().chosen().to_vec();
        if chosen.is_empty() {
            return Ok(());
        }
        self.get(chosen).await
    }

    /// Gets what the collections need: the lists of their sites, and pages that have changed.
    /// What cannot be had now stays as it was; an error if a page was never there.
    async fn get(mut self, chosen: Vec<String>) -> Result<(), String> {
        self.may_fetch()?;
        let mut library = self.desk.peek().library.clone();
        let mut hashes = self.desk.peek().hashes.clone();
        let mut failed = None;
        let sites: HashSet<_> = chosen.iter().filter_map(|c| site_of(c)).collect();
        library
            .sites
            .retain(|s| sites.contains(s.list.site.as_str()));
        for id in sites {
            let had = library.sites.iter().any(|s| s.list.site == id);
            match fetch::site(id).await {
                Ok(Some(site)) => {
                    library.sites.retain(|s| s.list.site != id);
                    library.sites.push(site);
                }
                Ok(None) if !had => failed = Some(format!("{id}: no items")),
                Err(why) if !had => failed = Some(why),
                _ => {}
            }
        }
        library.sites.sort_by(|a, b| a.list.site.cmp(&b.list.site));
        let mut wanted: Vec<String> = chosen.iter().flat_map(|c| library.pages_of(c)).collect();
        wanted.sort();
        wanted.dedup();
        for id in &wanted {
            let listed = library.site_of(id).and_then(|s| {
                let site = s.list.site.clone();
                let page = s
                    .list
                    .pages
                    .iter()
                    .find(|p| id[site.len() + 1..] == p.page)?;
                Some((site, page.page.clone(), page.hash.clone()))
            });
            // of a page the site no longer has, what was got stays
            let Some((site, page, hash)) = listed else {
                continue;
            };
            if hashes.get(id) == Some(&hash) {
                continue;
            }
            match fetch::page(&site, &page, &hash).await {
                Ok((hash, file)) => {
                    hashes.insert(id.clone(), hash);
                    library.pages.insert(id.clone(), file);
                }
                Err(why) if !library.pages.contains_key(id) => failed = Some(why),
                Err(_) => {}
            }
        }
        if let Some(why) = failed {
            return Err(t!(self.ws, L, "review-download-failed", error = why));
        }
        library.pages.retain(|id, _| wanted.contains(id));
        hashes.retain(|id, _| wanted.contains(id));
        let rows: Vec<_> = library
            .pages
            .iter()
            .map(|(id, page)| {
                let hash = hashes.get(id).cloned().unwrap_or_default();
                let page = page.clone();
                (id.clone(), PageRow { hash, page })
            })
            .collect();
        let kept = rows.iter().map(|(id, row)| (id, row));
        keep::files(self.store(), &library.sites, kept).await?;
        let mut setup = self.desk.peek().setup.clone().unwrap_or_else(Setup::new);
        if setup.chosen != chosen {
            setup.chosen = chosen;
            keep::set_up(self.store(), &setup).await?;
        }
        let mut desk = self.desk.write();
        desk.setup = Some(setup);
        (desk.library, desk.hashes) = (library, hashes);
        desk.compute();
        Ok(())
    }

    /// The collections of all sites.
    pub async fn browse(mut self) -> Result<(), String> {
        self.may_fetch()?;
        let (mut sites, mut failed) = (Vec::new(), None);
        for id in fetch::SITES {
            match fetch::site(id).await {
                Ok(site) => sites.extend(site),
                Err(why) => failed = Some(why),
            }
        }
        match failed {
            Some(why) if sites.is_empty() => {
                Err(t!(self.ws, L, "review-download-failed", error = why))
            }
            _ => {
                self.desk.write().offers = Some(sites);
                Ok(())
            }
        }
    }

    /// Adds a collection, or takes it away; its history stays.
    pub async fn choose(self, collection: String, take: bool) -> Result<(), String> {
        let mut chosen = self.desk.peek().chosen().to_vec();
        chosen.retain(|c| *c != collection);
        if take {
            chosen.push(collection);
        }
        self.get(chosen).await
    }

    pub async fn set_new_per_day(mut self, n: usize) -> Result<(), String> {
        let mut setup = self.desk.peek().setup.clone().unwrap_or_else(Setup::new);
        setup.new_per_day = n.min(1000);
        keep::set_up(self.store(), &setup).await?;
        self.desk.write().setup = Some(setup);
        Ok(())
    }

    /// Stores an event before it counts; gives its id.
    async fn record(
        mut self,
        make: impl FnOnce(String, String, String) -> Event,
    ) -> Result<String, String> {
        if self.desk.peek().setup.is_none() {
            self.desk.write().setup();
            let setup = self.desk.peek().setup.clone().expect("just made");
            keep::set_up(self.store(), &setup).await?;
        }
        let device = self.desk.peek().setup.as_ref().map(|s| s.device.clone());
        let id = uuid::Uuid::new_v4().to_string();
        let event = make(id.clone(), now().0, device.unwrap_or_default());
        keep::add(self.store(), std::slice::from_ref(&event))
            .await
            .map_err(|e| t!(self.ws, L, "review-not-stored", error = e))?;
        let mut desk = self.desk.write();
        desk.events.push(event);
        desk.compute();
        Ok(id)
    }

    pub async fn answer(
        self,
        card: Card,
        answer: Answer,
        hints: usize,
        ms: u64,
    ) -> Result<String, String> {
        self.record(|id, at, device| {
            Event::answered(id, at, device, &card.id, &card.item.hash, answer, hints, ms)
        })
        .await
    }

    pub async fn undo(self, event: String) -> Result<(), String> {
        self.record(|id, at, device| Event::undo(id, at, device, &event))
            .await
            .map(drop)
    }

    pub fn export(&self) -> String {
        write(&self.desk.peek().events)
    }

    pub async fn import(mut self, text: String) -> Result<(), String> {
        let file = read(&text).map_err(|e| t!(self.ws, L, "review-import-failed", error = e))?;
        let united = unite(&self.desk.peek().events, file.events);
        keep::add(self.store(), &united.added).await?;
        let said = t!(
            self.ws,
            L,
            "review-imported",
            added = united.added.len(),
            known = united.known,
            differing = united.differing,
            bad = file.bad.len(),
        );
        let mut desk = self.desk.write();
        desk.events.extend(united.added);
        desk.compute();
        desk.said = said;
        Ok(())
    }
}
