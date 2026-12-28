# A Mycelium factor graph as a `Moonkale.Drawing`: its structure and its data. Which block a factor
# is comes from `Moonkale.draw_factor`, whose methods for Lenticulum's factors are in
# `MoonkaleLenticulumExt.jl`.
module MoonkaleMyceliumExt

using Moonkale: Moonkale, Block, DrawEdge, DrawFactor, DrawPlate, Drawing
using Mycelium

# A number as it is written into the flow, `nothing` if it is not one number.
number(x::Real) = isfinite(x) ? Moonkale.text_of(x) : nothing
number(x::AbstractVector) = length(x) == 1 ? number(only(x)) : nothing
number(_) = nothing

function Moonkale.draw_factor(f::Mycelium.DataFactor, _, _)
    value = number(f.value)
    value === nothing && return Block("mycelium/DataFactor"; why = "its data is not one finite number"), ""
    Block("data"; value), ""
end

direction(::Mycelium.Bidirectional) = ""
direction(::Mycelium.Emitting) = "emitting"
direction(::Mycelium.Absorbing) = "absorbing"

function Moonkale.drawing(g::Mycelium.FactorGraph; ps = nothing)
    notes = Pair{String,String}[]
    factors = map(g.factors) do node
        name = string(node.name)
        key = node.params
        own = ps === nothing || !haskey(ps, key) ? nothing : ps[key]
        block, note = Moonkale.draw_factor(node.factor, node.name, own)
        note == "" || push!(notes, name => note)
        node.rule isa Mycelium.BeliefPropagation ||
            push!(notes, name => "its message rule is $(nameof(typeof(node.rule))), not belief propagation")
        isempty(node.freeze) || push!(notes, name => "parameters are frozen")
        DrawFactor(name, block)
    end
    edges = map(g.edges) do e
        e.detach && push!(notes, string(g.factors[e.factor].name) => "channel $(e.channel) is detached")
        DrawEdge(e.factor, e.channel, e.variable, direction(e.direction))
    end
    plates = map(g.plates) do p
        isone(p.weight) || push!(notes, string(p.name) => "the plate has the weight $(p.weight)")
        DrawPlate(string(p.name), p.variables, p.factors, p.edges)
    end
    Drawing([string(v.name) for v in g.variables], factors, edges, plates, notes)
end

end
