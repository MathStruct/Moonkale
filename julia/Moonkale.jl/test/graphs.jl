# The graphs whose flows are committed in `fixtures/`, built with Mycelium and Lenticulum. The
# Rust test of moonkale-ext-lux reads the same files (`julia/tests/julia_flow.rs`).
using Lenticulum, Mycelium, LenticulumCore

"A level with a wide prior, seen three times in a plate, each time through `y = 2 x + 1 ± 0.5`."
function plated()
    b = GraphBuilder()
    variable!(b, :level)
    factor!(b, :prior, GaussianPrior(:x, 0.0, 10.0))
    connect!(b, :prior, :x, :level)
    seen = [1.0, 2.0, 3.0]
    plate!(b, :obs, 3) do p, i
        variable!(p, :y)
        factor!(p, :seen, GaussianFactor(1 => 1; noise = 0.5,
            init_weight = (rng, o, i) -> fill(2.0, o, i), init_bias = (rng, o) -> fill(1.0, o)))
        connect!(p, :seen, :x, :level)
        connect!(p, :seen, :y, :y; direction = Emitting())
        factor!(p, :data, DataFactor(:value, [seen[i]]))
        connect!(p, :data, :value, :y; direction = Emitting())
    end
    build(b)
end

"A sum, and beside it two factors the library has no block for."
function mixed()
    b = GraphBuilder()
    foreach(name -> variable!(b, name), (:a, :b, :total, :twice))
    for (name, v) in ((:prior_a, :a), (:prior_b, :b))
        factor!(b, name, GaussianPrior(:x, 1.0, 1.0))
        connect!(b, name, :x, v)
    end
    factor!(b, :add, SumFactor(:z, (:x, :y), 1))
    connect!(b, :add, :z, :total)
    connect!(b, :add, :x, :a)
    connect!(b, :add, :y, :b)
    factor!(b, :curve, FunctionFactor(x -> x .^ 2, 1 => 1))
    connect!(b, :curve, :x, :total)
    connect!(b, :curve, :y, :twice)
    factor!(b, :weighted, SumFactor(:z, (:x, :y), 1; weights = (2, 1)))
    connect!(b, :weighted, :z, :twice)
    connect!(b, :weighted, :x, :a)
    connect!(b, :weighted, :y, :b)
    build(b)
end
