//! What is kept on this device: the table `learning` of the client-local state store. Without a
//! store everything works and is forgotten at the end.

use moonkale_ext_api::StateAccess;
use moonkale_learning::events::Event;
use moonkale_learning::items::{ItemPage, Site};
use moonkale_state::{decode, encode, tables::LEARNING, Batch, Key, Record};
use serde::{Deserialize, Serialize};

macro_rules! record {
    ($($name:ty),+) => {$(
        impl Record for $name {
            const TABLE: &'static str = LEARNING;
            const VERSION: u32 = 1;
        }
    )+};
}

#[derive(Serialize, Deserialize)]
#[serde(transparent)]
struct EventRow(Event);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    /// A random word in this device's events; it names nothing.
    pub device: String,
    #[serde(default)]
    pub chosen: Vec<String>,
    #[serde(default = "five")]
    pub new_per_day: usize,
}
fn five() -> usize {
    5
}
impl Setup {
    pub fn new() -> Self {
        Self {
            device: uuid::Uuid::new_v4().simple().to_string()[..8].to_string(),
            chosen: Vec::new(),
            new_per_day: five(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct SiteRow(Site);

#[derive(Clone, Serialize, Deserialize)]
pub struct PageRow {
    pub hash: String,
    pub page: ItemPage,
}
record!(EventRow, Setup, SiteRow, PageRow);

/// The browser's storage holds a few megabytes: there the published files stay in memory, and the
/// browser's cache keeps them from being downloaded again.
const KEEPS_FILES: bool = !cfg!(target_arch = "wasm32");

fn key(kind: &str, id: &str) -> Vec<u8> {
    Key::new().str(kind).str(id).into_bytes()
}
fn of_kind(kind: &str) -> Vec<u8> {
    Key::new().str(kind).into_bytes()
}

pub struct Kept {
    pub setup: Option<Setup>,
    pub events: Vec<Event>,
    pub sites: Vec<Site>,
    pub pages: Vec<(String, PageRow)>,
    /// Rows that could not be read; they stay where they are.
    pub unreadable: usize,
}

pub async fn load(store: StateAccess) -> Result<Kept, String> {
    let table = || LEARNING.to_string();
    let setup = match (store.get)(table(), of_kind("setup")).await? {
        Some(row) => Some(decode::<Setup>(&row).map_err(|e| e.to_string())?),
        None => None,
    };
    let mut unreadable = 0;
    let mut events = Vec::new();
    for (_, row) in (store.scan)(table(), of_kind("event")).await? {
        match decode::<EventRow>(&row) {
            Ok(EventRow(event)) => events.push(event),
            Err(_) => unreadable += 1,
        }
    }
    // published files that cannot be read are got again
    let (mut sites, mut pages) = (Vec::new(), Vec::new());
    if KEEPS_FILES {
        let rows = (store.scan)(table(), of_kind("site")).await?;
        sites.extend(
            rows.iter()
                .filter_map(|(_, r)| Some(decode::<SiteRow>(r).ok()?.0)),
        );
        for site in &sites {
            for listed in &site.list.pages {
                let id = format!("{}/{}", site.list.site, listed.page);
                if let Some(row) = (store.get)(table(), key("page", &id)).await? {
                    pages.extend(decode::<PageRow>(&row).ok().map(|row| (id, row)));
                }
            }
        }
    }
    Ok(Kept {
        setup,
        events,
        sites,
        pages,
        unreadable,
    })
}

pub async fn add(store: Option<StateAccess>, events: &[Event]) -> Result<(), String> {
    let Some(store) = store else { return Ok(()) };
    let batch = events.iter().fold(Batch::new(), |batch, event| {
        let row = encode(&EventRow(event.clone()));
        batch.put(LEARNING, key("event", &event.id), row)
    });
    (store.write)(batch).await
}

pub async fn set_up(store: Option<StateAccess>, setup: &Setup) -> Result<(), String> {
    let Some(store) = store else { return Ok(()) };
    (store.write)(Batch::new().put(LEARNING, of_kind("setup"), encode(setup))).await
}

/// Replaces the published files that are kept.
pub async fn files<'a>(
    store: Option<StateAccess>,
    sites: &[Site],
    pages: impl Iterator<Item = (&'a String, &'a PageRow)>,
) -> Result<(), String> {
    let Some(store) = store.filter(|_| KEEPS_FILES) else {
        return Ok(());
    };
    let mut batch = Batch::new();
    for kind in ["site", "page"] {
        for (old, _) in (store.scan)(LEARNING.to_string(), of_kind(kind)).await? {
            batch = batch.delete(LEARNING, old);
        }
    }
    for site in sites {
        let row = encode(&SiteRow(site.clone()));
        batch = batch.put(LEARNING, key("site", &site.list.site), row);
    }
    for (id, row) in pages {
        batch = batch.put(LEARNING, key("page", id), encode(row));
    }
    (store.write)(batch).await
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use futures_executor::block_on;
    use moonkale_learning::events::Answer;
    use moonkale_learning::items::{read_page, read_site};

    #[test]
    fn what_is_kept_comes_back_and_old_files_go() {
        let store =
            moonkale_ext_api::local_state(std::sync::Arc::new(moonkale_state::MemoryStore::new()));
        let site = "mathstruct.org/S";
        let list = r#"{"format":1,"site":"mathstruct.org/S","title":"S","pages":[
            {"page":"A","title":"A","hash":"1","items":[]},{"page":"B/C","title":"C","hash":"2","items":[]}]}"#;
        let site = read_site(site, list, None).unwrap();
        let row = |page: &str| PageRow {
            hash: "1".into(),
            page: read_page(
                page,
                &format!(r#"{{"format":1,"page":"{page}","title":"t","items":[]}}"#),
            )
            .unwrap(),
        };
        let mut event = Event::answered(
            "e1".into(),
            "2026-01-01T12:00:00Z".into(),
            "d".into(),
            "i",
            "h",
            Answer::Good,
            0,
            1,
        );
        event.more.insert("later".into(), 1.into());
        let setup = Setup {
            chosen: vec!["mathstruct.org/S/A".into()],
            ..Setup::new()
        };
        block_on(async {
            assert!(load(store).await.unwrap().setup.is_none());
            add(Some(store), std::slice::from_ref(&event))
                .await
                .unwrap();
            set_up(Some(store), &setup).await.unwrap();
            let both = [
                ("mathstruct.org/S/A".to_string(), row("A")),
                ("mathstruct.org/S/B/C".to_string(), row("B/C")),
            ];
            let of = |rows: &'static [(String, PageRow)]| rows.iter().map(|(id, row)| (id, row));
            let both: &'static [_] = Box::leak(Box::new(both));
            files(Some(store), std::slice::from_ref(&site), of(both))
                .await
                .unwrap();
            let kept = load(store).await.unwrap();
            assert_eq!((kept.setup, kept.events), (Some(setup), vec![event]));
            assert_eq!(
                (kept.sites, kept.pages.len(), kept.unreadable),
                (vec![site.clone()], 2, 0)
            );

            files(Some(store), std::slice::from_ref(&site), of(&both[1..]))
                .await
                .unwrap();
            // an entry of a newer version is counted, not lost
            let newer = Batch::new().put(
                LEARNING,
                key("event", "e2"),
                br#"{"v":9,"data":{}}"#.to_vec(),
            );
            (store.write)(newer).await.unwrap();
            let kept = load(store).await.unwrap();
            assert_eq!(
                (kept.pages.len(), kept.events.len(), kept.unreadable),
                (1, 1, 1)
            );
            assert_eq!(kept.pages[0].0, "mathstruct.org/S/B/C");
        });
    }
}
