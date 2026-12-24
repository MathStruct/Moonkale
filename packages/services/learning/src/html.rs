//! Published HTML (§4.3), rebuilt from an allow-list before it is shown.
//!
//! It comes from another host and is shown in an app that can write files, so it is not trusted
//! (§4.7). Nothing is copied through: the text is read tag by tag, and only known tags with known
//! attributes of known form are written again, balanced, with every value quoted and every text
//! escaped. No element whose content a browser reads as raw text is ever written, so what a
//! browser makes of the result is what was written. No ids, no handlers, no images (they would
//! tell a host what is read; an image becomes a link), links to `http(s)` only.

use std::collections::HashMap;

/// Written with their attributes. Elements of formulas (KaTeX, MathML) and of drawings are among them.
const TAGS: &[&str] = &[
    "a",
    "abbr",
    "b",
    "blockquote",
    "br",
    "caption",
    "code",
    "dd",
    "del",
    "details",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "i",
    "ins",
    "kbd",
    "li",
    "mark",
    "ol",
    "p",
    "pre",
    "q",
    "s",
    "small",
    "span",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "u",
    "ul",
    "var",
    // drawings
    "circle",
    "ellipse",
    "g",
    "line",
    "path",
    "polygon",
    "polyline",
    "rect",
    "svg",
    "text",
    "tspan",
    // formulas, for screen readers
    "math",
    "annotation",
    "menclose",
    "mfrac",
    "mi",
    "mn",
    "mo",
    "mover",
    "mpadded",
    "mphantom",
    "mroot",
    "mrow",
    "mspace",
    "msqrt",
    "mstyle",
    "msub",
    "msubsup",
    "msup",
    "mtable",
    "mtd",
    "mtext",
    "mtr",
    "munder",
    "munderover",
    "semantics",
];
const VOID: &[&str] = &["br", "hr"];
/// Left out with all that is in them. Of other unknown tags the content stays.
const DROPPED: &[&str] = &[
    "applet",
    "audio",
    "button",
    "canvas",
    "embed",
    "frame",
    "frameset",
    "head",
    "iframe",
    "noembed",
    "noframes",
    "noscript",
    "object",
    "plaintext",
    "script",
    "select",
    "style",
    "template",
    "textarea",
    "title",
    "video",
    "xmp",
];
/// Deeper elements lose their tags.
const MAX_DEPTH: usize = 256;

/// Properties a formula or a line of code sets itself.
const STYLES: &[&str] = &[
    "border-bottom-width",
    "color",
    "height",
    "left",
    "margin-left",
    "margin-right",
    "margin-top",
    "min-width",
    "padding-left",
    "top",
    "vertical-align",
    "width",
    "--shiki-light",
    "--shiki-dark",
];

/// What is asked of a text with gaps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// This gap is marked `mk-gap`; the formulas' text for screen readers is left out, since it
    /// has the answer and no gaps.
    pub gap: Option<u32>,
    /// The answer is shown: the gap is marked `mk-gap-shown` instead, and nothing is left out.
    pub shown: bool,
}

struct Tag<'a> {
    name: String,
    close: bool,
    empty: bool,
    attributes: Vec<(String, &'a str)>,
}

impl<'a> Tag<'a> {
    fn of(&self, name: &str) -> Option<&'a str> {
        let mut all = self.attributes.iter();
        all.find(|(n, _)| n == name).map(|(_, value)| *value)
    }
}

/// A tag at the start of `s`, and its length.
fn read_tag(s: &str) -> Option<(Tag<'_>, usize)> {
    let b = s.as_bytes();
    let mut i = 1;
    let close = b.get(i) == Some(&b'/');
    if close {
        i += 1;
    }
    if !b.get(i)?.is_ascii_alphabetic() {
        return None;
    }
    let ends = |c: u8| c.is_ascii_whitespace() || c == b'/' || c == b'>';
    let from = i;
    while !ends(*b.get(i)?) {
        i += 1;
    }
    let mut tag = Tag {
        name: s[from..i].to_ascii_lowercase(),
        close,
        empty: false,
        attributes: Vec::new(),
    };
    loop {
        match *b.get(i)? {
            b'>' => return Some((tag, i + 1)),
            b'/' => {
                tag.empty = b.get(i + 1) == Some(&b'>');
                i += 1;
            }
            c if c.is_ascii_whitespace() => i += 1,
            _ => {
                let from = i;
                i += 1;
                while !ends(*b.get(i)?) && b[i] != b'=' {
                    i += 1;
                }
                let name = s[from..i].to_ascii_lowercase();
                while b.get(i)?.is_ascii_whitespace() {
                    i += 1;
                }
                let mut value = "";
                if b[i] == b'=' {
                    i += 1;
                    while b.get(i)?.is_ascii_whitespace() {
                        i += 1;
                    }
                    let quote = b[i];
                    if quote == b'"' || quote == b'\'' {
                        let end = i + 1 + s[i + 1..].find(quote as char)?;
                        value = &s[i + 1..end];
                        i = end + 1;
                    } else {
                        let from = i;
                        while !b.get(i)?.is_ascii_whitespace() && b[i] != b'>' {
                            i += 1;
                        }
                        value = &s[from..i];
                    }
                }
                tag.attributes.push((name, value));
            }
        }
    }
}

/// Escapes text; a character reference stays one.
fn escape(text: &str, out: &mut String) {
    for (i, c) in text.char_indices() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '&' => {
                let rest = &text[i + 1..];
                let name = rest
                    .bytes()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == b'#')
                    .count();
                let whole = name > 0 && name <= 32 && rest.as_bytes().get(name) == Some(&b';');
                out.push_str(if whole { "&" } else { "&amp;" });
            }
            '\0' => {}
            c => out.push(c),
        }
    }
}

fn is_word(value: &str, more: &str) -> bool {
    value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || more.contains(c))
}

fn style_of(value: &str) -> String {
    value
        .split(';')
        .filter_map(|p| p.split_once(':'))
        .map(|(name, value)| (name.trim(), value.trim()))
        .filter(|(name, value)| {
            STYLES.contains(name) && value.len() < 40 && is_word(value, ".#%+-")
        })
        .map(|(name, value)| format!("{name}:{value};"))
        .collect()
}

/// Classes newer KaTeX gave the prefix `katex-`. The sites are built with 0.16 and Moonkale has the
/// stylesheet of 0.18; apart from these names the two agree on what is published. Both names are
/// written, so either stylesheet fits.
const RENAMED: &[&str] = &[
    "accent",
    "base",
    "fix",
    "hdashline",
    "hline",
    "inner",
    "newline",
    "overlay",
    "overline",
    "root",
    "rule",
    "sizing",
    "sout",
    "stretchy",
    "strut",
    "tag",
    "thinbox",
    "underline",
    "vbox",
];

/// The value an attribute may have here; `None` leaves the attribute out.
fn attribute(tag: &str, name: &str, value: &str) -> Option<String> {
    let kept = |ok: bool| ok.then(|| value.to_string());
    match name {
        // the app's own names stay its own
        "class" => {
            let own = |c: &&str| !["mk-", "wb-", "cm-"].iter().any(|p| c.starts_with(p));
            let mut names: Vec<String> = Vec::new();
            for class in value
                .split_ascii_whitespace()
                .filter(|c| is_word(c, "-_"))
                .filter(own)
            {
                let newer = RENAMED.contains(&class).then(|| format!("katex-{class}"));
                for name in [Some(class.to_string()), newer].into_iter().flatten() {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
            (!names.is_empty()).then(|| names.join(" "))
        }
        "style" => Some(style_of(value)).filter(|s| !s.is_empty()),
        "href" => {
            let web = value.starts_with("https://") || value.starts_with("http://");
            kept(tag == "a" && web && !value.contains(|c: char| c.is_control()))
        }
        "aria-hidden" | "open" => kept(is_word(value, "")),
        "aria-label" | "title" => kept(value.len() < 1000),
        "lang" | "dir" | "data-language" => kept(is_word(value, "-+#_")),
        "data-gap" | "colspan" | "rowspan" | "start" => {
            kept(value.len() < 7 && value.bytes().all(|c| c.is_ascii_digit()))
        }
        "data-line" => Some(String::new()),
        "encoding" => kept(tag == "annotation" && value == "application/x-tex"),
        "xmlns" => kept(matches!(
            value,
            "http://www.w3.org/2000/svg" | "http://www.w3.org/1998/Math/MathML"
        )),
        "display" | "mathvariant" | "stretchy" | "fence" | "separator" | "accent"
        | "columnalign" | "columnspacing" | "rowspacing" | "scriptlevel" | "displaystyle"
        | "linethickness" | "lspace" | "rspace" | "minsize" | "maxsize" | "notation" => {
            kept(is_word(value, " .-+%"))
        }
        "d"
        | "points"
        | "viewbox"
        | "preserveaspectratio"
        | "width"
        | "height"
        | "x"
        | "y"
        | "dx"
        | "dy"
        | "x1"
        | "x2"
        | "y1"
        | "y2"
        | "cx"
        | "cy"
        | "r"
        | "rx"
        | "ry"
        | "fill"
        | "fill-rule"
        | "fill-opacity"
        | "stroke"
        | "stroke-width"
        | "stroke-linecap"
        | "stroke-linejoin"
        | "stroke-miterlimit"
        | "stroke-dasharray"
        | "stroke-opacity"
        | "opacity"
        | "font-size"
        | "font-family"
        | "font-style"
        | "font-weight"
        | "text-anchor" => kept(is_word(value, " \n\t.,-+%#_")),
        "transform" => kept(is_word(value, " .,-+()") && !value.contains("url")),
        _ => None,
    }
}

/// How a browser writes the names of a drawing's attributes.
fn cased(name: &str) -> &str {
    match name {
        "viewbox" => "viewBox",
        "preserveaspectratio" => "preserveAspectRatio",
        name => name,
    }
}

/// The published text, made anew of what is allowed.
pub fn rebuild(source: &str, asked: Asked) -> String {
    let mut out = String::with_capacity(source.len());
    let mut open: Vec<String> = Vec::new();
    let mut tabs: HashMap<&str, &str> = HashMap::new();
    let mut rest = source;
    while let Some(at) = rest.find('<') {
        escape(&rest[..at], &mut out);
        rest = &rest[at..];
        if rest.starts_with("<!--") {
            rest = rest[4..].find("-->").map_or("", |end| &rest[4 + end + 3..]);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            rest = rest.find('>').map_or("", |end| &rest[end + 1..]);
            continue;
        }
        let Some((tag, length)) = read_tag(rest) else {
            // no tag, or one that never ends: text
            escape("<", &mut out);
            rest = &rest[1..];
            continue;
        };
        rest = &rest[length..];
        let name = tag.name.as_str();
        let hides_answer = asked.gap.is_some() && !asked.shown && name == "math";
        if DROPPED.contains(&name) || hides_answer {
            if !tag.close && !tag.empty {
                // tabs are shown one below the other, each with its name
                if let Some(tab) = tag.of("data-tab").filter(|_| name == "button") {
                    tabs.insert(tab, rest.split('<').next().unwrap_or_default());
                }
                rest = after_end(rest, name);
            }
            continue;
        }
        if name == "img" && !tag.close {
            image(&tag, &open, &mut out);
            continue;
        }
        if !TAGS.contains(&name) {
            continue;
        }
        if tag.close {
            // what was left open within is closed with it; an end without a start is left out
            if let Some(i) = open.iter().rposition(|o| o == name) {
                for name in open.drain(i..).rev() {
                    out.push_str(&format!("</{name}>"));
                }
            }
            continue;
        }
        if open.len() >= MAX_DEPTH {
            continue;
        }
        // a link in a link would end the outer one
        if name == "a" && open.iter().any(|o| o == "a") {
            continue;
        }
        start(&tag, asked, &mut out);
        if VOID.contains(&name) {
            continue;
        }
        if tag.of("role") == Some("tabpanel") {
            if let Some(name) = tag.of("data-tab").and_then(|tab| tabs.get(tab)) {
                out.push_str("<strong class=\"tab-name\">");
                escape(name, &mut out);
                out.push_str("</strong>");
            }
        }
        if tag.empty {
            out.push_str(&format!("</{name}>"));
        } else {
            open.push(tag.name);
        }
    }
    escape(rest, &mut out);
    for name in open.iter().rev() {
        out.push_str(&format!("</{name}>"));
    }
    out
}

fn start(tag: &Tag, asked: Asked, out: &mut String) {
    out.push('<');
    out.push_str(&tag.name);
    let mut write = |name: &str, value: &str| {
        out.push_str(&format!(" {name}=\""));
        escape(value, out);
        out.push('"');
    };
    let mut class = String::new();
    let mut seen: Vec<&str> = Vec::new();
    for (name, value) in &tag.attributes {
        // the first of two counts, as in a browser
        if seen.contains(&name.as_str()) {
            continue;
        }
        seen.push(name);
        let Some(value) = attribute(&tag.name, name, value) else {
            continue;
        };
        if name == "data-gap" && asked.gap.is_some_and(|gap| value.parse() == Ok(gap)) {
            if asked.shown {
                class.push_str(" mk-gap-shown");
            } else {
                class.push_str(" mk-gap");
                write("aria-hidden", "true");
                seen.push("aria-hidden");
            }
        }
        match name.as_str() {
            "class" => class.insert_str(0, &value),
            "data-gap" => write(name, &value),
            name => write(cased(name), &value),
        }
    }
    if !class.is_empty() {
        write("class", class.trim());
    }
    if tag.name == "a" {
        write("rel", "noopener noreferrer");
        write("target", "_blank");
    }
    out.push('>');
}

fn image(tag: &Tag, open: &[String], out: &mut String) {
    let alt = tag
        .of("alt")
        .filter(|a| !a.trim().is_empty())
        .unwrap_or("…");
    let href = tag.of("src").and_then(|src| attribute("a", "href", src));
    match href.filter(|_| !open.iter().any(|o| o == "a")) {
        Some(href) => {
            let link = Tag {
                name: "a".into(),
                close: false,
                empty: false,
                attributes: vec![("href".into(), href.as_str())],
            };
            start(&link, Asked::default(), out);
            escape(alt, out);
            out.push_str("</a>");
        }
        None => escape(alt, out),
    }
}

/// What follows the end tag of `name`; nothing if there is none.
fn after_end<'a>(source: &'a str, name: &str) -> &'a str {
    let mut rest = source;
    while let Some(at) = rest.find("</") {
        rest = &rest[at..];
        let after = rest.get(2..2 + name.len());
        if after.is_some_and(|n| n.eq_ignore_ascii_case(name)) {
            return rest.find('>').map_or("", |end| &rest[end + 1..]);
        }
        rest = &rest[2..];
    }
    ""
}
