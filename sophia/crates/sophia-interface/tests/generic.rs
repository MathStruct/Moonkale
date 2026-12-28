//! `generic` and `method` through the interface (B-123 step b).

use sophia_interface::{Interface, Key, profiles};
use sophia_store::Target;
use sophia_store::sqlite::Sqlite;

const SHAPES: &str = "struct Circle
    r::Float64
end

struct Square
    side::Float64
end

# A surface.
generic area

# Of a circle.
method area(c::Circle)::Float64
    match c :: Circle
        Circle(r) => 3.141592653589793 * r * r
    end
end

method area(s::Square)::Float64
    match s :: Square
        Square(a) => a * a
    end
end
";

fn open() -> (tempfile::TempDir, Interface<Sqlite>) {
    let dir = tempfile::tempdir().unwrap();
    let i = Interface::open(Sqlite::open(dir.path().join("s")).unwrap(), "daniel").unwrap();
    i.create_text(&Key::ns("geo"), "area", SHAPES).unwrap();
    (dir, i)
}

fn entity(i: &Interface<Sqlite>, name: &str) -> sophia_hash::Digest {
    match i.store().resolve(name).unwrap().unwrap().target {
        Target::Nominal(id) => id,
        t => panic!("{name}: {t:?}"),
    }
}

fn methods(i: &Interface<Sqlite>) -> Vec<sophia_hash::Digest> {
    let mut m = i.store().methods(&entity(i, "geo.area")).unwrap();
    m.sort();
    m
}

#[test]
fn a_generic_round_trips_and_is_edited_through_its_name() {
    let (_d, i) = open();
    let key = Key::name("geo.area");
    let before = methods(&i);
    assert_eq!(before.len(), 2);
    for profile in ["julia", "rust"] {
        profiles::set_reader_profile(i.store(), "daniel", "default", profile).unwrap();
        let (text, version) = i.fetch_text(&key).unwrap();
        assert!(!text.contains("#!"), "{text}");
        assert!(
            text.contains("# A surface.") || text.contains("// A surface."),
            "{text}"
        );
        assert!(
            text.contains("# Of a circle.") || text.contains("// Of a circle."),
            "{text}"
        );
        i.write_text(&key, version, &text).unwrap();
        assert_eq!(methods(&i), before, "{profile}: {text}");
    }
    profiles::set_reader_profile(i.store(), "daniel", "default", "julia").unwrap();

    // A method alone is added, or replaces the one of its parameter types.
    let (_, version) = i.fetch_text(&key).unwrap();
    let circle = "method area(c::Circle)::Float64\n    3.0\nend\n";
    i.write_text(&key, version, circle).unwrap();
    let replaced = methods(&i);
    assert_eq!(replaced.len(), 2);
    assert_ne!(replaced, before);
    let int = "method area(n::Int64)::Float64\n    4.0\nend\n";
    i.create_text(&Key::ns("geo"), "area", int).unwrap();
    assert_eq!(methods(&i).len(), 3);

    // The text of the name is the whole method set.
    let (_, version) = i.fetch_text(&key).unwrap();
    i.write_text(&key, version, &format!("generic area\n\n{int}"))
        .unwrap();
    assert_eq!(methods(&i).len(), 1);
    // A call names the generic function.
    let call = "const one::Float64 = area(1)\n";
    let (_, w) = i.create_text(&Key::ns("geo"), "one", call).unwrap();
    assert!(w.warnings.is_empty(), "{:?}", w.warnings);
    let (text, _) = i.fetch_text(&Key::name("geo.one")).unwrap();
    assert!(text.contains("area(1)"), "{text}");
}

#[test]
fn what_is_no_method_is_refused() {
    let (_d, i) = open();
    let e = |text: &str| {
        i.create_text(&Key::ns("geo"), "area", text)
            .unwrap_err()
            .to_string()
    };
    let twice =
        "method area(n::Int64)::Int64\n    1\nend\nmethod area(m::Int64)::Int64\n    2\nend\n";
    assert!(e(twice).contains("two methods"), "{}", e(twice));
    assert!(
        i.create_text(
            &Key::ns("geo"),
            "f",
            "method nothing(n::Int64)::Int64\n    n\nend\n"
        )
        .is_err()
    );
    assert!(
        i.create_text(
            &Key::ns("geo"),
            "f",
            "method Circle(n::Int64)::Int64\n    n\nend\n"
        )
        .is_err()
    );
    assert_eq!(methods(&i).len(), 2);
}

#[test]
fn a_namespace_file_lists_the_methods_and_proposes_nothing_unchanged() {
    let (_d, i) = open();
    let e = i.export("geo").unwrap();
    assert!(e.left_out.is_empty(), "{:?}", e.left_out);
    assert!(
        e.text.contains("generic area") && e.text.contains("method area(c::Circle)"),
        "{}",
        e.text
    );
    let p = i.propose_text("geo", &e.text, e.token).unwrap();
    assert!(p.changes_nothing(), "{p:?}");
    let less = e
        .text
        .split("\nmethod area(s::Square)")
        .next()
        .unwrap()
        .to_string();
    let p = i.propose_text("geo", &less, e.token).unwrap();
    assert!(!p.changes_nothing(), "{p:?}");
    i.accept_text("geo", &less, e.token).unwrap();
    assert_eq!(methods(&i).len(), 1, "{less}");
}

/// A method that calls its own generic function refers to the entity, so it
/// is in no recursive group; a method may be of another namespace's generic.
#[test]
fn recursion_and_another_namespace() {
    let (_d, i) = open();
    let n = "method area(n::Int64)::Int64\n    area(n - 1)\nend\n";
    i.create_text(&Key::ns("geo"), "area", n).unwrap();
    let other = "struct Line\n    l::Float64\nend\n\nmethod geo.area(x::Line)::Float64\n    geo.area(x)\nend\n";
    let e = i.create_text(&Key::ns("other"), "Line", other);
    assert!(e.is_ok(), "{e:?}");
    assert_eq!(methods(&i).len(), 4);
    let before = methods(&i);
    let key = Key::name("geo.area");
    let (text, version) = i.fetch_text(&key).unwrap();
    assert!(!text.contains("#!"), "{text}");
    i.write_text(&key, version, &text).unwrap();
    assert_eq!(methods(&i), before, "{text}");
}

/// A function written directly under a method's parameters would be one more
/// parameter (Generic Functions and Structs §3); behind a `let` it is a
/// result.
#[test]
fn a_method_that_returns_a_function() {
    let (_d, i) = open();
    let n = "method adder(n::Int64)::(Int64 --> Int64)\n    y -> n + y\nend\n";
    let text = format!("generic adder\n\n{n}");
    let e = i.create_text(&Key::ns("geo"), "adder", &text).unwrap_err();
    assert!(
        format!("{e:?}").contains("`y` as one more parameter"),
        "{e:?}"
    );
    let bound = "method adder(n::Int64)::(Int64 --> Int64)\n    let f = y -> n + y\n        f\n    end\nend\n";
    let text = format!("generic adder\n\n{bound}");
    let e = i.create_text(&Key::ns("geo"), "adder", &text);
    assert!(e.is_ok(), "{e:?}");
    let key = Key::name("geo.adder");
    let (saved, version) = i.fetch_text(&key).unwrap();
    assert!(!saved.contains("#!"), "{saved}");
    let before = methods(&i);
    i.write_text(&key, version, &saved).unwrap();
    assert_eq!(methods(&i), before, "{saved}");
}

/// Two methods that some call fits equally well are refused, until one that
/// is more specific than both settles it (§5.4).
#[test]
fn an_ambiguous_save_is_refused() {
    let (_d, i) = open();
    let text = "generic pair\n\nmethod pair(a::Any, b::Int64)::Int64\n    b\nend\n";
    i.create_text(&Key::ns("geo"), "pair", text).unwrap();
    let other = "method pair(a::Int64, b::Any)::Int64\n    a\nend\n";
    let e = i.create_text(&Key::ns("geo"), "pair", other).unwrap_err();
    assert!(
        format!("{e:?}").contains("neither is more specific"),
        "{e:?}"
    );
    let meet = "method pair(a::Int64, b::Int64)::Int64\n    a\nend\n";
    let e = i.create_text(&Key::ns("geo"), "pair", &format!("{other}\n{meet}"));
    assert!(e.is_ok(), "{e:?}");
    // Taking the settling method away again is refused too.
    let key = Key::name("geo.pair");
    let (saved, version) = i.fetch_text(&key).unwrap();
    let without: Vec<&str> = saved
        .split("\n\n")
        .filter(|part| !part.contains("a::Int64, b::Int64"))
        .collect();
    let e = i.write_text(&key, version, &without.join("\n\n"));
    assert!(
        format!("{e:?}").contains("neither is more specific"),
        "{e:?}"
    );
}

/// A method that no call could choose is refused on a save and in a
/// proposal, as `sophia build` refuses it (SP-016).
#[test]
fn a_signature_a_run_cannot_see_is_refused() {
    let (_d, i) = open();
    let text = "generic apply\n\nmethod apply(f::(Int64 --> Int64))::Int64\n    f(1)\nend\n";
    let e = i.create_text(&Key::ns("geo"), "apply", text).unwrap_err();
    assert!(format!("{e:?}").contains("a function type"), "{e:?}");
    let proposal = i.propose_text("geo", text, 0);
    assert!(
        format!("{proposal:?}").contains("a function type"),
        "{proposal:?}"
    );
}

/// The check knows the types the same text declares.
#[test]
fn a_save_is_checked_with_its_own_structs() {
    let (_d, i) = open();
    let text = "struct Point\n    x::Float64\nend\n\ngeneric near\n\n\
                method near(a::Point, b::Any)::Int64\n    1\nend\n\n\
                method near(a::Any, b::Point)::Int64\n    2\nend\n";
    let e = i.create_text(&Key::ns("geo"), "Point", text).unwrap_err();
    assert!(
        format!("{e:?}").contains("neither is more specific"),
        "{e:?}"
    );
}

/// Whether a type keeps its argument is read from the types the same save
/// declares (SP-016).
#[test]
fn kept_type_arguments_of_new_types_count() {
    let (_d, i) = open();
    let method = "generic size\n\nmethod size(xs::List(Int64))::Int64\n    0\nend\n";
    let list = |a: &str| format!("data List :: Type --> Type\n    nil :: {a} --> List(A)\nend\n\n");
    let text = format!("{}{method}", list("{A::Type}"));
    let e = i.create_text(&Key::ns("geo"), "List", &text).unwrap_err();
    assert!(
        format!("{e:?}").contains("(`geo.List` keeps it when"),
        "{e:?}"
    );
    let text = format!("{}{method}", list("(A::Type)"));
    let e = i.create_text(&Key::ns("geo"), "List", &text);
    assert!(e.is_ok(), "{e:?}");
}

/// A vector's text is read back as written, in both profiles, and saving it
/// again changes no id.
#[test]
fn a_method_with_vectors_round_trips() {
    let (_d, i) = open();
    let n = "function first(v::Vector(Float64), i::std.index.Index)::Float64
    v[i] + Float64[1.0, 2.0][i] + [3.0][i]
end
";
    i.create_text(&Key::ns("geo"), "first", n).unwrap();
    let key = Key::name("geo.first");
    let id = entity_digest(&i, "geo.first");
    for profile in ["julia", "rust"] {
        profiles::set_reader_profile(i.store(), "daniel", "default", profile).unwrap();
        let (text, version) = i.fetch_text(&key).unwrap();
        assert!(!text.contains("#!") && !text.contains("getindex"), "{text}");
        assert!(text.contains("[3.0]["), "{text}");
        i.write_text(&key, version, &text).unwrap();
        assert_eq!(entity_digest(&i, "geo.first"), id, "{profile}: {text}");
    }
}

/// The same for a matrix, whose positions each profile counts its own way.
#[test]
fn a_method_with_matrices_round_trips() {
    let (_d, i) = open();
    let library = "data Index :: Type\n    offset :: Int64 --> Index\nend\n";
    i.create_text(&Key::ns("std.index"), "Index", library)
        .unwrap();
    let n = "function corner(m::Matrix(Float64), i::std.index.Index)::Float64
    m[i, i] + reshape([1.0, 2.0], size(m, 1), 1)[@index(2), @index(1)]
end
";
    i.create_text(&Key::ns("geo"), "corner", n).unwrap();
    let key = Key::name("geo.corner");
    let id = entity_digest(&i, "geo.corner");
    for (profile, at) in [
        ("julia", "[@index(2), @index(1)]"),
        ("rust", "[@index(1), @index(0)]"),
    ] {
        profiles::set_reader_profile(i.store(), "daniel", "default", profile).unwrap();
        let (text, version) = i.fetch_text(&key).unwrap();
        assert!(!text.contains("#!") && !text.contains("getindex"), "{text}");
        assert!(text.contains(at) && text.contains("m[i, i]"), "{text}");
        assert!(text.contains("Matrix(Float64)"), "{text}");
        i.write_text(&key, version, &text).unwrap();
        assert_eq!(entity_digest(&i, "geo.corner"), id, "{profile}: {text}");
    }
}

fn entity_digest(i: &Interface<Sqlite>, name: &str) -> sophia_hash::Digest {
    i.store().resolve(name).unwrap().unwrap().target.digest()
}

/// A save refuses a `getindex` that the built-in one would always win over.
#[test]
fn a_save_refuses_a_getindex_that_would_never_be_reached() {
    let (_d, i) = open();
    let text = "struct M\n    a::Int64\nend\n\n\
                method getindex(t::Type, m::M)::Int64\n    1\nend\n";
    let e = i.create_text(&Key::ns("geo"), "M", text).unwrap_err();
    assert!(format!("{e:?}").contains("would never be reached"), "{e:?}");
    let ok = text.replace("t::Type, m::M", "m::M, t::Type");
    let e = i.create_text(&Key::ns("geo"), "M", &ok);
    assert!(e.is_ok(), "{e:?}");
}
