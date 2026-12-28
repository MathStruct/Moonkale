# Flows of real graphs. It needs Mycelium and Lenticulum, which are not registered, so
# `Pkg.test()` runs it only where they are installed; see julia/README.md.
using Test, Moonkale

include("graphs.jl")

# `MOONKALE_WRITE_FIXTURES=1` writes the committed flows anew.
function as_committed(name, g)
    path = joinpath(mktempdir(), "$name.flow.json")
    out = Moonkale.write_flow(path, g)
    committed = joinpath(@__DIR__, "fixtures", "$name.flow.json")
    haskey(ENV, "MOONKALE_WRITE_FIXTURES") && cp(path, committed; force = true)
    @test read(path, String) == read(committed, String)
    out
end

@testset "flows of Mycelium graphs" begin
    out = as_committed("plated", plated())
    @test isempty(out.not_drawn) && isempty(out.notes)

    out = @test_logs (:warn, r"cannot draw") match_mode = :any as_committed("mixed", mixed())
    @test first.(out.not_drawn) == ["curve", "weighted"]

    @testset "parameters come from ps" begin
        g = plated()
        ps, _ = Mycelium.LuxCore.setup(Lenticulum.Random.Xoshiro(0), g)
        ps.seen.A[1] = 5.0
        text = Moonkale.flow_text(Moonkale.drawing(g; ps))[1]
        @test occursin("\"A\":\"5.0\"", text)
    end

    @testset "random starting values are said to be so" begin
        b = GraphBuilder()
        variable!(b, :x)
        variable!(b, :y)
        factor!(b, :f, GaussianFactor(1 => 1))
        connect!(b, :f, :x, :x)
        connect!(b, :f, :y, :y)
        notes = Moonkale.drawing(build(b)).notes
        @test first(only(notes)) == "f"
    end

    @testset "what a block cannot say" begin
        b = GraphBuilder()
        variable!(b, :x)
        variable!(b, :v)
        factor!(b, :p, GaussianPrior(:x, 0.0, 1.0); rule = MeanField())
        connect!(b, :p, :x, :x)
        factor!(b, :vector, GaussianPrior(:x, zeros(2), [1.0 0.0; 0.0 1.0]))
        connect!(b, :vector, :x, :v)
        d = Moonkale.drawing(build(b))
        @test first.(d.notes) == ["p"]
        @test Moonkale.flow_text(d)[2] == ["vector" => "its variable is a vector of 2"]
    end
end
