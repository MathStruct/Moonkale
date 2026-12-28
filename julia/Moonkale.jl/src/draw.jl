# A factor graph built in Julia, written as a Moonkale flow (`*.flow.json`) that the flow editor
# opens with its Lenticulum library (Moonkale's LT-04).
#
# This file knows no Julia package: it takes a `Drawing`, a plain description of a graph, folds its
# plates and writes it. `ext/MoonkaleMyceliumExt.jl` makes a `Drawing` of a Mycelium graph, and
# `ext/MoonkaleLenticulumExt.jl` says which Lenticulum factor is which block.

"""
    Block(kind; params = [], pins = Dict(), why = "", value = nothing)

How one factor is drawn: the block `kind` of the flow, its parameters as text, and the pin each of
the factor's channels goes to (a channel not named keeps its own name). A `kind` outside
`lenticulum/` is a factor the library cannot draw; `why` says why. `value` is the number of a data
factor, which is not a block: it becomes its variable's `data`.
"""
struct Block
    kind::String
    params::Vector{Pair{Symbol,String}}
    pins::Dict{Symbol,String}
    why::String
    value::Union{Nothing,String}
end
Block(kind; params = Pair{Symbol,String}[], pins = Dict{Symbol,String}(), why = "", value = nothing) =
    Block(kind, params, pins, why, value)

"A number as the flow holds it (`0.5`, not `1//2`)."
text_of(x::Real) = string(x isa AbstractFloat ? x : Float64(x))

struct DrawFactor
    name::String
    block::Block
end

"`direction` is `\"\"` (both ways), `\"emitting\"` or `\"absorbing\"`, seen from the factor."
struct DrawEdge
    factor::Int
    channel::Symbol
    variable::Int
    direction::String
end

"A plate as Mycelium records it: the ids of each replica's nodes and edges, one column a replica."
struct DrawPlate
    name::String
    variables::Matrix{Int}
    factors::Matrix{Int}
    edges::Matrix{Int}
end

"A factor graph to draw: variables by name, factors, edges and plates, all by index."
struct Drawing
    variables::Vector{String}
    factors::Vector{DrawFactor}
    edges::Vector{DrawEdge}
    plates::Vector{DrawPlate}
    notes::Vector{Pair{String,String}}
end

"""
    draw_factor(factor, name, ps) -> (Block, note)

The block that stands for a factor, and what it does not say (`""`: nothing). `ps` are the
factor's parameters, or `nothing`. A factor without a method is drawn as unknown.
"""
draw_factor(factor, name, ps) =
    (Block("mycelium/$(nameof(typeof(factor)))"; why = "Moonkale's library has no block for it"), "")

"""
    drawing(graph; ps = nothing) -> Drawing

What [`write_flow`](@ref) writes of `graph`. Methods come with the packages that have graphs:
load `Mycelium` (and `Lenticulum`, for its factors).
"""
drawing(graph; ps = nothing) =
    throw(ArgumentError("Moonkale cannot draw a $(typeof(graph)); load Mycelium and give it a Mycelium.FactorGraph"))
drawing(d::Drawing; ps = nothing) = d

"""
    write_flow(path, graph; ps = nothing) -> (not_drawn, notes)

Writes `graph` (a `Mycelium.FactorGraph`) as a flow that Moonkale opens with its Lenticulum
library: variables, factors, wires and directions, with each plate drawn once. `path` ends in
`.flow.json`. `ps` are the graph's parameters, from which a linear factor's `A` and `b` are read;
without them they are what the factor starts with.

Nothing is left out. A factor the library cannot draw is a block named after its Julia type, which
the editor marks as unknown; `not_drawn` lists these, `name => why`. `notes` lists what else the
flow does not say. Both are also warned.

```julia
using Moonkale, Mycelium, Lenticulum
Moonkale.write_flow("chain.flow.json", g; ps)
```
"""
function write_flow(path::AbstractString, graph; ps = nothing)
    endswith(path, ".flow.json") || throw(ArgumentError("a flow file ends in .flow.json: $path"))
    text, not_drawn, notes = flow_text(drawing(graph; ps))
    write(path, text)
    isempty(not_drawn) || @warn "Moonkale cannot draw these factors; they are in the flow as unknown blocks" not_drawn
    isempty(notes) || @warn "The flow does not say everything about the graph" notes
    (; not_drawn, notes)
end

# A block of the flow, before it has a place. `key` is "v" or "f" and the node's index.
mutable struct Placed
    const key::Tuple{Char,Int}
    const id::String
    const kind::String
    const params::Vector{Pair{Symbol,String}}
    const plate::String
    x::Int
    y::Int
end

"The name a replica `x[2]` was declared with, `x`."
template_name(name, i) = chopsuffix(name, "[$i]")

"Why the plate cannot be drawn once, or `nothing` if it can."
function unfoldable(d::Drawing, p::DrawPlate, data)
    rows_v, n = size(p.variables)
    variables, factors, edges = Set(p.variables), Set(p.factors), Set(p.edges)
    for (i, e) in enumerate(d.edges)
        (e.variable in variables || e.factor in factors) && !(i in edges) &&
            return "an edge added outside the plate reaches into it"
    end
    for row in axes(p.factors, 1)
        first_block = d.factors[p.factors[row, 1]].block
        for i in 2:n
            b = d.factors[p.factors[row, i]].block
            (b.kind == first_block.kind && b.params == first_block.params && b.pins == first_block.pins &&
             isnothing(b.value) == isnothing(first_block.value)) ||
                return "its replicas do not have the same factors"
        end
    end
    # Each edge of the first replica goes the same way in the others.
    for row in axes(p.edges, 1)
        a = d.edges[p.edges[row, 1]]
        k = findfirst(==(a.factor), p.factors[:, 1])
        j = findfirst(==(a.variable), p.variables[:, 1])
        for i in 2:n
            b = d.edges[p.edges[row, i]]
            (k !== nothing && b.factor == p.factors[k, i] && b.channel == a.channel &&
             b.direction == a.direction &&
             b.variable == (j === nothing ? a.variable : p.variables[j, i])) ||
                return "its replicas are not connected alike"
        end
    end
    for row in 1:rows_v
        length(unique(haskey(data, p.variables[row, i]) for i in 1:n)) == 1 ||
            return "only some replicas of a variable are observed"
    end
    nothing
end

# Which data factors become their variable's `data`: the only one on it, with one number, and in the
# same plate as the variable. The others stay factors.
function observed(d::Drawing)
    plate_of_factor = Dict(f => k for (k, p) in enumerate(d.plates) for f in p.factors)
    plate_of_variable = Dict(v => k for (k, p) in enumerate(d.plates) for v in p.variables)
    count_edges = Dict{Int,Int}()
    for e in d.edges
        count_edges[e.factor] = get(count_edges, e.factor, 0) + 1
    end
    on_variable = Dict{Int,Vector{Int}}()
    for e in d.edges
        b = d.factors[e.factor].block
        b.value === nothing && continue
        push!(get!(on_variable, e.variable, Int[]), e.factor)
    end
    data = Dict{Int,Int}() # variable => data factor
    for (v, fs) in on_variable
        f = first(fs)
        if length(fs) == 1 && count_edges[f] == 1 && get(plate_of_factor, f, 0) == get(plate_of_variable, v, 0)
            data[v] = f
        end
    end
    data
end

"The text of the flow, the factors it cannot draw and what else it does not say."
function flow_text(d::Drawing)
    notes = copy(d.notes)
    data = observed(d)

    # The plates that can be drawn once. The first replica stands for all of them.
    folded = DrawPlate[]
    hidden_v, hidden_f, hidden_e = Set{Int}(), Set{Int}(), Set{Int}()
    plate_v, plate_f = Dict{Int,String}(), Dict{Int,String}()
    names = copy(d.variables)
    factor_names = [f.name for f in d.factors]
    # A variable is drawn with every replica's number.
    values = Dict(v => d.factors[f].block.value for (v, f) in data)
    for p in d.plates
        why = unfoldable(d, p, data)
        if why !== nothing
            push!(notes, p.name => "the plate is drawn replica by replica: $why")
            continue
        end
        push!(folded, p)
        id = "plate_$(length(folded))"
        n = size(p.variables, 2)
        for row in axes(p.variables, 1)
            v = p.variables[row, 1]
            names[v] = template_name(names[v], 1)
            plate_v[v] = id
            union!(hidden_v, p.variables[row, 2:n])
            haskey(values, v) && (values[v] = join((values[p.variables[row, i]] for i in 1:n), ", "))
        end
        for row in axes(p.factors, 1)
            f = p.factors[row, 1]
            # What is noted of every replica alike is said once.
            replicas = [factor_names[p.factors[row, i]] for i in 1:n]
            said = [[last(note) for note in notes if first(note) == r] for r in replicas]
            factor_names[f] = template_name(factor_names[f], 1)
            if allequal(said)
                filter!(note -> !(first(note) in replicas), notes)
                append!(notes, [factor_names[f] => text for text in unique(said[1])])
            end
            plate_f[f] = id
            union!(hidden_f, p.factors[row, 2:n])
        end
        union!(hidden_e, p.edges[:, 2:n])
    end

    # A data factor that became data is no block and has no wire.
    absorbed = Set(Base.values(data))
    undrawn_data = Set(i for (i, f) in enumerate(d.factors) if f.block.value !== nothing && !(i in absorbed))

    blocks = Placed[]
    for v in eachindex(d.variables)
        v in hidden_v && continue
        params = [:name => names[v]]
        haskey(values, v) && push!(params, :data => values[v])
        push!(blocks, Placed(('v', v), "v$v", "lenticulum/variable", params, get(plate_v, v, ""), 0, 0))
    end
    not_drawn = Pair{String,String}[]
    for (i, f) in enumerate(d.factors)
        (i in hidden_f || i in absorbed) && continue
        b = f.block
        kind, params, why = b.kind, b.params, b.why
        if i in undrawn_data
            kind, why = "mycelium/DataFactor", "it is not the one number observed on a variable of its plate"
            params = Pair{Symbol,String}[]
        end
        if !startswith(kind, "lenticulum/")
            push!(not_drawn, factor_names[i] => why)
            params = [:name => factor_names[i], :why => why]
        end
        push!(blocks, Placed(('f', i), "f$i", kind, params, get(plate_f, i, ""), 0, 0))
    end
    wires = NamedTuple[]
    links = Tuple{Int,Int}[] # factor, variable
    for (i, e) in enumerate(d.edges)
        (i in hidden_e || e.factor in absorbed) && continue
        block = d.factors[e.factor].block
        pin = e.factor in undrawn_data ? string(e.channel) : get(block.pins, e.channel, string(e.channel))
        # From the variable, so that no wires can make a directed cycle.
        wire = (id = "w$i", from_block = "v$(e.variable)", from_port = "x", to_block = "f$(e.factor)", to_port = pin)
        # Only a factor the library knows has wires with a direction.
        directed = e.direction != "" && startswith(block.kind, "lenticulum/")
        push!(wires, directed ? (; wire..., direction = e.direction) : wire)
        e.direction != "" && !directed &&
            push!(notes, factor_names[e.factor] => "channel $(e.channel) is $(e.direction) only")
        push!(links, (e.factor, e.variable))
    end

    place!(blocks, links)

    io = IOBuffer()
    print(io, "{\n  \"version\": 1,\n  \"blocks\": [")
    for (k, b) in enumerate(blocks)
        print(io, k == 1 ? "\n    " : ",\n    ")
        block = (id = b.id, kind = b.kind, x = b.x, y = b.y, params = (; b.params...))
        json(io, b.plate == "" ? block : (; block..., plate = b.plate))
    end
    print(io, "\n  ],\n  \"wires\": [")
    for (k, w) in enumerate(wires)
        print(io, k == 1 ? "\n    " : ",\n    ")
        json(io, w)
    end
    print(io, "\n  ],\n  \"subflows\": []")
    if !isempty(folded)
        print(io, ",\n  \"plates\": [")
        for (k, p) in enumerate(folded)
            print(io, k == 1 ? "\n    " : ",\n    ")
            json(io, (id = "plate_$k", index = "i", size = string(size(p.variables, 2))))
        end
        print(io, "\n  ]")
    end
    print(io, "\n}\n")
    (String(take!(io)), not_drawn, notes)
end

# Columns by distance along the wires, from the first factor with one wire of each connected part
# (a prior, usually); a plate's blocks stand below the others, so that its hull holds only them.
function place!(blocks, links)
    index = Dict(b.key => k for (k, b) in enumerate(blocks))
    next = [Int[] for _ in blocks]
    for (f, v) in links
        a, b = index[('f', f)], index[('v', v)]
        push!(next[a], b)
        push!(next[b], a)
    end
    column = fill(-1, length(blocks))
    starts = sort(eachindex(blocks); by = k -> (!(blocks[k].key[1] == 'f' && length(next[k]) == 1), blocks[k].plate != "", k))
    for start in starts
        column[start] >= 0 && continue
        column[start] = 0
        queue = [start]
        while !isempty(queue)
            k = popfirst!(queue)
            for j in next[k]
                column[j] >= 0 && continue
                column[j] = column[k] + 1
                push!(queue, j)
            end
        end
    end
    top = 80
    for plate in unique(b.plate for b in sort(blocks; by = b -> b.plate))
        used = Dict{Int,Int}()
        for (k, b) in enumerate(blocks)
            b.plate == plate || continue
            row = get(used, column[k], 0)
            used[column[k]] = row + 1
            b.x = 80 + 140 * column[k]
            b.y = top + 100 * row
        end
        top += 100 * maximum(Base.values(used); init = 0) + 60
    end
end
