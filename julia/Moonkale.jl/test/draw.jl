# Writing a flow, without the packages that have graphs: the drawings are made by hand.
using Moonkale: Moonkale, Block, DrawEdge, DrawFactor, DrawPlate, Drawing

prior = Block("lenticulum/prior"; params = [:mean => "0.0", :variance => "10.0"])
linear = Block("lenticulum/linear"; params = [:A => "1.0", :b => "0.0", :noise => "1.0"])
data(value) = Block("data"; value)

# A level, and `n` observations of it in a plate, as Mycelium unrolls them.
function repeated(n; linear_of = _ -> linear, level_of = _ -> 1, seen = _ -> "emitting")
    variables = ["level"; ["y[$i]" for i in 1:n]; "other"]
    factors = [DrawFactor("prior", prior)]
    edges = [DrawEdge(1, :x, 1, "")]
    ids = map(1:n) do i
        push!(factors, DrawFactor("seen[$i]", linear_of(i)), DrawFactor("data[$i]", data("$i.0")))
        f, d, v = length(factors) - 1, length(factors), 1 + i
        push!(edges, DrawEdge(f, :x, level_of(i) == 1 ? 1 : n + 2, ""), DrawEdge(f, :y, v, seen(i)),
            DrawEdge(d, :value, v, "emitting"))
        ([v], [f, d], collect(length(edges)-2:length(edges)))
    end
    matrix(k) = reduce(hcat, getindex.(ids, k))
    Drawing(variables, factors, edges, [DrawPlate("obs", matrix(1), matrix(2), matrix(3))], Pair{String,String}[])
end

occurrences(text, part) = length(findall(part, text))

@testset "a flow" begin
    @testset "a plate is drawn once, with its data" begin
        text, not_drawn, notes = Moonkale.flow_text(repeated(3))
        @test isempty(not_drawn) && isempty(notes)
        @test occurrences(text, "\"lenticulum/variable\"") == 3
        @test occurrences(text, "\"kind\":\"lenticulum/linear\"") == 1
        @test occurrences(text, "\"from_block\"") == 3
        @test occursin("\"params\":{\"name\":\"y\",\"data\":\"1.0, 2.0, 3.0\"},\"plate\":\"plate_1\"", text)
        @test occursin("{\"id\":\"plate_1\",\"index\":\"i\",\"size\":\"3\"}", text)
        @test occursin("\"direction\":\"emitting\"", text)
    end

    @testset "a factor without a block stays, and is named" begin
        odd = Block("mycelium/Odd"; why = "no block for it")
        text, not_drawn, _ = Moonkale.flow_text(repeated(3; linear_of = _ -> odd))
        @test not_drawn == ["seen" => "no block for it"]
        @test occursin("\"kind\":\"mycelium/Odd\"", text)
        @test occursin("\"name\":\"seen\",\"why\":\"no block for it\"", text)
        @test occurrences(text, "\"from_block\"") == 3
        # The library's factors alone have a direction on a wire; another's is noted.
        @test !occursin("\"direction\"", text)
    end

    @testset "replicas that differ are drawn one by one" begin
        other = Block("lenticulum/linear"; params = [:A => "2.0", :b => "0.0", :noise => "1.0"])
        text, _, notes = Moonkale.flow_text(repeated(3; linear_of = i -> i == 2 ? other : linear))
        @test !occursin("\"plates\"", text)
        @test occurrences(text, "\"lenticulum/variable\"") == 5
        @test occurrences(text, "\"kind\":\"lenticulum/linear\"") == 3
        @test occursin("\"name\":\"y[2]\",\"data\":\"2.0\"", text)
        @test first(only(notes)) == "obs"
    end

    @testset "so are replicas connected differently" begin
        for d in (repeated(3; level_of = i -> i == 2 ? 2 : 1), repeated(3; seen = i -> i == 2 ? "" : "emitting"))
            text, _, notes = Moonkale.flow_text(d)
            @test !occursin("\"plates\"", text)
            @test occurrences(text, "\"from_block\"") == 7
            @test notes == ["obs" => "the plate is drawn replica by replica: its replicas are not connected alike"]
        end
    end

    @testset "what is noted of every replica is said once" begin
        d = repeated(3)
        append!(d.notes, ["seen[$i]" => "frozen" for i in 1:3])
        @test Moonkale.flow_text(d)[3] == ["seen" => "frozen"]
        pop!(d.notes)
        @test first.(Moonkale.flow_text(d)[3]) == ["seen[1]", "seen[2]"]
    end

    @testset "so is a plate that an outside edge reaches into" begin
        d = repeated(2)
        push!(d.factors, DrawFactor("all", Block("lenticulum/sum")))
        push!(d.edges, DrawEdge(length(d.factors), :x, 2, ""))
        text, _, notes = Moonkale.flow_text(d)
        @test !occursin("\"plates\"", text)
        @test occursin("outside", last(only(notes)))
    end

    @testset "a data factor that cannot be a variable's data stays" begin
        d = Drawing(["x"], [DrawFactor("a", data("1.0")), DrawFactor("b", data("2.0"))],
            [DrawEdge(1, :value, 1, "emitting"), DrawEdge(2, :value, 1, "emitting")], DrawPlate[],
            Pair{String,String}[])
        text, not_drawn, _ = Moonkale.flow_text(d)
        @test first.(not_drawn) == ["a", "b"]
        @test occurrences(text, "\"mycelium/DataFactor\"") == 2
        @test !occursin("\"data\"", text)
    end

    @testset "numbers are written as the flow reads them" begin
        @test Moonkale.text_of.((1 // 2, 3, true, 0.1f0, 1.0e-7)) == ("0.5", "3.0", "1.0", "0.1", "1.0e-7")
    end

    @testset "write_flow" begin
        path = joinpath(mktempdir(), "a.flow.json")
        out = Moonkale.write_flow(path, repeated(2))
        @test isempty(out.not_drawn)
        @test startswith(read(path, String), "{\n  \"version\": 1,")
        @test_throws ArgumentError Moonkale.write_flow("a.json", repeated(2))
        @test_throws ArgumentError Moonkale.write_flow(path, 42)
    end
end
