//! Methods of built-in operators and functions through the interface (B-123
//! step d).

use sophia_hash::Digest;
use sophia_interface::{Interface, Key, profiles};
use sophia_store::sqlite::Sqlite;
use sophialang_core::samples::builtin;

const TYPES: &str = "struct Meter
    n::Int64
end

# Of two lengths.
method +(a::Meter, b::Meter)::Meter
    match a :: Meter
        Meter(x) => match b :: Meter
            Meter(y) => Meter(x + y)
        end
    end
end

method <(a::Meter, b::Int64)::Bool
    match a :: Meter
        Meter(x) => x < b
    end
end

method length(a::Meter)::Int64
    match a :: Meter
        Meter(x) => x
    end
end
";

const DATA: &str = "data Coin :: Type
    cent :: Int64 --> Coin
end

method -(a::Coin, b::Int64)::Coin
    match a :: Coin
        cent(n) => Coin.cent(n - b)
    end
end
";

fn open() -> (tempfile::TempDir, Interface<Sqlite>) {
    let dir = tempfile::tempdir().unwrap();
    let i = Interface::open(Sqlite::open(dir.path().join("s")).unwrap(), "daniel").unwrap();
    (dir, i)
}

fn methods(i: &Interface<Sqlite>, of: &str) -> Vec<Digest> {
    let mut m = i.store().methods(&builtin(of)).unwrap();
    m.sort();
    m
}

#[test]
fn a_types_text_has_the_methods_of_built_ins() {
    let (_d, i) = open();
    i.create_text(&Key::ns("u"), "Meter", TYPES).unwrap();
    i.create_text(&Key::ns("u"), "Coin", DATA).unwrap();
    for (name, op) in [("u.Meter", "+"), ("u.Coin", "-")] {
        let key = Key::name(name);
        let before = methods(&i, op);
        assert_eq!(before.len(), 1, "{op}");
        for profile in ["julia", "rust"] {
            profiles::set_reader_profile(i.store(), "daniel", "default", profile).unwrap();
            let (text, version) = i.fetch_text(&key).unwrap();
            assert!(!text.contains("#!"), "{text}");
            assert!(text.contains(&format!("method {op}(")), "{text}");
            i.write_text(&key, version, &text).unwrap();
            assert_eq!(methods(&i, op), before, "{profile}: {text}");
        }
        profiles::set_reader_profile(i.store(), "daniel", "default", "julia").unwrap();
    }
    let (text, _) = i.fetch_text(&Key::name("u.Meter")).unwrap();
    assert!(text.contains("# Of two lengths."), "{text}");
    assert!(
        text.contains("method <(") && text.contains("method length("),
        "{text}"
    );

    // The namespace's export has them too, and accepting it changes nothing.
    let file = i.export("u").unwrap();
    assert!(file.text.contains("method +(") && file.text.contains("method -("));
    i.accept_text("u", &file.text, file.token).unwrap();
    assert_eq!(methods(&i, "+").len(), 1);
    assert_eq!(i.export("u").unwrap().text, file.text);
}

#[test]
fn a_text_of_the_type_says_which_methods_there_are() {
    let (_d, i) = open();
    i.create_text(&Key::ns("u"), "Meter", TYPES).unwrap();
    let key = Key::name("u.Meter");
    let plus = methods(&i, "+");
    let (_, version) = i.fetch_text(&key).unwrap();
    // A method alone is added, and keeps the others.
    let times = "struct Meter\n    n::Int64\nend\n";
    let more = "method *(a::Meter, b::Int64)::Meter\n    a\nend\n";
    let (_, w) = i.create_text(&Key::ns("u"), "Meter", more).unwrap();
    assert_eq!(methods(&i, "*").len(), 1);
    assert_eq!(methods(&i, "+"), plus);
    // Another's save is a conflict: the token counts the methods.
    assert!(i.write_text(&key, version, times).is_err());
    assert_ne!(w.version, version);
    // The type alone takes them all away.
    let (_, version) = i.fetch_text(&key).unwrap();
    i.write_text(&key, version, times).unwrap();
    for op in ["+", "*", "<", "length"] {
        assert_eq!(methods(&i, op), Vec::<Digest>::new(), "{op}");
    }
}

#[test]
fn a_namespace_text_removes_what_it_no_longer_has() {
    let (_d, i) = open();
    i.create_text(&Key::ns("u"), "Coin", DATA).unwrap();
    let before = methods(&i, "-");
    let file = i.export("u").unwrap();
    // The type changes: the method moves to the new one.
    let changed = file.text.replace(
        "cent::Int64 --> Coin",
        "cent::Int64 --> Coin\n    none::Coin",
    );
    let changed = changed.replace(
        "cent(n) => Coin.cent(n - b)",
        "cent(n) => Coin.cent(n - b)\n        none() => a",
    );
    i.accept_text("u", &changed, file.token).unwrap();
    let after = methods(&i, "-");
    assert_eq!(after.len(), 1, "{changed}");
    assert_ne!(after, before);
    // And a text without the type has none.
    let file = i.export("u").unwrap();
    i.accept_text("u", "", file.token).unwrap();
    assert!(methods(&i, "-").is_empty());
}

#[test]
fn what_is_refused() {
    let (_d, i) = open();
    i.create_text(&Key::ns("u"), "Meter", "struct Meter\n    n::Int64\nend\n")
        .unwrap();
    for (text, why) in [
        (
            "method +(a::Int64, b::Int64)::Int64\n    a\nend\n",
            "needs a parameter whose type",
        ),
        (
            "method +(a::Meter)::Meter\n    a\nend\n",
            "takes two parameters",
        ),
        (
            "method ==(a::Meter, b::Meter)::Bool\n    true\nend\n",
            "not supported yet",
        ),
        (
            "method !=(a::Meter, b::Meter)::Bool\n    true\nend\n",
            "not supported yet",
        ),
        (
            "method Int64(a::Meter)::Meter\n    a\nend\n",
            "is not a generic function",
        ),
    ] {
        let e = i.create_text(&Key::ns("u"), "Meter", text).unwrap_err();
        let e = format!("{e:?}");
        assert!(e.contains(why), "{text}: {e}");
    }
    for op in ["+", "==", "!="] {
        assert!(methods(&i, op).is_empty(), "{op}");
    }
}
