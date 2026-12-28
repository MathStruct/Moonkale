using Test, Moonkale

"The lines that `f(io)` writes."
lines(f) = (io = IOBuffer(); f(io); split(String(take!(io)), '\n'; keepempty = false))
json(x) = sprint(Moonkale.json, x)

@testset "Moonkale" begin
    @testset "values" begin
        @test json(1.0e-7) == "1.0e-7"
        @test json(2.5f0) == "2.5"
        @test json(1 // 4) == "0.25"
        @test json(π) == "3.141592653589793"
        @test json([NaN, Inf, -Inf]) == "[\"NaN\",\"Inf\",\"-Inf\"]"
        @test json("a\"b\\c\nθ😀") == "\"a\\\"b\\\\c\\u000aθ😀\""
        @test json("bad \xff") == "\"bad \ufffd\""
        @test json((a = 1, b = nothing, c = :x, d = true)) == "{\"a\":1,\"b\":null,\"c\":\"x\",\"d\":true}"
        @test json(Dict("x" => (mean = 1,))) == "{\"x\":{\"mean\":1}}"
        @test_throws ArgumentError json(1 + 2im)
    end

    @testset "a run" begin
        got = lines() do io
            result = Moonkale.watch(kind = "test", title = "a", params = (rate = 0.1,), seed = 7, io = io) do run
                Moonkale.step!(run, 0; scalars = (loss = 1,))
                Moonkale.step!(run, 1; nodes = Dict("x" => (mean = 0.5,)), edges = Dict("f>x" => (mean = 0.1,)))
                Moonkale.output!(run, "out/p.csv"; kind = "table")
                :result
            end
            @test result === :result
        end
        @test startswith(got[1], "{\"moonkale\":\"start\",\"v\":1,\"kind\":\"test\",\"title\":\"a\",\"params\":{\"rate\":0.1},\"seed\":7,\"environment\":{")
        @test got[2] == "{\"moonkale\":\"step\",\"n\":0,\"scalars\":{\"loss\":1}}"
        @test got[3] == "{\"moonkale\":\"step\",\"n\":1,\"nodes\":{\"x\":{\"mean\":0.5}},\"edges\":{\"f>x\":{\"mean\":0.1}}}"
        @test got[4] == "{\"moonkale\":\"output\",\"name\":\"p.csv\",\"kind\":\"table\",\"path\":\"out/p.csv\"}"
        @test got[5:end] == ["{\"moonkale\":\"end\",\"ok\":true}"]
    end

    @testset "an error ends the run and is thrown on" begin
        got = lines() do io
            @test_throws ErrorException Moonkale.watch(_ -> error("no"); kind = "test", io = io)
        end
        @test got[2:end] == ["{\"moonkale\":\"end\",\"ok\":false,\"message\":\"no\"}"]
    end

    @testset "a call that fails writes nothing" begin
        got = lines() do io
            run = Moonkale.start(; kind = "test", io)
            Moonkale.step!(run, 5)
            @test_throws ArgumentError Moonkale.step!(run, 4)
            @test_throws ArgumentError Moonkale.step!(run, 6; scalars = (z = 1im,))
            Moonkale.finish!(run)
            Moonkale.fail!(run, "too late")
        end
        @test length(got) == 3
    end

    @testset "tasks do not mix their lines" begin
        got = lines() do io
            run = Moonkale.start(; kind = "test", io)
            @sync for i in 1:50
                Threads.@spawn Moonkale.step!(run, 1; scalars = Dict("v$i" => i))
            end
        end
        @test length(got) == 51
        @test all(line -> endswith(line, "}}"), got)
    end
end

include("draw.jl")

if all(p -> Base.find_package(p) !== nothing, ("Mycelium", "Lenticulum"))
    include("mycelium.jl")
end
