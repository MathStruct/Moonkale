use moonkale_learning::html::{rebuild, Asked};

fn plain(s: &str) -> String {
    rebuild(s, Asked::default())
}

#[test]
fn what_sites_publish_stays() {
    for same in [
        "<p>What is a <strong>functor</strong>? &amp; <em>so</em></p>",
        "<ul><li>a</li><li>b<br>c</li></ul>",
        r#"<span class="katex"><span aria-hidden="true" class="katex-html"><span style="height:0.43em;vertical-align:-0.1em;" class="strut katex-strut"></span></span></span>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="400em" height="1.08em" viewBox="0 0 400 1" preserveAspectRatio="xMinYMin slice"><path d="M95,702c-2.7,0 -7.17"></path></svg>"#,
        r#"<math xmlns="http://www.w3.org/1998/Math/MathML"><semantics><mrow><mi>x</mi></mrow><annotation encoding="application/x-tex">x &lt; 1</annotation></semantics></math>"#,
    ] {
        assert_eq!(plain(same), same);
    }
    assert_eq!(
        plain(r#"<a href="https://mathstruct.org/A?a=1&amp;b=2" class="internal alias">A</a>"#),
        r#"<a href="https://mathstruct.org/A?a=1&amp;b=2" class="internal alias" rel="noopener noreferrer" target="_blank">A</a>"#
    );
}

#[test]
fn nothing_runs() {
    for (source, left) in [
        ("a<script>alert(1)</script>b", "ab"),
        ("a<SCRIPT src=x>alert(1)</ScRiPt >b", "ab"),
        ("a<style>@import 'x'</style>b", "ab"),
        ("a<iframe srcdoc='<script>1</script>'></iframe>b", "ab"),
        ("a<script>never closed", "a"),
        ("<p onclick=\"x()\" ONLOAD=y>a</p>", "<p>a</p>"),
        ("<p id=\"location\" name=\"x\">a</p>", "<p>a</p>"),
        (
            "<p style=\"position:fixed;top:0;background:url(//x)\">a</p>",
            "<p style=\"top:0;\">a</p>",
        ),
        ("<p style=\"height:expression(1)\">a</p>", "<p>a</p>"),
        (
            "<p class=\"mk-btn wb-tab ok\">a</p>",
            "<p class=\"ok\">a</p>",
        ),
        (
            "<form action=x><input name=y><button>go</button></form>",
            "",
        ),
        ("<!-- <p> --><!DOCTYPE x><?php ?>a", "a"),
        ("a < b, a <3", "a &lt; b, a &lt;3"),
        (
            "<p title='\"><b x=\"'>a</p>",
            "<p title=\"&quot;&gt;&lt;b x=&quot;\">a</p>",
        ),
        (
            "<annotation-xml encoding=\"text/html\"><p>a</p></annotation-xml>",
            "<p>a</p>",
        ),
        (
            "<svg><use href=\"https://x/y\"></use><image href=\"https://x/z\"/></svg>",
            "<svg></svg>",
        ),
        (
            "<path d=\"M0 0\" fill=\"url(https://x)\"/>",
            "<path d=\"M0 0\"></path>",
        ),
    ] {
        assert_eq!(plain(source), left, "{source}");
    }
    for bad in [
        "javascript:alert(1)",
        "java&#115;cript:x",
        " https://x",
        "file:///etc",
        "data:text/html,x",
        "/x",
    ] {
        let link = plain(&format!("<a href=\"{bad}\">a</a>"));
        assert!(!link.contains("href"), "{link}");
    }
}

#[test]
fn images_become_links_and_ends_are_added() {
    assert_eq!(
        plain(r#"<img src="https://x.org/a.png" alt="A" onerror="x()">"#),
        r#"<a href="https://x.org/a.png" rel="noopener noreferrer" target="_blank">A</a>"#
    );
    assert_eq!(plain("<img src=none>"), "…");
    assert_eq!(plain("<p><b>a</p></i>b"), "<p><b>a</b></p>b");
    assert_eq!(plain("<div>a"), "<div>a</div>");
    assert_eq!(plain("</div></div>a"), "a");
}

#[test]
fn tabs_stand_below_each_other() {
    let text = r#"<div role="tablist"><button data-tab="0">Lean</button><button data-tab="1">C<</button></div><div role="tabpanel" data-tab="0">a</div><div role="tabpanel" data-tab="1">b</div>"#;
    assert_eq!(
        plain(text),
        r#"<div></div><div><strong class="tab-name">Lean</strong>a</div><div><strong class="tab-name">C</strong>b</div>"#
    );
}

#[test]
fn a_gap_is_marked_and_not_read_aloud() {
    let text = r#"<p>A <span class="text-highlight" data-gap="1">b</span> <span data-gap="2">c</span></p><math><mi>b</mi></math>"#;
    let of = |shown| Asked {
        gap: Some(2),
        shown,
    };
    let asked = rebuild(text, of(false));
    assert_eq!(
        asked,
        r#"<p>A <span data-gap="1" class="text-highlight">b</span> <span aria-hidden="true" data-gap="2" class="mk-gap">c</span></p>"#
    );
    let shown = rebuild(text, of(true));
    assert!(shown.contains(r#"<span data-gap="2" class="mk-gap-shown">c</span>"#));
    assert!(shown.ends_with("<math><mi>b</mi></math>"));
}

/// Pieces that parsers disagree about, put together at random: the result is balanced, has only
/// known tags, and is not changed by a second pass.
#[test]
fn whatever_comes_in() {
    const PIECES: [&str; 26] = [
        "<p>",
        "</p>",
        "<svg>",
        "</svg>",
        "<math>",
        "<mtext>",
        "</math>",
        "<script>",
        "</script>",
        "<style>",
        "</style",
        "<!--",
        "-->",
        "<a href=\"https://x\">",
        "</a>",
        "<img src=x onerror=1>",
        "<",
        ">",
        "\"",
        "'",
        "&",
        "&lt;",
        " onload=x ",
        "<p title=\"",
        "/",
        "é",
    ];
    let mut seed = 7_u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _ in 0..20_000 {
        let source: String = (0..next() % 14)
            .map(|_| PIECES[(next() % 26) as usize])
            .collect();
        for asked in [
            Asked::default(),
            Asked {
                gap: Some(1),
                shown: false,
            },
        ] {
            let out = rebuild(&source, asked);
            assert_eq!(rebuild(&out, asked), out, "{source}");
            let mut open = Vec::new();
            for tag in out.split('<').skip(1) {
                let (tag, _) = tag.split_once('>').expect(&source);
                let name = tag.split(' ').next().unwrap();
                match name.strip_prefix('/') {
                    Some(name) => assert_eq!(open.pop(), Some(name), "{source}"),
                    None => {
                        assert!(["p", "svg", "math", "mtext", "a"].contains(&name), "{out}");
                        assert!(!tag.contains(" onload=\"") && !tag.contains(" onerror=\""));
                        open.push(name);
                    }
                }
            }
            assert!(open.is_empty(), "{source}");
        }
    }
}
