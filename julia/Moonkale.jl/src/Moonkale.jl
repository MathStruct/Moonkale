"""
Lets [Moonkale](https://github.com/MathStruct/Moonkale) watch a model while it runs.

```julia
using Moonkale

Moonkale.watch(kind = "rxinfer", title = "chain", seed = 7) do run
    for n in 1:100
        # … one step of the model …
        Moonkale.step!(run, n; scalars = (free_energy = F,), nodes = Dict("x" => (mean = m, var = v)))
    end
end
```

A run writes one JSON object a line to standard output, between whatever else the program
prints. The lines are Moonkale's ADR-0035. It needs only Julia's standard library.

A graph built in Julia is drawn in Moonkale's flow editor with [`write_flow`](@ref).
"""
module Moonkale

using SHA: sha256

const VERSION_OF_LINES = 1

"A run that Moonkale watches: see [`start`](@ref) and [`watch`](@ref)."
mutable struct Run
    const io::IO
    const lock::ReentrantLock
    last::Int
    over::Bool
end

# --- JSON, only what the lines need ---

json(io::IO, x::Bool) = print(io, x)
json(io::IO, x::Integer) = print(io, x)
json(io::IO, ::Nothing) = print(io, "null")
json(io::IO, ::Missing) = print(io, "null")
json(io::IO, x::Union{Symbol,VersionNumber,AbstractChar}) = json(io, string(x))

# JSON has no NaN and no infinity; Moonkale reads these as "no number".
function json(io::IO, x::Real)
    y = Float64(x)
    isfinite(y) ? print(io, y) : print(io, isnan(y) ? "\"NaN\"" : y > 0 ? "\"Inf\"" : "\"-Inf\"")
end

function json(io::IO, x::AbstractString)
    print(io, '"')
    for c in x
        if c == '"' || c == '\\'
            print(io, '\\', c)
        elseif !isvalid(c)
            print(io, '\ufffd')
        elseif c < ' '
            print(io, "\\u", string(UInt32(c), base = 16, pad = 4))
        else
            print(io, c)
        end
    end
    print(io, '"')
end

function json(io::IO, x::Union{AbstractVector,Tuple})
    print(io, '[')
    for (i, value) in enumerate(x)
        i == 1 || print(io, ',')
        json(io, value)
    end
    print(io, ']')
end

function json(io::IO, x::Union{AbstractDict,NamedTuple})
    print(io, '{')
    for (i, (key, value)) in enumerate(pairs(x))
        i == 1 || print(io, ',')
        json(io, string(key))
        print(io, ':')
        json(io, value)
    end
    print(io, '}')
end

json(::IO, x) = throw(ArgumentError("Moonkale cannot send a $(typeof(x))"))

# The whole line is made first, so that an error in it writes nothing.
function send(run::Run, tag::String, fields)
    line = IOBuffer()
    print(line, "{\"moonkale\":\"", tag, '"')
    for (key, value) in fields
        print(line, ",\"", key, "\":")
        json(line, value)
    end
    print(line, "}\n")
    lock(run.lock) do
        write(run.io, take!(line))
        flush(run.io)
    end
    nothing
end

# --- What a program calls ---

"""
    start(; kind, title = "", params = (;), seed = nothing, model = nothing, io = stdout)

Begins a run. `kind` says what runs (`"rxinfer"`, `"lux"`), `params` what it was started with
(never a password: Moonkale keeps them), `model` is the content hash of the model. End it with
[`finish!`](@ref) or [`fail!`](@ref), or use [`watch`](@ref), which does that.
"""
function start(; kind, title = "", params = (;), seed = nothing, model = nothing, io::IO = stdout)
    run = Run(io, ReentrantLock(), 0, false)
    fields = Pair{String,Any}["v"=>VERSION_OF_LINES, "kind"=>string(kind), "title"=>string(title)]
    isempty(params) || push!(fields, "params" => params)
    seed === nothing || push!(fields, "seed" => seed)
    model === nothing || push!(fields, "model" => string(model))
    push!(fields, "environment" => environment())
    send(run, "start", fields)
    run
end

function environment()
    found = Dict("julia" => string(VERSION))
    project = Base.active_project()
    if project !== nothing
        for name in ("Manifest-v$(VERSION.major).$(VERSION.minor).toml", "Manifest.toml")
            path = joinpath(dirname(project), name)
            if isfile(path)
                # Names the state of the packages; two runs with the same one had the same.
                found["Manifest.toml"] = bytes2hex(sha256(read(path)))
                break
            end
        end
    end
    found
end

"""
    step!(run, n; scalars = (;), nodes = (;), edges = (;))

Says what changed at step `n`, which never goes back. `scalars` are numbers of the whole run,
`nodes` go by the id of the block in the flow, `edges` by `"from>to"`:

```julia
step!(run, 3; scalars = (loss = 0.2,), nodes = Dict("x" => (mean = 1.0, var = 0.1)))
```

Every call writes a line at once. In a tight loop, call it for every tenth or hundredth step.
"""
function step!(run::Run, n::Integer; scalars = (;), nodes = (;), edges = (;))
    n >= run.last || throw(ArgumentError("step $n after step $(run.last)"))
    fields = Pair{String,Any}["n"=>n]
    for (name, values) in ("scalars" => scalars, "nodes" => nodes, "edges" => edges)
        isempty(values) || push!(fields, name => values)
    end
    send(run, "step", fields)
    run.last = n
    nothing
end

"""
    output!(run, path; name = basename(path), kind = "file")

Names a file the run has written. `kind` is free text: `"checkpoint"`, `"table"`, `"figure"`.
"""
output!(run::Run, path; name = basename(path), kind = "file") =
    send(run, "output", ["name" => string(name), "kind" => string(kind), "path" => string(path)])

"Ends a run that went well."
finish!(run::Run) = close!(run, true, "")

"Ends a run that did not."
fail!(run::Run, why) = close!(run, false, why isa Exception ? sprint(showerror, why) : string(why))

function close!(run::Run, ok::Bool, message::String)
    run.over && return nothing
    run.over = true
    send(run, "end", ok ? ["ok" => true] : ["ok" => false, "message" => first(message, 10_000)])
end

"""
    watch(f; kind, …)

Calls `f(run)` and ends the run: well, or with the error, which is thrown on. The options are
those of [`start`](@ref). Returns what `f` returns.
"""
function watch(f; options...)
    run = start(; options...)
    result = try
        f(run)
    catch error
        fail!(run, error)
        rethrow()
    end
    finish!(run)
    result
end

include("draw.jl")

end
