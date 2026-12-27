# The oracle of `sophialang_core::prims`: what real Julia gives for each
# operation. Writes `prim_oracle.tsv`; `tests/prims.rs` compares. See `prim_oracle.md`.
#
#   julia prim_oracle.jl > prim_oracle.tsv

using Random

const I = Core.Intrinsics
# (name, arity, Julia's function)
const INT_OPS = [
    ("add_int", 2, I.add_int), ("sub_int", 2, I.sub_int), ("mul_int", 2, I.mul_int),
    ("neg_int", 1, I.neg_int), ("eq_int", 2, I.eq_int), ("ne_int", 2, I.ne_int),
    ("slt_int", 2, I.slt_int), ("sle_int", 2, I.sle_int), ("ult_int", 2, I.ult_int),
    ("ule_int", 2, I.ule_int),
]
# Julia's `log` throws below zero; the operation is total and gives NaN there.
function total_log(x::Float64)
    x < 0 || return log(x)
    try
        log(x)
    catch e
        e isa DomainError && return NaN
        rethrow()
    end
    error("log($x) did not throw")
end
const FLOAT_OPS = [
    ("add_float", 2, I.add_float), ("sub_float", 2, I.sub_float),
    ("mul_float", 2, I.mul_float), ("div_float", 2, I.div_float),
    ("neg_float", 1, I.neg_float), ("eq_float", 2, I.eq_float),
    ("ne_float", 2, I.ne_float), ("lt_float", 2, I.lt_float),
    ("le_float", 2, I.le_float), ("sqrt_float", 1, x -> I.sqrt_llvm(x)),
    ("log_float", 1, total_log),
]

bits(x::Bool) = UInt64(x)
bits(x::Union{Int8,UInt8}) = UInt64(reinterpret(UInt8, x))
bits(x::Union{Int64,UInt64}) = reinterpret(UInt64, x)
bits(x::Float64) = reinterpret(UInt64, x)
hex(x) = string(bits(x), base = 16)

# FNV-1a over the low byte of each result: enough for 8-bit results and Bools.
fnv(h::UInt64, byte::UInt8) = (h ⊻ byte) * 0x00000100000001b3
const FNV0 = 0xcbf29ce484222325

println("# Julia $(VERSION). Made by prim_oracle.jl; do not edit.")

# All 8-bit operands: one digest per operation and first operand.
for (name, arity, f) in INT_OPS, a in 0x00:0xff
    x = reinterpret(Int8, a)
    h = FNV0
    if arity == 1
        h = fnv(h, bits(f(x)) % UInt8)
    else
        for b in 0x00:0xff
            h = fnv(h, bits(f(x, reinterpret(Int8, b))) % UInt8)
        end
    end
    println("all8\t", name, "\t", string(a, base = 16), "\t", string(h, base = 16))
end

rng = Xoshiro(20261227)

const INT_SPECIALS = Int64[0, 1, -1, 2, typemax(Int64), typemin(Int64), typemin(Int64) + 1, 1 << 32]
row(name, args, result) = println("row\t", name, "\t", join(map(hex, args), "\t"), "\t", hex(result))

for (name, arity, f) in INT_OPS
    if arity == 1
        foreach(a -> row(name, (a,), f(a)), [INT_SPECIALS; rand(rng, Int64, 100)])
    else
        for a in INT_SPECIALS, b in INT_SPECIALS
            row(name, (a, b), f(a, b))
        end
        for _ in 1:100
            a = rand(rng, Int64)
            b = rand(rng, Bool) ? rand(rng, Int64) : a
            row(name, (a, b), f(a, b))
        end
    end
end

const FLOAT_SPECIALS = [
    0.0, -0.0, 1.0, -1.0, 0.5, 2.0, 4.0, ℯ, Inf, -Inf, NaN, -NaN,
    nextfloat(0.0), -nextfloat(0.0), floatmin(Float64), prevfloat(floatmin(Float64)),
    floatmax(Float64), -floatmax(Float64), eps(Float64), nextfloat(1.0), prevfloat(1.0),
]
# Any bit pattern, and numbers near one and of every size.
any_float(rng) = rand(rng, Bool) ? reinterpret(Float64, rand(rng, UInt64)) :
    (rand(rng) - 0.5) * exp2(rand(rng, -40:40))

for (name, arity, f) in FLOAT_OPS
    if arity == 1
        inputs = [FLOAT_SPECIALS; [any_float(rng) for _ in 1:400]; [1 + (rand(rng) - 0.5) / 100 for _ in 1:100]]
        foreach(a -> row(name, (a,), f(a)), inputs)
    else
        for a in FLOAT_SPECIALS, b in FLOAT_SPECIALS
            row(name, (a, b), f(a, b))
        end
        for _ in 1:200
            a = any_float(rng)
            b = rand(rng, 1:4) == 1 ? a : any_float(rng)
            row(name, (a, b), f(a, b))
        end
    end
end
