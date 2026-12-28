# The Lenticulum factors that Moonkale's library has a block for: the Gaussian prior, the
# linear-Gaussian relation and the sum of two, all of scalars. Another factor, or one of these with
# something the block cannot say, is a block named after its type.
module MoonkaleLenticulumExt

using Moonkale: Moonkale, Block, text_of
using Lenticulum: Lenticulum, GaussianFactor, GaussianPrior, SumFactor
using LuxCore: LuxCore
using Random: Xoshiro

unknown(f, why) = Block("mycelium/$(nameof(typeof(f)))"; why), ""

function Moonkale.draw_factor(f::GaussianPrior, _, ps)
    length(f.μ) == 1 || return unknown(f, "its variable is a vector of $(length(f.μ))")
    f.noise_learning === nothing || return unknown(f, "its variance is learnt")
    mean, variance = only(f.μ), only(f.Σ)
    all(isfinite, (mean, variance)) || return unknown(f, "its mean or variance is not a finite number")
    block = Block("lenticulum/prior";
        params = [:mean => text_of(mean), :variance => text_of(variance)],
        pins = Dict(f.channel => "x"))
    block, ""
end

function Moonkale.draw_factor(f::GaussianFactor, _, ps)
    (f.nin, f.nout) == (1, 1) || return unknown(f, "it maps $(f.nin) numbers to $(f.nout)")
    f.noise_learning === nothing || return unknown(f, "its noise is learnt")
    note = ""
    if ps === nothing
        ps = LuxCore.initialparameters(Xoshiro(0), f)
        ps == LuxCore.initialparameters(Xoshiro(1), f) ||
            (note = "A and b are random starting values; pass ps to write_flow")
    end
    A, b, noise = only(ps.A), only(ps.b), only(f.Q)
    all(isfinite, (A, b, noise)) || return unknown(f, "A, b or its noise is not a finite number")
    block = Block("lenticulum/linear";
        params = [:A => text_of(A), :b => text_of(b), :noise => text_of(noise)],
        pins = Dict(f.in_channel => "x", f.out_channel => "y"))
    block, note
end

function Moonkale.draw_factor(f::SumFactor, _, _)
    f.dim == 1 || return unknown(f, "its channels are vectors of $(f.dim)")
    length(f.terms) == 2 || return unknown(f, "it adds $(length(f.terms)) terms, not two")
    all(isone, f.weights) || return unknown(f, "its terms are weighted $(f.weights)")
    Block("lenticulum/sum"; pins = Dict(f.total => "z", f.terms[1] => "x", f.terms[2] => "y")), ""
end

end
