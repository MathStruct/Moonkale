use moonkale_learning::dates::{day_of, states};
use moonkale_learning::events::{Answer, Event, Moment};
use moonkale_learning::items::{card_of, read_page, read_site, Library};
use moonkale_learning::queue::{is_changed, open, queue, Why};
use serde_json::json;

const S: &str = "example.org/S";

/// Pages by name with the gaps of their items `a`, `b`, …; `p` is a program, which is left out.
fn library(pages: &[(&str, &[u32])]) -> Library {
    let mut library = Library::default();
    let mut listed = vec![];
    for (page, gaps) in pages {
        let mut items: Vec<_> = gaps
            .iter()
            .zip('a'..)
            .map(|(gaps, id)| json!({"id": id, "kind": "flashcard", "ask": "recall", "title": "t", "front": "f", "gaps": gaps, "hash": "h"}))
            .collect();
        items.push(json!({"id": "p", "kind": "program", "ask": "play", "title": "t", "front": "f", "hash": "h"}));
        let file = json!({"format": 1, "page": page, "title": page, "items": items});
        library.pages.insert(
            format!("{S}/{page}"),
            read_page(page, &file.to_string()).unwrap(),
        );
        listed.push(json!({"page": page, "title": page, "hash": "1", "items": items}));
    }
    let need = |names: &[&str]| {
        names
            .iter()
            .map(|n| json!({"page": n, "title": n}))
            .collect::<Vec<_>>()
    };
    let list = json!({"format": 1, "site": S, "title": "S", "moved": {"Old": "C 2"}, "pages": listed,
        "requires": {"Goal": need(&["Text", "Base"]), "Text": need(&["Step"]), "Step": need(&["Base"]), "Base": need(&["Goal"])}});
    let decks = json!({"format": 1, "decks": [{"id": "example.org/S/decks/d", "title": "D", "items": ["example.org/S/C 10#b", "example.org/S/Old#a", "example.net/X#y"]}]});
    library
        .sites
        .push(read_site(S, &list.to_string(), Some(&decks.to_string())).unwrap());
    library
}
fn ids(library: &Library, chosen: &[&str]) -> Vec<String> {
    let chosen: Vec<_> = chosen.iter().map(|c| format!("{S}/{c}")).collect();
    let cards = library.cards(&chosen);
    cards
        .iter()
        .map(|c| c.id[S.len() + 1..].to_string())
        .collect()
}

#[test]
fn collections_decks_and_moved_pages() {
    let library = library(&[("C 10", &[0, 2]), ("C 2", &[0, 0]), ("None", &[])]);
    let found: Vec<_> = library.sites[0].collections();
    let names: Vec<_> = found.iter().map(|c| (c.title.as_str(), c.count)).collect();
    assert_eq!(names, [("D", 3), ("C 2", 2), ("C 10", 2)]);
    assert_eq!(
        ids(&library, &["decks/d"]),
        ["C 10#b~1", "C 10#b~2", "C 2#a"]
    );
    assert_eq!(
        ids(&library, &["C 2", "decks/d", "Old"]),
        ["C 2#a", "C 2#b", "C 10#b~1", "C 10#b~2"]
    );
    assert_eq!(
        library.current("example.org/S/Old#a~1"),
        "example.org/S/C 2#a~1"
    );
    assert_eq!(
        library.current("example.org/Sx/Old#a"),
        "example.org/Sx/Old#a"
    );
    assert_eq!(
        (card_of("x#a~12"), card_of("x#a~b"), card_of("x#a")),
        ("x#a", "x#a~b", "x#a")
    );
}

#[test]
fn files_that_are_not_what_was_asked_for() {
    let list = json!({"format": 1, "site": "example.net", "title": "", "pages": []}).to_string();
    assert!(read_site(S, &list, None).is_err());
    let newer = json!({"format": 2, "site": S, "title": "", "pages": []}).to_string();
    assert!(read_site(S, &newer, None).unwrap_err().contains('2'));
    assert!(read_page("A", "{").is_err());
}

#[test]
fn what_is_required_comes_first() {
    let library = library(&[
        ("Goal", &[0, 0]),
        ("Apart", &[0]),
        ("Base", &[0]),
        ("Step", &[0]),
    ]);
    let chosen = ["Goal", "Apart", "Base", "Step"];
    assert_eq!(
        ids(&library, &chosen),
        ["Base#a", "Step#a", "Goal#a", "Goal#b", "Apart#a"]
    );
    let goal = format!("{S}/Goal");
    let way: Vec<_> = library
        .way_to(std::slice::from_ref(&goal))
        .into_iter()
        .map(|r| r.title)
        .collect();
    assert_eq!(way, ["Base", "Step", "Text"]);
    let missing = |chosen: &[&str]| -> Vec<String> {
        let chosen: Vec<_> = chosen.iter().map(|c| format!("{S}/{c}")).collect();
        let missing = library.missing_for(&goal, &library.cards(&chosen));
        missing.into_iter().map(|r| r.title).collect()
    };
    // "Text" has nothing to ask
    assert_eq!(missing(&["Goal"]), ["Base", "Step"]);
    assert_eq!(missing(&["Goal", "Base"]), ["Step"]);
}

#[test]
fn the_queue() {
    let library = library(&[("P", &[0, 0, 0, 0, 0, 0, 3])]);
    let cards = library.cards(&[format!("{S}/P")]);
    let answers = [
        ("a", 1, Answer::Again),
        ("b", 2, Answer::UnknownHidden),
        ("c", 2, Answer::Easy),
    ];
    let event = |n: usize, item: &str, day: u32, answer| {
        let at = format!("2026-01-{day:02}T12:00:00Z");
        Event::answered(
            n.to_string(),
            at,
            "d".into(),
            &format!("{S}/P#{item}"),
            "h",
            answer,
            0,
            1,
        )
    };
    let mut events: Vec<_> = answers
        .iter()
        .enumerate()
        .map(|(n, (i, d, a))| event(n, i, *d, *a))
        .collect();
    let jan = |day: u32| day_of(Moment::read(&format!("2026-01-{day:02}T12:00:00Z")).unwrap());
    let ask = |events: &[Event], day: u32, new: usize| -> Vec<(String, Why, bool)> {
        let states = states(events, str::to_string);
        let asked = queue(&cards, &states, jan(day), new).into_iter();
        asked
            .map(|a| {
                (
                    cards[a.card].id[S.len() + 3..].to_string(),
                    a.why,
                    a.put_off,
                )
            })
            .collect()
    };
    let names =
        |asked: Vec<(String, Why, bool)>| asked.into_iter().map(|a| a.0).collect::<Vec<_>>();
    assert_eq!(
        ask(&events, 5, 2)[..3],
        [
            ("a".into(), Why::Due, false),
            ("b".into(), Why::Open, false),
            ("d".into(), Why::New, false)
        ]
    );
    // one gap of a card a day
    assert_eq!(names(ask(&events, 5, 9)), ["a", "b", "d", "e", "f", "g~1"]);
    events.push(event(9, "g~1", 5, Answer::Good));
    assert_eq!(names(ask(&events, 5, 9)), ["a", "b", "d", "e", "f"]);
    // it counts as begun today
    assert_eq!(names(ask(&events, 5, 2)), ["a", "b", "d"]);
    // put off: last today, as before tomorrow
    events.push(event(10, "a", 5, Answer::NotNow));
    events.push(event(11, "d", 5, Answer::NotNow));
    assert_eq!(names(ask(&events, 5, 3)), ["b", "e", "a", "d"]);
    assert_eq!(names(ask(&events, 6, 0))[..2], ["a", "b"]);

    let states = states(&events, str::to_string);
    assert_eq!(
        open(&cards, &states)
            .iter()
            .map(|&i| cards[i].item.id.as_str())
            .collect::<Vec<_>>(),
        ["b"]
    );
    let mut card = cards[2].clone();
    assert!(!is_changed(&card, states.get(&card.id)));
    card.item.hash = "new".into();
    assert!(is_changed(&card, states.get(&card.id)));
}
