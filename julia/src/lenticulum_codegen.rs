//! A Lenticulum factor graph as a Julia program, `model.jl`: build the
//! graph, run belief propagation sweep by sweep, print every latent
//! marginal and tell Moonkale each sweep's values (ADR-0035).

use std::collections::{BTreeMap, BTreeSet};

use moonkale_ext_api::flow::{plates_of, Block, Direction, Flow, FlowLibrary, Generated, Plate};

use crate::julia_lines::{sender, TRY};
use crate::rx_codegen::{float_lit, is_ident, param, plain_id};

/// The Lenticulum commit the generated code was tried with.
const TESTED: &str = "e5881a5";

/// The sweeps after which a run that has not converged stops.
const SWEEPS: usize = 200;

/// The most bytes of one `step`: a line past 1 MiB is dropped whole
/// (ADR-0035 §7), so energies and messages stop before it.
const STEP_BYTES: usize = 1_000_000;

/// The most replicas of a plate whose messages and energies are sent: each
/// is a number of its own on the same wire.
const REPLICAS: usize = 16;

struct Var {
    name: String,
    data: Vec<String>,
    /// The id of its plate, if it is in one.
    plate: Option<String>,
}

struct Factor<'a> {
    block: &'a Block,
    kind: &'a str,
    /// The factor's name in the graph.
    name: String,
    plate: Option<String>,
    /// `(channel, variable's block id, direction)`, in channel order.
    wires: Vec<(&'a str, &'a str, Option<Direction>)>,
}

fn number(b: &Block, name: &str, default: &str) -> Result<String, String> {
    let v = param(b, name, default);
    float_lit(v).ok_or(format!("{}.{name} = {v:?} is not a number", b.id))
}

pub fn generate(flow: &Flow, lib: &FlowLibrary) -> Result<Generated, String> {
    let prefix = format!("{}/", lib.id);
    let mut vars: BTreeMap<&str, Var> = BTreeMap::new();
    let mut factors: Vec<Factor> = Vec::new();
    let mut plates: BTreeMap<&str, &Plate> = BTreeMap::new();
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for b in &flow.blocks {
        if b.subflow.is_some() {
            return Err(format!(
                "{}: subsystems are not generated for Lenticulum yet",
                b.id
            ));
        }
        let Some(kind) = b.kind.strip_prefix(&prefix) else {
            return Err(format!(
                "{} is not a Lenticulum block — one library per flow for now",
                b.kind
            ));
        };
        let chain = plates_of(&flow.plates, b);
        if chain.len() > 1 {
            return Err(format!(
                "{} is in nested plates — Lenticulum has none",
                b.id
            ));
        }
        let plate = chain.first().map(|p| {
            plates.insert(p.id.as_str(), p);
            p.id.clone()
        });
        if kind == "variable" {
            let name = param(b, "name", "x").trim().to_string();
            if !is_ident(&name) || name.starts_with("moonkale_") {
                return Err(format!("{}: {name:?} is not a Julia variable name", b.id));
            }
            if !names.insert(name.clone()) {
                return Err(format!("two variables are named {name}"));
            }
            let data = param(b, "data", "")
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| float_lit(s).ok_or(format!("{name}: data value {s:?} is not a number")))
                .collect::<Result<Vec<_>, _>>()?;
            if plate.is_none() && data.len() > 1 {
                return Err(format!(
                    "{name} is one number — put it into a plate to give it {} values",
                    data.len()
                ));
            }
            vars.insert(&b.id, Var { name, data, plate });
        } else if let Some(k) = lib.block(kind) {
            let n = counts.entry(k.id.as_str()).or_insert(0);
            *n += 1;
            factors.push(Factor {
                block: b,
                kind: &k.id,
                name: format!("{}_{n}", k.id),
                plate,
                wires: Vec::new(),
            });
        } else {
            return Err(format!("unknown kind {}", b.kind));
        }
    }
    if factors.is_empty() {
        return Err("there is no factor".into());
    }

    let mut wired: BTreeSet<&str> = BTreeSet::new();
    for w in &flow.wires {
        // Either drag order: the variable's end is the one that is a variable.
        let (var, factor, channel) = if vars.contains_key(w.from_block.as_str()) {
            (&w.from_block, &w.to_block, &w.to_port)
        } else {
            (&w.to_block, &w.from_block, &w.from_port)
        };
        let v = vars
            .get(var.as_str())
            .ok_or(format!("wire {} joins no variable", w.id))?;
        let f = factors
            .iter_mut()
            .find(|f| &f.block.id == factor)
            .ok_or(format!("wire {} joins no factor", w.id))?;
        let kind = lib.block(f.kind).expect("its kind was looked up");
        let channel = kind
            .connections
            .iter()
            .find(|p| &p.name == channel)
            .map(|p| p.name.as_str())
            .ok_or(format!("{} has no pin {channel}", f.block.id))?;
        if f.wires.iter().any(|(c, _, _)| *c == channel) {
            return Err(format!(
                "channel {channel} of {} carries two wires",
                f.block.id
            ));
        }
        if v.plate.is_some() && v.plate != f.plate {
            return Err(format!(
                "{} is in a plate and {} is not — move the factor into the plate",
                v.name, f.block.id
            ));
        }
        f.wires.push((channel, var.as_str(), w.direction));
        wired.insert(var.as_str());
    }
    for f in &mut factors {
        let kind = lib.block(f.kind).expect("its kind was looked up");
        if let Some(p) = kind
            .connections
            .iter()
            .find(|p| f.wires.iter().all(|(c, _, _)| *c != p.name))
        {
            return Err(format!(
                "channel {} of {} is not connected",
                p.name, f.block.id
            ));
        }
        f.wires
            .sort_by_key(|(c, _, _)| kind.connections.iter().position(|p| p.name == *c));
    }
    if let Some((_, v)) = vars.iter().find(|(id, _)| !wired.contains(*id)) {
        return Err(format!("{} is not connected to any factor", v.name));
    }

    // Each plate's length: its stated size, or its observed data's.
    let mut sizes: BTreeMap<&str, usize> = BTreeMap::new();
    for (id, p) in &plates {
        let stated = p.size().map_err(|e| e.to_string())?;
        let data: Vec<&Var> = vars
            .values()
            .filter(|v| v.plate.as_deref() == Some(*id) && !v.data.is_empty())
            .collect();
        let n = match (stated, data.first()) {
            (Some(n), _) => n as usize,
            (None, Some(v)) => v.data.len(),
            (None, None) => {
                return Err(format!(
                    "plate {} has no size and nothing observed in it — give it a size",
                    p.index
                ))
            }
        };
        if let Some(v) = data.iter().find(|v| v.data.len() != n) {
            return Err(format!(
                "plate {}: {} has {} values, not {n}",
                p.index,
                v.name,
                v.data.len()
            ));
        }
        sizes.insert(id, n);
    }

    let mut text = String::new();
    text.push_str("# Generated by Moonkale's Lenticulum library — a .flow.json's factor graph.\n");
    text.push_str(&format!(
        "# Run: julia model.jl (needs Lenticulum.jl, Mycelium and LuxCore; tried with {TESTED}).\n"
    ));
    text.push_str("using Lenticulum, Mycelium, LenticulumCore, LuxCore, Random\n");
    text.push_str("using Mycelium: init, solve!\n\n");
    text.push_str(&sender("lenticulum"));
    text.push_str(VALUES);
    text.push_str(TRY);
    shown(&mut text, &factors, &vars, &sizes, lib);
    text.push_str("b = GraphBuilder()\n");
    // What stands outside every plate, then each plate as one block.
    for v in vars.values().filter(|v| v.plate.is_none()) {
        text.push_str(&format!("variable!(b, :{})\n", v.name));
    }
    let outside = |f: &&Factor| f.plate.is_none();
    for f in factors.iter().filter(outside) {
        statements(&mut text, "b", "", f, &vars)?;
    }
    for v in vars.values().filter(|v| v.plate.is_none()) {
        if let Some(value) = v.data.first() {
            data_factor(&mut text, "b", "", &v.name, value);
        }
    }
    for (n, (id, size)) in sizes.iter().enumerate() {
        let n = n + 1;
        for v in vars.values().filter(|v| v.plate.as_deref() == Some(*id)) {
            if !v.data.is_empty() {
                text.push_str(&format!("data_{} = [{}]\n", v.name, v.data.join(", ")));
            }
        }
        text.push_str(&format!("plate!(b, :plate_{n}, {size}) do p, i\n"));
        for v in vars.values().filter(|v| v.plate.as_deref() == Some(*id)) {
            text.push_str(&format!("    variable!(p, :{})\n", v.name));
        }
        for f in factors.iter().filter(|f| f.plate.as_deref() == Some(*id)) {
            statements(&mut text, "p", "    ", f, &vars)?;
        }
        for v in vars.values().filter(|v| v.plate.as_deref() == Some(*id)) {
            if !v.data.is_empty() {
                let value = format!("data_{}[i]", v.name);
                data_factor(&mut text, "p", "    ", &v.name, &value);
            }
        }
        text.push_str("end\n");
    }

    // The latent variables: their marginals are printed and sent.
    let latent: Vec<(&str, &Var)> = vars
        .iter()
        .filter(|(_, v)| v.data.is_empty())
        .map(|(id, v)| (*id, v))
        .collect();
    let marginal = |v: &Var| match &v.plate {
        Some(p) => format!(
            "[m[Symbol(\"{}[$i]\")] for i in 1:{}]",
            v.name,
            sizes[p.as_str()]
        ),
        None => format!("m[:{}]", v.name),
    };

    text.push_str("\ntry\n");
    text.push_str("    g = build(b)\n");
    text.push_str("    ps, st = LuxCore.setup(Xoshiro(0), g)\n");
    text.push_str("    cache = init(Mycelium.InferenceProblem(g, ps, st), flooding_schedule(g); maxsweeps = 1)\n");
    text.push_str("    converged = false\n");
    text.push_str(&format!("    for n in 1:{SWEEPS}\n"));
    text.push_str("        report, st = solve!(cache)\n");
    text.push_str("        m = Mycelium.marginals(cache)\n");
    text.push_str("        nodes = String[]\n");
    for (id, v) in latent.iter().filter(|(id, _)| plain_id(id)) {
        text.push_str(&format!(
            "        moonkale_try(:{name}) do\n            push!(nodes, \"\\\"{id}\\\":\" * moonkale_posterior({value}))\n        end\n",
            name = v.name,
            value = marginal(v)
        ));
    }
    text.push_str("        moonkale_step(n, nodes, g, cache.store, ps, st)\n");
    text.push_str("        converged = report.converged\n");
    text.push_str("        converged && break\n");
    text.push_str("    end\n");
    text.push_str("    for (id, err) in moonkale_no_energy\n        @warn \"Moonkale cannot show the energy of $id\" exception = err\n    end\n");
    text.push_str("    m = Mycelium.marginals(cache)\n");
    for (_, v) in &latent {
        match &v.plate {
            Some(p) => {
                text.push_str(&format!("    for i in 1:{}\n", sizes[p.as_str()]));
                text.push_str(&format!(
                    "        moonkale_print(\"{n}[$i]\", m[Symbol(\"{n}[$i]\")])\n",
                    n = v.name
                ));
                text.push_str("    end\n");
            }
            None => text.push_str(&format!(
                "    moonkale_print(\"{n}\", m[:{n}])\n",
                n = v.name
            )),
        }
    }
    // A run that stops at the last sweep says so, here and to Moonkale.
    let open = format!("not converged after {SWEEPS} sweeps, the values are the last sweep's");
    text.push_str(&format!("    converged || println(\"{open}\")\n"));
    text.push_str(&format!(
        "    moonkale_send(\"end\", converged ? \",\\\"ok\\\":true\" : \",\\\"ok\\\":true,\\\"message\\\":\\\"{open}\\\"\")\n"
    ));
    text.push_str("catch err\n    moonkale_fail(err)\n    rethrow()\nend\n");

    Ok(Generated {
        file_name: "model.jl".into(),
        text,
        run_hint: "julia model.jl".into(),
    })
}

/// How a scalar belief is written and printed.
const VALUES: &str = r#"# Early sweeps can leave a marginal flat (nothing has reached it): no mean yet.
function moonkale_moments(q)
    try
        (belief_mean(q)[1], belief_cov(q)[1, 1])
    catch err
        err isa Union{ArgumentError,MethodError} || rethrow()
        (NaN, Inf)
    end
end
moonkale_mean(q) = moonkale_moments(q)[1]
moonkale_var(q) = moonkale_moments(q)[2]
moonkale_fields(q, at = "") = "\"mean$at\":" * moonkale_number(moonkale_mean(q)) * ",\"var$at\":" * moonkale_number(moonkale_var(q))
moonkale_posterior(q) = "{" * moonkale_fields(q) * "}"
moonkale_posterior(qs::AbstractVector) = "{" * join((moonkale_fields(q, "[$i]") for (i, q) in enumerate(qs)), ",") * "}"
moonkale_print(name, q) = println(name, ": mean = ", moonkale_mean(q), ", var = ", moonkale_var(q))

"#;

/// The tables of what stands on the flow, and the functions that send a
/// sweep's step with them: an energy per factor block, and the messages on
/// the wires under `sender>receiver` (ADR-0035). Only ids that are plain
/// stand in the program.
fn shown(
    text: &mut String,
    factors: &[Factor],
    vars: &BTreeMap<&str, Var>,
    sizes: &BTreeMap<&str, usize>,
    lib: &FlowLibrary,
) {
    let mut wires = String::new();
    let mut energies = String::new();
    let mut large = BTreeSet::new();
    for f in factors.iter().filter(|f| plain_id(&f.block.id)) {
        let replicas = f.plate.as_ref().map_or(0, |p| sizes[p.as_str()]);
        if replicas > REPLICAS {
            large.insert(replicas);
            continue;
        }
        let id = &f.block.id;
        energies.push_str(&format!("    (\"{}\", \"{id}\", {replicas}),\n", f.name));
        let kind = lib.block(f.kind).expect("its kind was looked up");
        for (channel, var, _) in &f.wires {
            if !plain_id(var) {
                continue;
            }
            // Two wires between the same two blocks are told apart by
            // the factor's channel.
            let several = f.wires.iter().filter(|(_, v, _)| v == var).count() > 1;
            let end = if several {
                format!("{id}#{channel}")
            } else {
                id.clone()
            };
            debug_assert!(kind.connections.iter().any(|p| p.name == *channel));
            debug_assert!(vars.contains_key(var));
            wires.push_str(&format!(
                "    (\"{}\", :{channel}, \"{var}>{end}\", \"{end}>{var}\", {replicas}),\n",
                f.name
            ));
        }
    }
    for n in large {
        text.push_str(&format!(
            "# Not sent: the energies and messages in a plate of {n}, more than {REPLICAS}.\n"
        ));
    }
    text.push_str(
        "# The wires (factor, channel, the message to the factor, the one to the\n\
         # variable, the plate's size or 0) and the factors (name, block, size).\n",
    );
    text.push_str(&format!(
        "moonkale_wires = Tuple{{String,Symbol,String,String,Int}}[\n{wires}]\n"
    ));
    text.push_str(&format!(
        "moonkale_factors = Tuple{{String,String,Int}}[\n{energies}]\n"
    ));
    text.push_str(&SHOWN.replace("STEP_BYTES", &STEP_BYTES.to_string()));
}

/// How a sweep's step is put together and sent.
const SHOWN: &str = r#"moonkale_sent = Dict{String,String}()      # the message last sent under each key
moonkale_no_energy = Dict{String,Any}()   # factors without an energy at the last sweep
moonkale_replicas(name, n) = n == 0 ? [(Symbol(name), "")] : [(Symbol(name, "[", i, "]"), "[$i]") for i in 1:n]

# A message's mean and variance; `nothing` if it says nothing yet (no
# information, or flat). One that is no number is sent as such.
function moonkale_message(q)
    q isa LenticulumCore.TrivialBelief && return nothing
    q isa LenticulumCore.DiracBelief && return (first(q.value), 0.0)
    for i in 1:nfields(q)
        x = getfield(q, i)
        x isa AbstractArray && any(isnan, x) && return (NaN, NaN)
    end
    try
        (belief_mean(q)[1], belief_cov(q)[1, 1])
    catch err
        err isa Union{ArgumentError,MethodError} || rethrow()
        nothing
    end
end

# The messages Mycelium keeps for each wire, both ways.
function moonkale_messages(g, store)
    at = Dict((g.factors[e.factor].name, e.channel) => i for (i, e) in enumerate(g.edges))
    out = Tuple{String,String}[]
    for (factor, channel, to_factor, to_variable, n) in moonkale_wires
        for (key, messages) in ((to_factor, store.to_factor), (to_variable, store.to_variable))
            moonkale_try(key) do
                fields = String[]
                for (name, i) in moonkale_replicas(factor, n)
                    message = messages[at[(name, channel)]]
                    message === nothing && continue
                    q = moonkale_message(message.belief)
                    q === nothing && continue
                    push!(fields, "\"mean$i\":" * moonkale_number(q[1]) * ",\"var$i\":" * moonkale_number(q[2]))
                end
                isempty(fields) || push!(out, (key, "{" * join(fields, ",") * "}"))
            end
        end
    end
    out
end

# Each factor's part of the Bethe free energy. Early sweeps have none yet.
function moonkale_energies(g, store, ps, st)
    nodes = Dict(f.name => f for f in g.factors)
    out = Tuple{String,String}[]
    for (factor, id, n) in moonkale_factors
        delete!(moonkale_no_energy, id)
        fields = String[]
        for (name, i) in moonkale_replicas(factor, n)
            try
                f = nodes[name]
                if uses_cavity(f.factor) && !all(e -> absorbs(g.edges[e].direction), edges_of_factor(g, f.id))
                    error("one of its wires only sends to the variable, and Mycelium defines no energy then")
                end
                key = parameter_key(f)
                F, _ = local_free_energy(f.factor, messages_into(store, g, f.id), get(ps, key, NamedTuple()), get(st, key, NamedTuple()))
                E = LenticulumCore.scalarise(LenticulumCore.scalarisation(f.factor), F)
                push!(fields, "\"energy$i\":" * moonkale_number(E))
            catch err
                err isa InterruptException && rethrow()
                moonkale_no_energy[id] = err
            end
        end
        isempty(fields) || push!(out, (id, "{" * join(fields, ",") * "}"))
    end
    out
end

# One step: the variables' marginals, then as many energies and changed
# messages as the line holds (Moonkale drops a line past 1 MiB whole).
function moonkale_step(n, nodes, g, store, ps, st)
    energies = Tuple{String,String}[]
    moonkale_try(:energies) do
        append!(energies, moonkale_energies(g, store, ps, st))
    end
    messages = Tuple{String,String}[]
    moonkale_try(:messages) do
        append!(messages, moonkale_messages(g, store))
    end
    room = STEP_BYTES - sum(x -> ncodeunits(x) + 1, nodes; init = 0)
    left = 0
    for (id, value) in energies
        entry = "\"" * id * "\":" * value
        if ncodeunits(entry) < room
            room -= ncodeunits(entry) + 1
            push!(nodes, entry)
        else
            left += 1
        end
    end
    edges = String[]
    for (key, value) in messages
        get(moonkale_sent, key, "") == value && continue
        entry = "\"" * key * "\":" * value
        if ncodeunits(entry) < room
            room -= ncodeunits(entry) + 1
            push!(edges, entry)
            moonkale_sent[key] = value
        else
            left += 1
        end
    end
    left == 0 || @warn "Moonkale: a step is full, $left energies and messages are left out" maxlog = 1
    said = isempty(edges) ? "" : ",\"edges\":{" * join(edges, ",") * "}"
    moonkale_send("step", ",\"n\":$n,\"nodes\":{" * join(nodes, ",") * "}" * said)
end

"#;

/// The factor and its edges, inside the graph or plate builder `to`.
fn statements(
    text: &mut String,
    to: &str,
    indent: &str,
    f: &Factor,
    vars: &BTreeMap<&str, Var>,
) -> Result<(), String> {
    let b = f.block;
    let call = match f.kind {
        "prior" => format!(
            "GaussianPrior(:x, {}, {})",
            number(b, "mean", "0.0")?,
            number(b, "variance", "1.0")?
        ),
        "linear" => format!(
            "GaussianFactor(1 => 1; noise = {}, init_weight = (rng, o, i) -> fill({}, o, i), init_bias = (rng, o) -> fill({}, o))",
            number(b, "noise", "0.1")?,
            number(b, "A", "1.0")?,
            number(b, "b", "0.0")?
        ),
        "sum" => "SumFactor(:z, (:x, :y), 1)".into(),
        other => return Err(format!("unknown factor {other}")),
    };
    text.push_str(&format!("{indent}factor!({to}, :{}, {call})\n", f.name));
    for (channel, var, direction) in &f.wires {
        let direction = match direction {
            Some(Direction::Emitting) => "; direction = Emitting()",
            Some(Direction::Absorbing) => "; direction = Absorbing()",
            None => "",
        };
        text.push_str(&format!(
            "{indent}connect!({to}, :{}, :{channel}, :{}{direction})\n",
            f.name, vars[var].name
        ));
    }
    Ok(())
}

/// An observed variable carries its value as a factor of its own.
fn data_factor(text: &mut String, to: &str, indent: &str, var: &str, value: &str) {
    text.push_str(&format!(
        "{indent}factor!({to}, :moonkale_data_{var}, DataFactor(:value, [{value}]))\n"
    ));
    text.push_str(&format!(
        "{indent}connect!({to}, :moonkale_data_{var}, :value, :{var}; direction = Emitting())\n"
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use moonkale_ext_api::flow::{validate, Wire};

    fn block(id: &str, kind: &str, params: &[(&str, &str)]) -> Block {
        Block {
            id: id.into(),
            kind: format!("lenticulum/{kind}"),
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

    /// x0 ~ N(0, 1) → x1 = 2 x0 + 1 ± 0.1 → y = x1 ± 0.5, y observed.
    pub(super) fn chain() -> Flow {
        let mut f = Flow::new();
        f.blocks = vec![
            block("p", "prior", &[]),
            block("x0", "variable", &[("name", "x0")]),
            block("m", "linear", &[("A", "2"), ("b", "1"), ("noise", "0.1")]),
            block("x1", "variable", &[("name", "x1")]),
            block("s", "linear", &[("noise", "0.5")]),
            block("y", "variable", &[("name", "y"), ("data", "1.2")]),
        ];
        f.wires = vec![
            wire("w1", "p", "x", "x0", "x"),
            wire("w2", "x0", "x", "m", "x"),
            wire("w3", "m", "y", "x1", "x"),
            wire("w4", "x1", "x", "s", "x"),
            wire("w5", "s", "y", "y", "x"),
        ];
        f
    }

    #[test]
    fn a_chain_generates_its_graph_and_its_data() {
        let lib = crate::lenticulum::library();
        let f = chain();
        assert_eq!(validate(&f, std::slice::from_ref(&lib)), vec![]);
        let out = generate(&f, &lib).expect("generates");
        assert_eq!(out.file_name, "model.jl");
        for line in [
            "factor!(b, :prior_1, GaussianPrior(:x, 0.0, 1.0))\n",
            "connect!(b, :prior_1, :x, :x0)\n",
            "connect!(b, :linear_1, :x, :x0)\n",
            "connect!(b, :linear_1, :y, :x1)\n",
            "factor!(b, :moonkale_data_y, DataFactor(:value, [1.2]))\n",
            "push!(nodes, \"\\\"x1\\\":\" * moonkale_posterior(m[:x1]))\n",
        ] {
            assert!(out.text.contains(line), "{line}\n{}", out.text);
        }
        // The observed variable sends nothing.
        assert!(!out.text.contains("m[:y]"), "{}", out.text);
    }

    #[test]
    fn a_direction_reaches_the_edge() {
        let lib = crate::lenticulum::library();
        let mut f = chain();
        f.wires[2].direction = Some(Direction::Emitting);
        let out = generate(&f, &lib).unwrap();
        assert!(
            out.text
                .contains("connect!(b, :linear_1, :y, :x1; direction = Emitting())\n"),
            "{}",
            out.text
        );
    }

    #[test]
    fn the_program_sends_an_energy_per_factor_and_the_messages_on_each_wire() {
        let lib = crate::lenticulum::library();
        let text = generate(&chain(), &lib).unwrap().text;
        for line in [
            "    (\"linear_1\", :x, \"x0>m\", \"m>x0\", 0),\n",
            "    (\"linear_1\", :y, \"x1>m\", \"m>x1\", 0),\n",
            "    (\"linear_1\", \"m\", 0),\n",
            "function moonkale_try(write, name)\n",
            "        moonkale_step(n, nodes, g, cache.store, ps, st)\n",
        ] {
            assert!(text.contains(line), "{line}\n{text}");
        }
        // The data factor is no block: nothing of it is shown.
        assert!(!text.contains("(\"moonkale_data"), "{text}");
    }

    #[test]
    fn two_wires_between_the_same_blocks_are_told_apart_by_channel() {
        let lib = crate::lenticulum::library();
        let mut f = chain();
        f.blocks[2] = block("m", "sum", &[]);
        f.wires[1] = wire("w2", "x0", "x", "m", "x");
        f.wires[2] = wire("w3", "m", "z", "x1", "x");
        f.wires.push(wire("w6", "x0", "x", "m", "y"));
        let text = generate(&f, &lib).unwrap().text;
        for line in [
            "(\"sum_1\", :x, \"x0>m#x\", \"m#x>x0\", 0),\n",
            "(\"sum_1\", :y, \"x0>m#y\", \"m#y>x0\", 0),\n",
            // Alone between its blocks, a wire needs no channel.
            "(\"sum_1\", :z, \"x1>m\", \"m>x1\", 0),\n",
        ] {
            assert!(text.contains(line), "{line}\n{text}");
        }
    }

    #[test]
    fn a_large_plate_sends_no_values_and_an_odd_id_stays_out_of_the_program() {
        let lib = crate::lenticulum::library();
        let mut f = plated();
        f.blocks[3]
            .params
            .insert("data".into(), "1, ".repeat(REPLICAS + 1));
        let text = generate(&f, &lib).unwrap().text;
        assert!(
            text.contains(&format!("in a plate of {}, more than", REPLICAS + 1)),
            "{text}"
        );
        assert!(!text.contains("(\"linear_1\""), "{text}");
        // A block id is data: one that could be code is left out.
        let mut f = chain();
        let hostile = "m\")); run(`id`); #$(x)";
        f.blocks[2].id = hostile.into();
        f.wires[1].to_block = hostile.into();
        f.wires[2].from_block = hostile.into();
        let text = generate(&f, &lib).unwrap().text;
        assert!(!text.contains("run(`id`)"), "{text}");
    }

    /// μ with a prior; three observations of it in a plate.
    pub(super) fn plated() -> Flow {
        let mut f = Flow::new();
        f.blocks = vec![
            block("p", "prior", &[("variance", "10")]),
            block("mu", "variable", &[("name", "μ")]),
            block("l", "linear", &[("noise", "1")]),
            block("y", "variable", &[("name", "y"), ("data", "1, 2, 3")]),
        ];
        for b in &mut f.blocks[2..] {
            b.plate = Some("pl".into());
        }
        f.plates = vec![Plate {
            id: "pl".into(),
            index: "i".into(),
            size: String::new(),
            parent: None,
        }];
        f.wires = vec![
            wire("w1", "p", "x", "mu", "x"),
            wire("w2", "mu", "x", "l", "x"),
            wire("w3", "l", "y", "y", "x"),
        ];
        f
    }

    #[test]
    fn a_plate_is_lenticulums_plate_as_long_as_its_data() {
        let lib = crate::lenticulum::library();
        let out = generate(&plated(), &lib).unwrap();
        for line in [
            "data_y = [1.0, 2.0, 3.0]\n",
            "plate!(b, :plate_1, 3) do p, i\n",
            "    variable!(p, :y)\n",
            "    connect!(p, :linear_1, :x, :μ)\n",
            "    factor!(p, :moonkale_data_y, DataFactor(:value, [data_y[i]]))\n",
        ] {
            assert!(out.text.contains(line), "{line}\n{}", out.text);
        }
    }

    #[test]
    fn what_cannot_run_is_refused_by_name() {
        let lib = crate::lenticulum::library();
        let mut open = chain();
        open.wires.pop();
        assert!(generate(&open, &lib)
            .unwrap_err()
            .contains("channel y of s"));
        let mut many = chain();
        many.blocks[5].params.insert("data".into(), "1, 2".into());
        assert!(generate(&many, &lib).unwrap_err().contains("plate"));
        let mut outside = plated();
        outside.blocks[2].plate = None;
        assert!(generate(&outside, &lib)
            .unwrap_err()
            .contains("move the factor into the plate"));
        let mut hostile = chain();
        hostile.blocks[5]
            .params
            .insert("data".into(), "1); run(`id`".into());
        assert!(generate(&hostile, &lib).is_err());
    }

    #[test]
    fn a_run_that_does_not_converge_says_so() {
        let lib = crate::lenticulum::library();
        let text = generate(&chain(), &lib).unwrap().text;
        assert!(
            text.contains("        converged = report.converged\n"),
            "{text}"
        );
        assert!(
            text.contains("converged || println(\"not converged after 200 sweeps"),
            "{text}"
        );
        assert!(text.contains(r#"\"message\":\"not converged"#), "{text}");
    }

    /// Variables, factors and plates are separate names to Lenticulum
    /// (tried with real runs), so a variable may be called like a factor;
    /// a Julia keyword may not, as `:end` is no name in an index.
    #[test]
    fn a_variable_may_share_a_factors_name_but_not_be_a_keyword() {
        let lib = crate::lenticulum::library();
        let mut f = chain();
        f.blocks[1].params.insert("name".into(), "prior_1".into());
        let text = generate(&f, &lib).unwrap().text;
        assert!(
            text.contains("connect!(b, :prior_1, :x, :prior_1)\n"),
            "{text}"
        );
        f.blocks[1].params.insert("name".into(), "end".into());
        assert!(generate(&f, &lib).unwrap_err().contains("\"end\""));
    }
}
