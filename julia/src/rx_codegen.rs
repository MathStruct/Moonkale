//! RxInfer codegen (Moonkale ADR-0022 stage B): a factor graph becomes an
//! `@model` plus an `infer` call that prints every latent posterior.
//!
//! - Each factor is one `~` statement: `out ~ Kind(channels…)`, a wired
//!   channel naming its variable and an unwired one its constant.
//! - Observed variables (those with data) are the model's arguments and
//!   the `data` of the run. A data vector is i.i.d.: its factor's
//!   statement runs `for i in eachindex(y)` over `y[i]`.
//! - Statements follow the graph: a factor comes after the factors that
//!   generate its inputs. A loop through the factors is refused (loopy
//!   models need a schedule, which isn't generated yet).
//! - Inference is exact message passing. Only when a factor has two or
//!   more latent inputs (an unknown mean *and* precision) is the
//!   posterior not conjugate, and the run becomes mean-field variational:
//!   `MeanField()`, an initial marginal per latent variable, 30
//!   iterations, the last posterior printed.
//!
//! - A plate (Moonkale ADR-0032) is a loop: its variables are indexed
//!   (`z[i]`), its factors run `for i in eachindex(y)` (sized by its
//!   observed data) or `for i in 1:N` (its stated size). Nested plates
//!   are not generated yet.
//!
//! Anything this cannot generate is an error naming the block, never a
//! silently wrong file.

use crate::julia_lines::sender;
use moonkale_ext_api::flow::{
    plates_of, Block, Flow, FlowLibrary, Generated, Plate, Role, Wire, BOUNDARY,
};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn param<'a>(b: &'a Block, name: &str, default: &'a str) -> &'a str {
    b.params.get(name).map(|s| s.as_str()).unwrap_or(default)
}

/// A Julia float literal: finite, and always with a decimal point
/// (`2` → `2.0`), so a constant never turns a distribution integer.
pub(crate) fn float_lit(v: &str) -> Option<String> {
    let v = v.trim();
    v.parse::<f64>().ok().filter(|f| f.is_finite())?;
    // Keep the digits as typed: going through f64 would round integers
    // beyond 2^53 (J-BUG-03, Gemini's review 2026-11-07).
    Some(if v.contains(['.', 'e', 'E']) {
        v.to_string()
    } else {
        format!("{v}.0")
    })
}

/// A Julia identifier a user can type: a letter or `_`, then letters,
/// digits or `_` (Unicode letters included — `θ`, `μ`).
pub(crate) fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|f| f.is_alphabetic() || f == '_')
        && c.all(|ch| ch.is_alphanumeric() || ch == '_')
        // All underscores is write-only in Julia: `y[_]` cannot read it.
        && !s.chars().all(|ch| ch == '_')
        && !matches!(
            s,
            // Julia's reserved words, and the generated file's own names.
            "end"
                | "else"
                | "elseif"
                | "while"
                | "return"
                | "true"
                | "false"
                | "try"
                | "catch"
                | "finally"
                | "do"
                | "struct"
                | "mutable"
                | "abstract"
                | "primitive"
                | "type"
                | "module"
                | "baremodule"
                | "import"
                | "using"
                | "export"
                | "const"
                | "global"
                | "local"
                | "break"
                | "continue"
                | "quote"
                | "macro"
                | "for"
                | "if"
                | "in"
                | "function"
                | "begin"
                | "let"
                | "data"
                | "model"
                | "result"
        )
}

/// One factor kind: its Julia call and parameter channels in order;
/// `keywords` writes `name = value` (RxInfer's `Normal`/`Gamma` need it).
struct Dist {
    call: &'static str,
    channels: &'static [&'static str],
    keywords: bool,
    /// The initial marginal when the run is mean-field (`None`: a variable
    /// this factor generates cannot be initialised — refuse).
    init: Option<&'static str>,
    /// The data must be integers (a count).
    integer: bool,
}

fn dist(kind: &str) -> Option<Dist> {
    Some(match kind {
        "beta" => Dist {
            call: "Beta",
            channels: &["a", "b"],
            keywords: false,
            init: Some("Beta(1.0, 1.0)"),
            integer: false,
        },
        "bernoulli" => Dist {
            call: "Bernoulli",
            channels: &["p"],
            keywords: false,
            init: Some("Bernoulli(0.5)"),
            integer: false,
        },
        "normal" => Dist {
            call: "Normal",
            channels: &["mean", "variance"],
            keywords: true,
            init: Some("vague(NormalMeanVariance)"),
            integer: false,
        },
        "normal_precision" => Dist {
            call: "Normal",
            channels: &["mean", "precision"],
            keywords: true,
            init: Some("vague(NormalMeanVariance)"),
            integer: false,
        },
        "gamma" => Dist {
            call: "Gamma",
            channels: &["shape", "rate"],
            keywords: true,
            init: Some("vague(GammaShapeRate)"),
            integer: false,
        },
        "poisson" => Dist {
            call: "Poisson",
            channels: &["rate"],
            keywords: false,
            init: None,
            integer: true,
        },
        _ => return None,
    })
}

/// A block's plates after flattening, innermost first: `(flat id, plate)`.
type Chain<'a> = Vec<(String, &'a Plate)>;

/// A variable as the generator sees it.
struct Var {
    /// Its block's id after flattening (`sub/x` inside a subsystem).
    id: String,
    name: String,
    /// The data, already Julia literals; empty = latent.
    data: Vec<String>,
    /// Its plate's flat id (one level: nested plates are refused).
    plate: Option<String>,
}

impl Var {
    fn observed(&self) -> bool {
        !self.data.is_empty()
    }
    /// A vector in Julia: in a plate, or several data values (the
    /// implicit i.i.d. vector of an unplated variable).
    fn vector(&self) -> bool {
        self.plate.is_some() || self.data.len() > 1
    }
}

/// One end of a wire, after flattening: a variable is one node whatever
/// its pin; a factor's channel and a subsystem instance's pin are each
/// their own.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum End {
    Var(String),
    Channel(String, String),
    Pin(String, String),
}

/// The factor graph with every subsystem inlined (ADR-0022 stage C,
/// flattened like ADR-0021 §6): blocks in flow order (an instance's
/// content where its block stands), wires with flat ids, and the
/// subsystem pins seen from each side.
#[derive(Default)]
struct Flat<'a> {
    /// `(flat id, block, name prefix, plates)` of every variable and factor.
    blocks: Vec<(String, &'a Block, String, Chain<'a>)>,
    /// Every scope's wires as flat ends.
    wires: Vec<(End, End)>,
    /// Instance flat id → its subsystem's declared pins.
    pins: BTreeMap<String, Vec<String>>,
    /// Pin ends wired from the parent's side (the rest come from inside).
    outer: Vec<End>,
}

/// A name part that is a Julia identifier: lowercase ASCII letters,
/// digits and `_` (never leading with a digit).
fn sanitize(name: &str) -> String {
    let s: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    match s.chars().next() {
        None => "subsystem".into(),
        Some(c) if c.is_ascii_digit() => format!("s{s}"),
        Some(_) => s,
    }
}

/// Inline one scope (the root's, or an instance's) into `out`. `host`
/// is the instance block's flat id, where the scope's boundary ends land.
#[allow(clippy::too_many_arguments)]
fn expand<'a>(
    flow: &'a Flow,
    blocks: &'a [Block],
    wires: &'a [Wire],
    plates: &'a [Plate],
    outer: &Chain<'a>,
    host: &str,
    id_prefix: &str,
    name_prefix: &str,
    counters: &mut BTreeMap<String, usize>,
    lib: &FlowLibrary,
    out: &mut Flat<'a>,
    depth: usize,
) -> Result<(), String> {
    let prefix = format!("{}/", lib.id);
    // `validate` refuses a subflow that contains itself; this bounds the
    // longer cycles too, so a hand-edited file cannot recurse away.
    if depth > 16 {
        return Err(format!("{host} nests subsystems too deep (a cycle?)"));
    }
    let mut kinds: BTreeMap<&str, End> = BTreeMap::new();
    // A block's pins, so a wire to a port it lacks is an error, never
    // silently dropped (review 2026-11-18, V2).
    let mut pins_of: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for b in blocks {
        let flat = format!("{id_prefix}{}", b.id);
        // Its own plates (flat ids carry the instance), then the host's.
        let mut chain: Chain<'a> = plates_of(plates, b)
            .into_iter()
            .map(|p| (format!("{id_prefix}{}", p.id), p))
            .collect();
        chain.extend(outer.iter().cloned());
        if let Some(sub_id) = &b.subflow {
            let sub = flow.subflow(sub_id).ok_or_else(|| {
                format!(
                    "{} references the subflow {sub_id}, which this document does not hold",
                    b.id
                )
            })?;
            if sub.role == Some(Role::Variable) {
                return Err(format!(
                    "subflow {sub_id} has the role variable — a subsystem is a factor"
                ));
            }
            if !sub.inputs.is_empty() || !sub.outputs.is_empty() {
                return Err(format!(
                    "subflow {sub_id} declares directed ports — a factor's boundary is its pins (channels)"
                ));
            }
            // Numbered per subsystem name, so `noisy_1` is unique
            // document-wide and two instances never share a variable.
            let base = sanitize(&sub.name);
            let n = counters.entry(base.clone()).or_insert(0);
            *n += 1;
            let instance = format!("{base}_{n}");
            out.pins.insert(
                flat.clone(),
                sub.connections.iter().map(|p| p.name.clone()).collect(),
            );
            kinds.insert(&b.id, End::Pin(flat.clone(), String::new()));
            expand(
                flow,
                &sub.blocks,
                &sub.wires,
                &sub.plates,
                &chain,
                &flat,
                &format!("{flat}/"),
                &format!("{name_prefix}{instance}_"),
                counters,
                lib,
                out,
                depth + 1,
            )?;
        } else {
            let Some(k) = b.kind.strip_prefix(&prefix) else {
                return Err(format!(
                    "{} is not an RxInfer block — one library per flow for now",
                    b.kind
                ));
            };
            if let Some(kind) = lib.block(k) {
                pins_of.insert(
                    &b.id,
                    kind.connections.iter().map(|p| p.name.as_str()).collect(),
                );
            }
            kinds.insert(
                &b.id,
                if k == "variable" {
                    End::Var(flat.clone())
                } else {
                    End::Channel(flat.clone(), String::new())
                },
            );
            out.blocks.push((flat, b, name_prefix.to_string(), chain));
        }
    }
    let end = |id: &str, port: &str| -> Result<(End, bool), String> {
        if let Some(pin) = id.strip_prefix(BOUNDARY) {
            if host.is_empty() {
                return Err(format!(
                    "boundary pin {pin} outside a subsystem — the root has no boundary"
                ));
            }
            if !out
                .pins
                .get(host)
                .is_some_and(|p| p.iter().any(|p| p == pin))
            {
                return Err(format!(
                    "boundary pin {pin} of {host} is not a declared pin"
                ));
            }
            return Ok((End::Pin(host.to_string(), pin.to_string()), false));
        }
        if let Some(pins) = pins_of.get(id) {
            if !pins.contains(&port) {
                return Err(format!(
                    "{id} has no pin {port} — the wire cannot be generated"
                ));
            }
        }
        match kinds.get(id) {
            Some(End::Var(v)) => Ok((End::Var(v.clone()), false)),
            Some(End::Channel(f, _)) => Ok((End::Channel(f.clone(), port.to_string()), false)),
            Some(End::Pin(h, _)) => {
                if !out.pins.get(h).is_some_and(|p| p.iter().any(|p| p == port)) {
                    return Err(format!("{port} is not a declared pin of {h}"));
                }
                Ok((End::Pin(h.clone(), port.to_string()), true))
            }
            None => Err(format!("a wire names {id}, which this scope does not hold")),
        }
    };
    for w in wires {
        let (a, a_outer) = end(&w.from_block, &w.from_port)?;
        let (b, b_outer) = end(&w.to_block, &w.to_port)?;
        if a_outer {
            out.outer.push(a.clone());
        }
        if b_outer {
            out.outer.push(b.clone());
        }
        out.wires.push((a, b));
    }
    Ok(())
}

/// Union-find over flat ends: a variable, the channels wired to it and
/// the subsystem pins between them are one class.
#[derive(Default)]
struct Classes {
    parent: BTreeMap<End, End>,
}

impl Classes {
    fn find(&mut self, x: &End) -> End {
        let p = self.parent.get(x).cloned().unwrap_or_else(|| x.clone());
        if &p == x {
            return p;
        }
        let root = self.find(&p);
        self.parent.insert(x.clone(), root.clone());
        root
    }
    fn union(&mut self, a: &End, b: &End) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.parent.insert(ra, rb);
        }
    }
}

/// How a RxInfer posterior is written.
const RXINFER_VALUES: &str = r#"moonkale_fields(q, at = "") = "\"mean$at\":" * moonkale_number(mean(q)) * ",\"var$at\":" * moonkale_number(var(q))
moonkale_posterior(q) = "{" * moonkale_fields(q) * "}"
moonkale_posterior(qs::AbstractVector) = "{" * join((moonkale_fields(q, "[$i]") for (i, q) in enumerate(qs)), ",") * "}"

"#;

/// A block id that can stand in a Julia and a JSON string as it is. A
/// flow file is data: an id with a quote or a `$` in it is left out
/// rather than written into the program. A `/` is no part of an id: it
/// joins the ids of a path into a subsystem ([`plain_path`]).
pub(crate) fn plain_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// A block id, or the path of one inside subsystems (`sub_1/x`), which
/// ADR-0035 takes as a key of `nodes`.
fn plain_path(path: &str) -> bool {
    path.split('/').all(plain_id)
}

/// The RxInfer the generated code was tried with. It needs 6 or later:
/// its callbacks take one event, and the free energy has an event.
const TESTED: &str = "6.4.0";

/// What tells Moonkale each iteration as it happens: RxInfer's callbacks
/// keep the newest posterior of every variable and the free energy, and
/// after each iteration send one `step` with those of the latent
/// variables on their blocks. An exact run has one iteration.
///
/// The step is written inside `infer`, so an error there would end the
/// inference: each value is written in `moonkale_try`, which leaves it
/// out, says so once per value, and lets only an interrupt through.
fn report(latent: &[&Stmt]) -> String {
    let mut text = String::from(
        r#"# RxInfer calls these while it runs: the newest values are kept, and after
# each iteration they go to Moonkale as one step.
moonkale_marginals = Dict{Symbol,Any}()
moonkale_energy = Ref{Any}(nothing)
# Showing a value never stops the model: one that cannot be written is left out.
function moonkale_try(write, name)
    try
        write()
    catch err
        err isa InterruptException && rethrow()
        @warn "Moonkale cannot show $name" exception = err maxlog = 1 _id = Symbol(:moonkale_, name)
    end
end
function moonkale_step(n)
    nodes = String[]
"#,
    );
    for s in latent.iter().filter(|s| plain_path(&s.out.id)) {
        text.push_str(&format!(
            "    moonkale_try(:{name}) do\n        haskey(moonkale_marginals, :{name}) && push!(nodes, \"\\\"{id}\\\":\" * moonkale_posterior(moonkale_marginals[:{name}]))\n    end\n",
            id = s.out.id,
            name = s.out.name
        ));
    }
    text.push_str(
        r#"    scalars = ""
    moonkale_try(:free_energy) do
        isnothing(moonkale_energy[]) || (scalars = ",\"scalars\":{\"free_energy\":" * moonkale_number(moonkale_energy[]) * "}")
    end
    moonkale_send("step", ",\"n\":$n" * scalars * ",\"nodes\":{" * join(nodes, ",") * "}")
end
moonkale_callbacks = (
    on_marginal_update = event -> (moonkale_marginals[event.variable_name] = event.update),
    on_free_energy_update = event -> (moonkale_energy[] = event.value),
    after_iteration = event -> moonkale_step(event.iteration),
)

"#,
    );
    text
}

/// One factor's `~` statement and what it depends on.
struct Stmt<'a> {
    out: &'a Var,
    line: String,
    inputs: Vec<&'a Var>,
    id: &'a str,
    dist: &'a Dist,
    plate: Option<String>,
}

pub fn generate(flow: &Flow, lib: &FlowLibrary) -> Result<Generated, String> {
    let prefix = format!("{}/", lib.id);
    let kind_of = |b: &Block| b.kind.strip_prefix(&prefix).map(str::to_string);

    // Every subsystem inlined: its variables carry its instance's prefix,
    // its boundary pins continue the parent's wires (ADR-0022 stage C).
    let mut flat = Flat::default();
    expand(
        flow,
        &flow.blocks,
        &flow.wires,
        &flow.plates,
        &Vec::new(),
        "",
        "",
        "",
        &mut BTreeMap::new(),
        lib,
        &mut flat,
        0,
    )?;
    // A subsystem pin wired inside continues the variable wired to it
    // outside; with none there, nothing outside defines it (review
    // 2026-11-18, V1: an inner variable must not stand in for it).
    for (a, b) in &flat.wires {
        for e in [a, b] {
            if let End::Pin(h, p) = e {
                if !flat.outer.contains(e) {
                    return Err(format!(
                        "pin {p} of {h} is wired inside but not to a variable outside — a subsystem pin continues the variable wired to it"
                    ));
                }
            }
        }
    }

    // The variables: named, unique, their data parsed.
    let mut vars: BTreeMap<String, Var> = BTreeMap::new();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut factors: Vec<(&str, &Block, Dist, Option<String>)> = Vec::new();
    // Flat plate id → (its plate, the variables and factors in it).
    let mut plates: BTreeMap<String, &Plate> = BTreeMap::new();
    for (id, b, name_prefix, chain) in &flat.blocks {
        let k = kind_of(b).unwrap_or_default();
        if chain.len() > 1 {
            return Err(format!(
                "{id} is in nested plates ({}) — nested plates are not generated yet",
                chain
                    .iter()
                    .map(|(_, p)| p.index.as_str())
                    .collect::<Vec<_>>()
                    .join(" × ")
            ));
        }
        let plate = chain.first().map(|(fid, p)| {
            plates.insert(fid.clone(), p);
            fid.clone()
        });
        if k == "variable" {
            let short = param(b, "name", "x").trim().to_string();
            if !is_ident(&short) || short.starts_with("moonkale_") {
                return Err(format!("{id}: {short:?} is not a Julia variable name"));
            }
            let name = format!("{name_prefix}{short}");
            if !taken.insert(name.clone()) {
                return Err(format!("two variables are named {name}"));
            }
            let raw = param(b, "data", "");
            let data = raw
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| float_lit(s).ok_or(format!("{name}: data value {s:?} is not a number")))
                .collect::<Result<Vec<_>, _>>()?;
            vars.insert(
                id.clone(),
                Var {
                    id: id.clone(),
                    name,
                    data,
                    plate,
                },
            );
        } else if let Some(d) = dist(&k) {
            factors.push((id, b, d, plate));
        } else {
            return Err(format!("unknown kind {}", b.kind));
        }
    }

    // A channel attaches to one variable — a factor's, and a subsystem's
    // seen from outside (either drag order: a pin wire's ends are just
    // its two ends).
    let mut on: BTreeMap<&End, usize> = BTreeMap::new();
    for e in flat
        .wires
        .iter()
        .flat_map(|(a, b)| [a, b])
        .filter(|e| matches!(e, End::Channel(..)))
        .chain(&flat.outer)
    {
        *on.entry(e).or_insert(0) += 1;
    }
    for (e, n) in &on {
        if *n > 1 {
            let (End::Channel(f, ch) | End::Pin(f, ch)) = e else {
                continue;
            };
            return Err(format!(
                "channel {ch} of {f} carries two wires — a channel attaches to one variable"
            ));
        }
    }
    let mut classes = Classes::default();
    for (a, b) in &flat.wires {
        classes.union(a, b);
    }
    // Each class holds at most one variable: a subsystem pin continues
    // one variable, it never joins two.
    let mut var_of: BTreeMap<End, &str> = BTreeMap::new();
    for id in vars.keys() {
        let root = classes.find(&End::Var(id.clone()));
        if let Some(other) = var_of.insert(root, id) {
            return Err(format!(
                "{} and {} are joined through a subsystem pin — a pin continues one variable",
                vars[other].name, vars[id].name
            ));
        }
    }
    // Every wired end → its class.
    let ends: BTreeSet<End> = flat
        .wires
        .iter()
        .flat_map(|(a, b)| [a.clone(), b.clone()])
        .collect();
    let class_of: BTreeMap<End, End> = ends
        .into_iter()
        .map(|e| {
            let root = classes.find(&e);
            (e, root)
        })
        .collect();
    let wired = |f: &str, ch: &str| -> Result<Option<&Var>, String> {
        let Some(root) = class_of.get(&End::Channel(f.to_string(), ch.to_string())) else {
            return Ok(None); // unwired: the constant
        };
        if let Some(v) = var_of.get(root) {
            return Ok(Some(&vars[*v]));
        }
        // Wired, but no variable at the far end: a subsystem pin left
        // open outside, or a factor straight onto a factor.
        let open = class_of
            .iter()
            .find(|(e, r)| matches!(e, End::Pin(..)) && *r == root);
        Err(match open {
            Some((End::Pin(h, p), _)) => format!(
                "{f}.{ch} reaches pin {p} of the subsystem {h}, which is not wired to a variable outside"
            ),
            _ => format!(
                "{f}.{ch} is wired to a factor, not a variable — factors connect to variables"
            ),
        })
    };

    // Each plate's index is a Julia name no variable takes.
    for (fid, p) in &plates {
        if !is_ident(&p.index) {
            return Err(format!(
                "plate {fid}: its index {:?} is not a Julia name",
                p.index
            ));
        }
        if let Some(v) = vars.values().find(|v| v.name == p.index) {
            return Err(format!(
                "plate {fid}: its index {} is also a variable's name",
                v.name
            ));
        }
        p.size().map_err(|e| e.to_string())?;
    }
    let index_of = |plate: &str| plates.get(plate).map(|p| p.index.as_str()).unwrap_or("i");
    // A factor is in every plate of the variables it touches (ADR-0032 §2).
    let outside = |v: &Var, fid: &str| {
        format!(
            "{} is one per {i}; {fid} is outside plate {i} and cannot take it — move the factor into the plate",
            v.name,
            i = v.plate.as_deref().map(index_of).unwrap_or("i")
        )
    };

    // Statements, and the dependencies between them.
    let mut stmts: Vec<Stmt> = Vec::new();
    let mut generated_by: BTreeMap<&str, &str> = BTreeMap::new();
    let mut counts: BTreeSet<&str> = BTreeSet::new();
    for (fid, f, d, fplate) in &factors {
        let fid: &str = fid;
        let out = wired(fid, "out")?.ok_or(format!(
            "the out channel of {} is not connected — wire it to the variable it generates",
            fid
        ))?;
        if out.plate.is_some() && out.plate != *fplate {
            return Err(outside(out, fid));
        }
        if let (Some(p), None) = (fplate, &out.plate) {
            return Err(format!(
                "{fid} is in plate {i} and draws one value per {i}, so {} must be in the plate too",
                out.name,
                i = index_of(p)
            ));
        }
        if let Some(other) = generated_by.insert(&out.name, fid) {
            return Err(format!(
                "{} is generated by both {other} and {} — a variable has one generating factor",
                out.name, fid
            ));
        }
        let mut args = Vec::new();
        let mut inputs = Vec::new();
        for ch in d.channels {
            let value = match wired(fid, ch)? {
                Some(v) => {
                    if v.plate.is_some() && v.plate != *fplate {
                        return Err(outside(v, fid));
                    }
                    if v.plate.is_none() && v.vector() {
                        return Err(format!(
                            "{}: the data vector {} can only be a factor's out (an i.i.d. likelihood)",
                            fid, v.name
                        ));
                    }
                    inputs.push(v);
                    match &v.plate {
                        Some(p) => format!("{}[{}]", v.name, index_of(p)),
                        None => v.name.clone(),
                    }
                }
                None => {
                    // The block's constant, else its kind's default.
                    let default = kind_of(f)
                        .and_then(|k| lib.block(&k))
                        .and_then(|k| k.params.iter().find(|p| p.name == *ch))
                        .map(|p| p.default.as_str())
                        .unwrap_or("1.0");
                    let v = param(f, ch, default);
                    float_lit(v).ok_or(format!("{}.{ch} = {v:?} is not a number", fid))?
                }
            };
            args.push(if d.keywords {
                format!("{ch} = {value}")
            } else {
                value
            });
        }
        if d.integer
            && out
                .data
                .iter()
                .any(|v| v.parse::<f64>().map_or(true, |x| x.fract() != 0.0))
        {
            return Err(format!(
                "{}: {} data must be whole numbers (counts)",
                fid, out.name
            ));
        }
        if d.integer {
            counts.insert(&out.name);
        }
        let target = match &out.plate {
            Some(p) => format!("{}[{}]", out.name, index_of(p)),
            None if out.vector() => format!("{}[i]", out.name),
            None => out.name.clone(),
        };
        stmts.push(Stmt {
            out,
            line: format!("{target} ~ {}({})", d.call, args.join(", ")),
            inputs,
            id: fid,
            dist: d,
            plate: fplate.clone(),
        });
    }

    // Every latent variable needs a generating factor (its prior).
    for v in vars.values() {
        if !v.observed() && !generated_by.contains_key(v.name.as_str()) {
            return Err(format!(
                "{} has no prior — wire it to the out channel of a factor, or give it data",
                v.name
            ));
        }
    }
    let observed: Vec<&Var> = flat
        .blocks
        .iter()
        .filter_map(|(id, _, _, _)| vars.get(id))
        .filter(|v| v.observed())
        .collect();
    if observed.is_empty() {
        return Err("nothing is observed — give a variable data".into());
    }
    // Each plate's loop: its stated size (the data must match it), or
    // the length of its observed data (all of the same length).
    let mut loops: BTreeMap<String, String> = BTreeMap::new();
    for (fid, p) in &plates {
        let i = &p.index;
        let data: Vec<&&Var> = observed
            .iter()
            .filter(|v| v.plate.as_deref() == Some(fid.as_str()))
            .collect();
        let size = p.size().map_err(|e| e.to_string())?;
        if let Some(n) = size {
            if let Some(v) = data.iter().find(|v| v.data.len() as u64 != n) {
                return Err(format!(
                    "plate {i} has size {n}, but {} has {} values",
                    v.name,
                    v.data.len()
                ));
            }
        } else if let Some(first) = data.first() {
            if let Some(v) = data.iter().find(|v| v.data.len() != first.data.len()) {
                return Err(format!(
                    "plate {i}: {} has {} values but {} has {} — one plate, one length",
                    first.name,
                    first.data.len(),
                    v.name,
                    v.data.len()
                ));
            }
        } else {
            return Err(format!(
                "plate {i} has no size and nothing observed in it — give it a size"
            ));
        }
        loops.insert(
            fid.clone(),
            match (size, data.first()) {
                (Some(n), _) => format!("for {i} in 1:{n}"),
                (None, Some(v)) => format!("for {i} in eachindex({})", v.name),
                (None, None) => unreachable!("refused above"),
            },
        );
    }

    // Order: a statement after those generating its inputs (Kahn, stable
    // in flow order).
    let mut done: BTreeSet<&str> = observed
        .iter()
        .filter(|v| !generated_by.contains_key(v.name.as_str()))
        .map(|v| v.name.as_str())
        .collect();
    let mut order: Vec<&Stmt> = Vec::new();
    let mut left: Vec<&Stmt> = stmts.iter().collect();
    while !left.is_empty() {
        let Some(i) = left
            .iter()
            .position(|s| s.inputs.iter().all(|v| done.contains(v.name.as_str())))
        else {
            return Err(format!(
                "the factor graph loops through {} — a loopy model needs a schedule, which is not generated yet",
                left[0].id
            ));
        };
        let s = left.remove(i);
        done.insert(&s.out.name);
        order.push(s);
    }

    // Mean-field when a factor has two or more latent inputs.
    let mean_field = order
        .iter()
        .any(|s| s.inputs.iter().filter(|v| !v.observed()).count() >= 2);
    let latent: Vec<&Stmt> = order
        .iter()
        .copied()
        .filter(|s| !s.out.observed())
        .collect();

    let mut text = String::new();
    text.push_str("# Generated by Moonkale's RxInfer library — a .flow.json's factor graph.\n");
    text.push_str(&format!(
        "# Run: julia inference.jl (needs RxInfer 6; tried with {TESTED}).\n"
    ));
    text.push_str("using RxInfer\n\n");
    let args: Vec<&str> = observed.iter().map(|v| v.name.as_str()).collect();
    text.push_str(&format!(
        "@model function factor_graph({})\n",
        args.join(", ")
    ));
    // Consecutive statements of one plate share its loop.
    let mut open: Option<&str> = None;
    for s in &order {
        if open.is_some() && open != s.plate.as_deref() {
            text.push_str("    end\n");
            open = None;
        }
        if let Some(p) = &s.plate {
            if open.is_none() {
                text.push_str(&format!("    {}\n", loops[p]));
                open = Some(p);
            }
            text.push_str(&format!("        {}\n", s.line));
        } else if s.out.vector() {
            text.push_str(&format!("    for i in eachindex({})\n", s.out.name));
            text.push_str(&format!("        {}\n", s.line));
            text.push_str("    end\n");
        } else {
            text.push_str(&format!("    {}\n", s.line));
        }
    }
    if open.is_some() {
        text.push_str("    end\n");
    }
    text.push_str("end\n\n");
    if mean_field {
        text.push_str("init = @initialization begin\n");
        for s in &latent {
            let init = s.dist.init.ok_or(format!(
                "{}: {} cannot be initialised for a mean-field run",
                s.id, s.out.name
            ))?;
            text.push_str(&format!("    q({}) = {init}\n", s.out.name));
        }
        text.push_str("end\n\n");
    }
    text.push_str(&sender("rxinfer"));
    text.push_str(RXINFER_VALUES);
    text.push_str(&report(&latent));
    text.push_str("result = try\n");
    let call = text.len();
    text.push_str("infer(\n    model = factor_graph(),\n");
    let data: Vec<String> = observed
        .iter()
        .map(|v| {
            // Counts are integers in Julia (`3`, not `3.0`).
            let lits: Vec<String> = if counts.contains(v.name.as_str()) {
                v.data
                    .iter()
                    .map(|x| format!("{}", x.parse::<f64>().unwrap_or(0.0) as i64))
                    .collect()
            } else {
                v.data.clone()
            };
            let value = if v.vector() {
                format!("[{}]", lits.join(", "))
            } else {
                lits[0].clone()
            };
            format!("{} = {value}", v.name)
        })
        .collect();
    text.push_str(&format!("    data = ({},),\n", data.join(", ")));
    if mean_field {
        text.push_str(
            "    constraints = MeanField(),\n    initialization = init,\n    iterations = 30,\n",
        );
    }
    text.push_str("    free_energy = true,\n    callbacks = moonkale_callbacks,\n)\n");
    // The call stands in the `try`.
    for line in text.split_off(call).lines() {
        text.push_str(&format!("    {line}\n"));
    }
    text.push_str("catch err\n    moonkale_fail(err)\n    rethrow()\nend\n");
    let last = if mean_field { "[end]" } else { "" };
    for s in &latent {
        let n = &s.out.name;
        text.push_str(&format!(
            "println(\"{n} = \", result.posteriors[:{n}]{last})\n"
        ));
        // A plated variable is a vector of posteriors: one mean each.
        let dot = if s.out.plate.is_some() { "." } else { "" };
        text.push_str(&format!(
            "println(\"mean({n}) = \", mean{dot}(result.posteriors[:{n}]{last}))\n"
        ));
    }

    text.push_str("moonkale_send(\"end\", \",\\\"ok\\\":true\")\n");

    Ok(Generated {
        file_name: "inference.jl".into(),
        text,
        run_hint: "julia inference.jl".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use moonkale_ext_api::flow::{validate, Wire};

    fn block(id: &str, kind: &str, params: &[(&str, &str)]) -> Block {
        Block {
            id: id.into(),
            kind: format!("rxinfer/{kind}"),
            params: params
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            ..Default::default()
        }
    }

    fn wire(id: &str, a: &str, ap: &str, b: &str, bp: &str) -> Wire {
        Wire {
            id: id.into(),
            from_block: a.into(),
            from_port: ap.into(),
            to_block: b.into(),
            to_port: bp.into(),
            direction: None,
        }
    }

    /// θ ~ Beta(2, 7); ten coin flips y ~ Bernoulli(θ).
    pub(super) fn coin() -> Flow {
        let mut f = Flow::new();
        f.blocks = vec![
            block("prior", "beta", &[("a", "2"), ("b", "7.0")]),
            block("theta", "variable", &[("name", "θ")]),
            block("flip", "bernoulli", &[]),
            block(
                "y",
                "variable",
                &[("name", "y"), ("data", "1, 1, 0, 1, 1, 1, 0, 1, 0, 1")],
            ),
        ];
        f.wires = vec![
            wire("w1", "prior", "out", "theta", "x"),
            // Drawn from the variable to the channel: either order.
            wire("w2", "theta", "x", "flip", "p"),
            wire("w3", "flip", "out", "y", "x"),
        ];
        f
    }

    #[test]
    fn a_coin_generates_a_model_its_data_and_the_posterior() {
        let lib = crate::rxinfer::library();
        let f = coin();
        assert_eq!(validate(&f, std::slice::from_ref(&lib)), vec![]);
        let out = generate(&f, &lib).expect("generates");
        assert_eq!(out.file_name, "inference.jl");
        assert!(
            out.text.contains("@model function factor_graph(y)\n"),
            "{}",
            out.text
        );
        assert!(
            out.text.contains("    θ ~ Beta(2.0, 7.0)\n"),
            "{}",
            out.text
        );
        assert!(
            out.text
                .contains("    for i in eachindex(y)\n        y[i] ~ Bernoulli(θ)\n    end\n"),
            "{}",
            out.text
        );
        assert!(
            out.text
                .contains("data = (y = [1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0],)"),
            "{}",
            out.text
        );
        assert!(out.text.contains("mean(θ) = "), "{}", out.text);
        assert!(
            !out.text.contains("MeanField"),
            "a conjugate model is exact"
        );
    }

    #[test]
    fn an_unset_constant_is_the_kind_default() {
        // A Normal without a mean parameter means 0.0 (its kind's
        // default), not some generic fallback.
        let lib = crate::rxinfer::library();
        let mut f = coin();
        f.blocks.push(block("n", "normal", &[("variance", "10")]));
        f.blocks
            .push(block("z", "variable", &[("name", "z"), ("data", "0.5")]));
        f.wires.push(wire("w4", "n", "out", "z", "x"));
        let out = generate(&f, &lib).unwrap();
        assert!(
            out.text.contains("z ~ Normal(mean = 0.0, variance = 10.0)"),
            "{}",
            out.text
        );
    }

    #[test]
    fn statements_follow_the_graph_not_the_canvas() {
        // The likelihood placed first on the canvas still comes after
        // its prior.
        let lib = crate::rxinfer::library();
        let mut f = coin();
        f.blocks.rotate_left(2);
        let out = generate(&f, &lib).unwrap();
        let prior = out.text.find("θ ~ Beta").unwrap();
        let like = out.text.find("y[i] ~ Bernoulli").unwrap();
        assert!(prior < like, "{}", out.text);
    }

    #[test]
    fn two_latent_inputs_make_the_run_mean_field() {
        let lib = crate::rxinfer::library();
        let mut f = Flow::new();
        f.blocks = vec![
            block("pm", "normal", &[("mean", "0.0"), ("variance", "100.0")]),
            block("mu", "variable", &[("name", "μ")]),
            block("pt", "gamma", &[]),
            block("tau", "variable", &[("name", "τ")]),
            block("lik", "normal_precision", &[]),
            block("y", "variable", &[("name", "y"), ("data", "1, 2, 3")]),
        ];
        f.wires = vec![
            wire("w1", "pm", "out", "mu", "x"),
            wire("w2", "pt", "out", "tau", "x"),
            wire("w3", "mu", "x", "lik", "mean"),
            wire("w4", "tau", "x", "lik", "precision"),
            wire("w5", "lik", "out", "y", "x"),
        ];
        let out = generate(&f, &lib).unwrap();
        assert!(
            out.text.contains("y[i] ~ Normal(mean = μ, precision = τ)"),
            "{}",
            out.text
        );
        assert!(
            out.text.contains("q(μ) = vague(NormalMeanVariance)"),
            "{}",
            out.text
        );
        assert!(
            out.text.contains("q(τ) = vague(GammaShapeRate)"),
            "{}",
            out.text
        );
        assert!(
            out.text.contains("constraints = MeanField(),"),
            "{}",
            out.text
        );
        assert!(
            out.text.contains("mean(result.posteriors[:μ][end])"),
            "{}",
            out.text
        );
    }

    #[test]
    fn errors_name_the_block() {
        let lib = crate::rxinfer::library();
        // A latent variable without a prior.
        let mut f = coin();
        f.wires.retain(|w| w.id != "w1");
        f.blocks.retain(|b| b.id != "prior");
        let err = generate(&f, &lib).unwrap_err();
        assert!(err.contains("θ has no prior"), "{err}");
        // Nothing observed.
        let mut f = coin();
        f.blocks[3].params.insert("data".into(), String::new());
        let err = generate(&f, &lib).unwrap_err();
        assert!(
            err.contains("nothing is observed") || err.contains("no prior"),
            "{err}"
        );
        // Two variables of one name, a bad name, bad data.
        let mut f = coin();
        f.blocks[1].params.insert("name".into(), "y".into());
        assert!(generate(&f, &lib)
            .unwrap_err()
            .contains("two variables are named y"));
        let mut f = coin();
        f.blocks[1].params.insert("name".into(), "1x".into());
        assert!(generate(&f, &lib)
            .unwrap_err()
            .contains("not a Julia variable name"));
        let mut f = coin();
        f.blocks[3].params.insert("data".into(), "1, heads".into());
        assert!(generate(&f, &lib).unwrap_err().contains("is not a number"));
        // A variable generated twice.
        let mut f = coin();
        f.blocks.push(block("prior2", "beta", &[]));
        f.wires.push(wire("w4", "prior2", "out", "theta", "x"));
        assert!(generate(&f, &lib)
            .unwrap_err()
            .contains("generated by both"));
        // A data vector as a factor's input.
        let mut f = coin();
        f.blocks.push(block("n2", "normal", &[]));
        f.blocks
            .push(block("z", "variable", &[("name", "z"), ("data", "0.5")]));
        f.wires.push(wire("w5", "y", "x", "n2", "mean"));
        f.wires.push(wire("w6", "n2", "out", "z", "x"));
        assert!(generate(&f, &lib)
            .unwrap_err()
            .contains("i.i.d. likelihood"));
        // Poisson counts must be whole.
        let mut f = Flow::new();
        f.blocks = vec![
            block("g", "gamma", &[]),
            block("l", "variable", &[("name", "λ")]),
            block("p", "poisson", &[]),
            block("y", "variable", &[("name", "y"), ("data", "3, 4.5")]),
        ];
        f.wires = vec![
            wire("w1", "g", "out", "l", "x"),
            wire("w2", "l", "x", "p", "rate"),
            wire("w3", "p", "out", "y", "x"),
        ];
        assert!(generate(&f, &lib).unwrap_err().contains("whole numbers"));
    }

    #[test]
    fn the_editor_rule_holds_for_these_kinds() {
        // Factor – factor is a validate issue (the bipartite rule of
        // ADR-0022, from the roles this library sets).
        let lib = crate::rxinfer::library();
        let mut f = coin();
        f.wires.push(wire("w9", "prior", "out", "flip", "p"));
        let issues = validate(&f, std::slice::from_ref(&lib));
        assert!(
            issues
                .iter()
                .any(|i| i.about == "w9" && i.message.contains("not to factors")),
            "{issues:?}"
        );
    }
    #[test]
    fn float_literals_keep_their_digits() {
        assert_eq!(float_lit("2").as_deref(), Some("2.0"));
        assert_eq!(float_lit(" 3 ").as_deref(), Some("3.0"));
        assert_eq!(float_lit("1e-3").as_deref(), Some("1e-3"));
        assert_eq!(
            float_lit("12345678901234567890").as_deref(),
            Some("12345678901234567890.0")
        );
        assert_eq!(float_lit("NaN"), None);
        assert_eq!(float_lit("inf"), None);
        assert_eq!(float_lit("x"), None);
    }

    // ---- ADR-0022 stage C: a subsystem as one factor ---------------

    fn pin(n: &str) -> moonkale_ext_api::flow::Port {
        moonkale_ext_api::flow::Port {
            name: n.into(),
            ty: moonkale_ext_api::flow::PortType::Any,
            required: false,
        }
    }

    fn instance(id: &str, sub: &str) -> Block {
        Block {
            id: id.into(),
            kind: "subflow".into(),
            subflow: Some(sub.into()),
            ..Default::default()
        }
    }

    /// The coin with its likelihood as one factor: a subsystem "Coin"
    /// whose pins are `out` and `p`, a Bernoulli inside.
    pub(super) fn nested_coin() -> Flow {
        let mut f = coin();
        f.blocks.retain(|b| b.id != "flip");
        f.blocks.insert(2, instance("coin-1", "coin"));
        f.wires = vec![
            wire("w1", "prior", "out", "theta", "x"),
            wire("w2", "theta", "x", "coin-1", "p"),
            wire("w3", "coin-1", "out", "y", "x"),
        ];
        f.subflows = vec![moonkale_ext_api::flow::Subflow {
            id: "coin".into(),
            name: "Coin".into(),
            blocks: vec![block("flip", "bernoulli", &[])],
            wires: vec![
                wire("iw1", "boundary/p", "p", "flip", "p"),
                wire("iw2", "flip", "out", "boundary/out", "out"),
            ],
            connections: vec![pin("out"), pin("p")],
            role: Some(Role::Factor),
            ..Default::default()
        }];
        f
    }

    #[test]
    fn a_subsystem_as_one_factor_generates_the_flat_model() {
        let lib = crate::rxinfer::library();
        let f = nested_coin();
        assert_eq!(validate(&f, std::slice::from_ref(&lib)), vec![]);
        // The flatten is exact: the same file as the coin drawn flat.
        assert_eq!(
            generate(&f, &lib).unwrap().text,
            generate(&coin(), &lib).unwrap().text
        );
        // One level deeper: the Coin inside a "Trial" subsystem — the
        // boundary continues through both.
        let mut g = f.clone();
        g.blocks[2] = instance("trial-1", "trial");
        g.wires[1].to_block = "trial-1".into();
        g.wires[2].from_block = "trial-1".into();
        g.subflows.push(moonkale_ext_api::flow::Subflow {
            id: "trial".into(),
            name: "Trial".into(),
            blocks: vec![instance("inner", "coin")],
            wires: vec![
                wire("tw1", "boundary/p", "p", "inner", "p"),
                wire("tw2", "inner", "out", "boundary/out", "out"),
            ],
            connections: vec![pin("out"), pin("p")],
            role: Some(Role::Factor),
            ..Default::default()
        });
        assert_eq!(validate(&g, std::slice::from_ref(&lib)), vec![]);
        assert_eq!(
            generate(&g, &lib).unwrap().text,
            generate(&coin(), &lib).unwrap().text
        );
    }

    /// μ ~ Normal(0, 100), measured by two instances of "Noisy", each
    /// with its own precision τ.
    pub(super) fn noisy_twice() -> Flow {
        let mut f = Flow::new();
        f.blocks = vec![
            block("prior", "normal", &[("mean", "0"), ("variance", "100")]),
            block("mu", "variable", &[("name", "μ")]),
            instance("n-a", "noisy"),
            instance("n-b", "noisy"),
            block("a", "variable", &[("name", "a"), ("data", "1.2, 0.8, 1.1")]),
            block("b", "variable", &[("name", "b"), ("data", "0.9, 1.3")]),
        ];
        f.wires = vec![
            wire("w1", "prior", "out", "mu", "x"),
            wire("w2", "mu", "x", "n-a", "mean"),
            wire("w3", "mu", "x", "n-b", "mean"),
            wire("w4", "n-a", "out", "a", "x"),
            wire("w5", "n-b", "out", "b", "x"),
        ];
        f.subflows = vec![moonkale_ext_api::flow::Subflow {
            id: "noisy".into(),
            name: "Noisy".into(),
            blocks: vec![
                block("g", "gamma", &[("shape", "2"), ("rate", "1")]),
                block("tau", "variable", &[("name", "τ")]),
                block("n", "normal_precision", &[]),
            ],
            wires: vec![
                wire("iw1", "g", "out", "tau", "x"),
                wire("iw2", "tau", "x", "n", "precision"),
                wire("iw3", "boundary/mean", "mean", "n", "mean"),
                wire("iw4", "n", "out", "boundary/out", "out"),
            ],
            connections: vec![pin("out"), pin("mean")],
            role: Some(Role::Factor),
            ..Default::default()
        }];
        f
    }

    #[test]
    fn two_instances_keep_their_inner_variables_apart() {
        // A "Noisy" measurement: inside, its own precision τ ~ Gamma and
        // out ~ Normal(mean, precision τ). Two instances measure one
        // latent μ ~ Normal(0, 100); each has its own τ.
        let lib = crate::rxinfer::library();
        let f = noisy_twice();
        assert_eq!(validate(&f, std::slice::from_ref(&lib)), vec![]);
        let text = generate(&f, &lib).unwrap().text;
        for line in [
            "@model function factor_graph(a, b)",
            "    μ ~ Normal(mean = 0.0, variance = 100.0)",
            "    noisy_1_τ ~ Gamma(shape = 2.0, rate = 1.0)",
            "        a[i] ~ Normal(mean = μ, precision = noisy_1_τ)",
            "    noisy_2_τ ~ Gamma(shape = 2.0, rate = 1.0)",
            "        b[i] ~ Normal(mean = μ, precision = noisy_2_τ)",
            // Two latent inputs: mean-field, each τ initialised.
            "    q(noisy_1_τ) = vague(GammaShapeRate)",
            "    q(noisy_2_τ) = vague(GammaShapeRate)",
            "println(\"mean(noisy_2_τ) = \", mean(result.posteriors[:noisy_2_τ][end]))",
        ] {
            assert!(text.contains(line), "missing {line:?} in\n{text}");
        }
    }

    #[test]
    fn a_subsystem_pin_is_checked_like_a_channel() {
        let lib = crate::rxinfer::library();
        // Wired inside, open outside.
        let mut f = nested_coin();
        f.wires.retain(|w| w.id != "w2");
        let err = generate(&f, &lib).unwrap_err();
        assert!(
            err.contains("pin p of coin-1 is wired inside but not to a variable outside"),
            "{err}"
        );
        // Two variables on one channel of the subsystem.
        let mut f = nested_coin();
        f.blocks
            .push(block("z", "variable", &[("name", "z"), ("data", "1")]));
        f.wires.push(wire("w4", "coin-1", "out", "z", "x"));
        let err = generate(&f, &lib).unwrap_err();
        assert!(
            err.contains("channel out of coin-1 carries two wires"),
            "{err}"
        );
        // A pin joining two variables (an inner variable on a boundary
        // pin — `validate` refuses it too).
        let mut f = nested_coin();
        f.subflows[0]
            .blocks
            .push(block("v", "variable", &[("name", "v")]));
        f.subflows[0]
            .wires
            .push(wire("iw3", "v", "x", "boundary/p", "p"));
        let err = generate(&f, &lib).unwrap_err();
        assert!(err.contains("are joined through a subsystem pin"), "{err}");
        // A subsystem is never a variable; a factor's boundary is pins.
        let mut f = nested_coin();
        f.subflows[0].role = Some(Role::Variable);
        assert!(generate(&f, &lib).unwrap_err().contains("is a factor"));
        let mut f = nested_coin();
        f.subflows[0].inputs = vec![pin("u")];
        assert!(generate(&f, &lib).unwrap_err().contains("directed ports"));
        // A boundary pin that is not declared.
        let mut f = nested_coin();
        f.subflows[0].wires[0].from_block = "boundary/q".into();
        assert!(generate(&f, &lib)
            .unwrap_err()
            .contains("not a declared pin"));
        // A subflow that references itself ends, with an error.
        let mut f = nested_coin();
        f.subflows[0].blocks.push(instance("again", "coin"));
        assert!(generate(&f, &lib).unwrap_err().contains("too deep"));
    }

    /// Review 2026-11-18 (Mistral, V1/V2/S2): an inner variable standing
    /// in for an unwired pin, a wire to a port the block lacks, and a
    /// Julia keyword as a name are refused, never a silently wrong file.
    #[test]
    fn review_findings_are_refused() {
        let lib = crate::rxinfer::library();
        // V1: pin p open outside, an inner variable on boundary/p.
        let mut f = nested_coin();
        f.wires.retain(|w| w.id != "w2");
        f.subflows[0]
            .blocks
            .push(block("v", "variable", &[("name", "v"), ("data", "0.5")]));
        f.subflows[0]
            .wires
            .push(wire("iw3", "v", "x", "boundary/p", "p"));
        let err = generate(&f, &lib).unwrap_err();
        assert!(err.contains("pin p of coin-1"), "{err}");
        // V2: a wire onto a channel the Bernoulli does not have.
        let mut f = coin();
        f.wires[1].to_port = "bogus".into();
        let err = generate(&f, &lib).unwrap_err();
        assert!(err.contains("bogus"), "{err}");
        // S2: a Julia keyword is not a variable name.
        let mut f = coin();
        f.blocks[1].params.insert("name".into(), "while".into());
        assert!(generate(&f, &lib)
            .unwrap_err()
            .contains("not a Julia variable name"));
    }

    fn plate(id: &str, index: &str, size: &str) -> moonkale_ext_api::flow::Plate {
        moonkale_ext_api::flow::Plate {
            id: id.into(),
            index: index.into(),
            size: size.into(),
            parent: None,
        }
    }

    /// The coin with its flips in a plate: drawn once, `i = 1…n`.
    pub(super) fn plated_coin() -> Flow {
        let mut f = coin();
        f.plates = vec![plate("p", "i", "")];
        for id in ["flip", "y"] {
            f.blocks.iter_mut().find(|b| b.id == id).unwrap().plate = Some("p".into());
        }
        f
    }

    #[test]
    fn an_iid_plate_loops_over_its_data() {
        let lib = crate::rxinfer::library();
        assert!(validate(&plated_coin(), std::slice::from_ref(&lib)).is_empty());
        let g = generate(&plated_coin(), &lib).unwrap();
        assert!(
            g.text.contains("@model function factor_graph(y)"),
            "{}",
            g.text
        );
        assert!(
            g.text
                .contains("    for i in eachindex(y)\n        y[i] ~ Bernoulli(θ)\n    end\n"),
            "{}",
            g.text
        );
        assert!(g.text.contains("y = [1.0, 1.0, 0.0"), "{}", g.text);
        // A stated size must match the data.
        let mut f = plated_coin();
        f.plates[0].size = "10".into();
        assert!(generate(&f, &lib).unwrap().text.contains("for i in 1:10"));
        f.plates[0].size = "9".into();
        assert!(generate(&f, &lib)
            .unwrap_err()
            .contains("size 9, but y has 10"));
    }

    /// μ ~ Normal, τ ~ Gamma; z[i] ~ Normal(μ, 1), y[i] ~ Normal(z[i], τ⁻¹)
    /// — a latent per-instance variable, which only a plate can say.
    pub(super) fn hierarchical() -> Flow {
        let mut f = Flow::new();
        f.blocks = vec![
            block("pm", "normal", &[("variance", "100.0")]),
            block("mu", "variable", &[("name", "mu")]),
            block("pt", "gamma", &[]),
            block("tau", "variable", &[("name", "tau")]),
            block("fz", "normal", &[]),
            block("z", "variable", &[("name", "z")]),
            block("fy", "normal_precision", &[]),
            block("y", "variable", &[("name", "y"), ("data", "1.0, 2.0, 3.0")]),
        ];
        for id in ["fz", "z", "fy", "y"] {
            f.blocks.iter_mut().find(|b| b.id == id).unwrap().plate = Some("p".into());
        }
        f.plates = vec![plate("p", "i", "")];
        f.wires = vec![
            wire("w1", "pm", "out", "mu", "x"),
            wire("w2", "pt", "out", "tau", "x"),
            wire("w3", "mu", "x", "fz", "mean"),
            wire("w4", "fz", "out", "z", "x"),
            wire("w5", "z", "x", "fy", "mean"),
            wire("w6", "tau", "x", "fy", "precision"),
            wire("w7", "fy", "out", "y", "x"),
        ];
        f
    }

    #[test]
    fn a_latent_variable_in_a_plate_is_indexed() {
        let lib = crate::rxinfer::library();
        assert!(
            validate(&hierarchical(), std::slice::from_ref(&lib)).is_empty(),
            "{:?}",
            validate(&hierarchical(), std::slice::from_ref(&lib))
        );
        let g = generate(&hierarchical(), &lib).unwrap();
        let t = &g.text;
        assert!(t.contains("        z[i] ~ Normal(mean = mu, variance = 1.0)\n        y[i] ~ Normal(mean = z[i], precision = tau)\n"), "{t}");
        assert_eq!(t.matches("for i in eachindex(y)").count(), 1, "{t}");
        assert!(t.contains("q(z) = vague(NormalMeanVariance)"), "{t}");
        assert!(t.contains("mean.(result.posteriors[:z][end])"), "{t}");
        assert!(t.contains("mean(result.posteriors[:mu][end])"), "{t}");
    }

    #[test]
    fn plates_it_cannot_generate_are_refused_with_the_reason() {
        let lib = crate::rxinfer::library();
        // The likelihood outside the plate of its data: validate and
        // codegen say why.
        let mut f = plated_coin();
        f.blocks.iter_mut().find(|b| b.id == "flip").unwrap().plate = None;
        assert!(generate(&f, &lib).unwrap_err().contains("y is one per i"));
        assert!(validate(&f, std::slice::from_ref(&lib))
            .iter()
            .any(|i| i.message.contains("y is one per i")));
        // A factor in a plate drawing a variable outside it.
        let mut f = plated_coin();
        f.blocks.iter_mut().find(|b| b.id == "y").unwrap().plate = None;
        assert!(generate(&f, &lib)
            .unwrap_err()
            .contains("must be in the plate too"));
        // Nested.
        let mut f = plated_coin();
        f.plates.push(plate("q", "j", "2"));
        f.plates[0].parent = Some("q".into());
        assert!(generate(&f, &lib).unwrap_err().contains("nested plates"));
        // Data-sized with nothing observed.
        let mut f = hierarchical();
        f.blocks
            .iter_mut()
            .find(|b| b.id == "y")
            .unwrap()
            .params
            .remove("data");
        f.blocks
            .push(block("o", "variable", &[("name", "o"), ("data", "1.0")]));
        f.blocks.push(block("fo", "normal", &[]));
        f.wires.push(wire("w8", "fo", "out", "o", "x"));
        f.wires.push(wire("w9", "mu", "x", "fo", "mean"));
        assert!(generate(&f, &lib).unwrap_err().contains("give it a size"));
        // An all-underscore index cannot be read back (review, Codex #6).
        let mut f = plated_coin();
        f.plates[0].index = "_".into();
        assert!(generate(&f, &lib).unwrap_err().contains("not a Julia name"));
        // The index taken by a variable.
        let mut f = plated_coin();
        f.plates[0].index = "y".into();
        assert!(generate(&f, &lib)
            .unwrap_err()
            .contains("also a variable's name"));
    }

    #[test]
    fn units_and_spaces_are_refused_in_the_editor() {
        let lib = crate::rxinfer::library();
        let mut f = hierarchical();
        let set = |f: &mut Flow, id: &str, k: &str, v: &str| {
            f.blocks
                .iter_mut()
                .find(|b| b.id == id)
                .unwrap()
                .params
                .insert(k.into(), v.into());
        };
        set(&mut f, "mu", "unit", "m");
        set(&mut f, "z", "unit", "m");
        set(&mut f, "tau", "unit", "m^-2");
        set(&mut f, "y", "unit", "m");
        assert!(
            validate(&f, std::slice::from_ref(&lib)).is_empty(),
            "{:?}",
            validate(&f, std::slice::from_ref(&lib))
        );
        set(&mut f, "y", "unit", "s");
        let issues = validate(&f, std::slice::from_ref(&lib));
        assert!(
            issues.iter().any(|i| i.message.contains("units disagree")),
            "{issues:?}"
        );
        // A count is no probability.
        let mut c = coin();
        set(&mut c, "theta", "space", "count");
        let issues = validate(&c, &[lib]);
        assert!(
            issues.iter().any(|i| i.message.contains("do not meet")),
            "{issues:?}"
        );
    }

    #[test]
    fn the_program_tells_moonkale_what_it_found_on_each_latent_block() {
        let lib = crate::rxinfer::library();
        let text = generate(&coin(), &lib).unwrap().text;
        assert!(text.contains("moonkale_send(\"start\""), "{text}");
        assert!(
            text.contains("\n    infer(\n        model = factor_graph(),\n"),
            "{text}"
        );
        assert!(
            text.contains(
                "        free_energy = true,\n        callbacks = moonkale_callbacks,\n    )\ncatch err\n"
            ),
            "{text}"
        );
        // The callbacks stand before the run they watch.
        assert!(
            text.find("moonkale_callbacks = (") < text.find("result = try"),
            "{text}"
        );
        assert!(
            text.contains(
                r#"haskey(moonkale_marginals, :θ) && push!(nodes, "\"theta\":" * moonkale_posterior(moonkale_marginals[:θ]))"#
            ),
            "{text}"
        );
        assert!(
            text.contains("after_iteration = event -> moonkale_step(event.iteration),"),
            "{text}"
        );
        // A value that cannot be written is left out, not the run's end.
        assert!(
            text.contains("    moonkale_try(:θ) do\n        haskey(moonkale_marginals, :θ)"),
            "{text}"
        );
        assert!(text.contains("moonkale_try(:free_energy) do"), "{text}");
        assert!(
            text.contains("err isa InterruptException && rethrow()"),
            "{text}"
        );
        // The observed variable sends nothing.
        assert!(!text.contains(r#""\"y\":""#), "{text}");
        assert!(
            text.ends_with("moonkale_send(\"end\", \",\\\"ok\\\":true\")\n"),
            "{text}"
        );
    }

    #[test]
    fn a_variable_inside_a_subsystem_is_sent_under_its_path() {
        let lib = crate::rxinfer::library();
        let text = generate(&noisy_twice(), &lib).unwrap().text;
        for (name, path) in [("noisy_1_τ", "n-a/tau"), ("noisy_2_τ", "n-b/tau")] {
            let line = format!(
                r#"haskey(moonkale_marginals, :{name}) && push!(nodes, "\"{path}\":" * moonkale_posterior(moonkale_marginals[:{name}]))"#
            );
            assert!(text.contains(&line), "missing {line:?} in\n{text}");
        }
        // A hostile id of an instance keeps its blocks out of the program.
        let mut f = noisy_twice();
        let hostile = "n\"$(run(`id`))";
        f.blocks[2].id = hostile.into();
        for w in &mut f.wires {
            for end in [&mut w.from_block, &mut w.to_block] {
                if end == "n-a" {
                    *end = hostile.into();
                }
            }
        }
        let text = generate(&f, &lib).unwrap().text;
        assert!(!text.contains("run(`id`)"), "{text}");
        assert!(text.contains(r#""\"n-b/tau\":""#), "{text}");
    }

    #[test]
    fn a_block_id_is_data_and_never_becomes_code() {
        let lib = crate::rxinfer::library();
        let mut f = coin();
        let hostile = "x\"$(run(`id`))";
        for b in &mut f.blocks {
            if b.id == "theta" {
                b.id = hostile.into();
            }
        }
        for w in &mut f.wires {
            for end in [&mut w.from_block, &mut w.to_block] {
                if end == "theta" {
                    *end = hostile.into();
                }
            }
        }
        let text = generate(&f, &lib).unwrap().text;
        assert!(!text.contains("run(`id`)"), "{text}");
    }

    #[test]
    fn a_variable_cannot_take_the_names_the_program_uses() {
        let lib = crate::rxinfer::library();
        let mut f = coin();
        for b in &mut f.blocks {
            if b.id == "theta" {
                b.params.insert("name".into(), "moonkale_send".into());
            }
        }
        assert!(generate(&f, &lib).is_err());
    }
}
