# Tracks a position that drifts, seen through noise: one belief a step, sent to Moonkale.
# It needs only this package: julia --project=Moonkale.jl Moonkale.jl/examples/chain.jl
using Moonkale, Random

const DRIFT, NOISE = 0.1, 1.0

Moonkale.watch(kind = "example", title = "A noisy chain", params = (drift = DRIFT, noise = NOISE), seed = 7) do run
    random = Xoshiro(7)
    position, mean, var, surprise = 0.0, 0.0, 100.0, 0.0
    println("tracking 200 steps")
    for n in 1:200
        position += sqrt(DRIFT) * randn(random)
        seen = position + sqrt(NOISE) * randn(random)
        # The message along the chain, then the one from what was seen.
        var += DRIFT
        spread = var + NOISE
        surprise += (log(2π * spread) + (seen - mean)^2 / spread) / 2
        gain = var / spread
        mean, var = mean + gain * (seen - mean), (1 - gain) * var
        Moonkale.step!(run, n;
            scalars = (free_energy = surprise,),
            nodes = Dict("x" => (; mean, var), "y" => (value = seen,)),
            edges = Dict("seen>x" => (mean = seen, var = NOISE)))
    end
end
