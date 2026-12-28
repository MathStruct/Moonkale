#implementation

> The benchmark suite's shared parts. Source: `sophia_bench.rs`.
>
> Sources: [[Benchmark Plan]]. code: `sophia_bench.rs`, `benches/micro.rs` (criterion: B-01, B-02, B-04), [[sophia-bench-report]]

- **`Rng`**: a seedable SplitMix64.
- **`generate(seed, n, shape)`**: a synthetic sophialang program. Its **assumed** distributions are:
  - term nodes per definition: log-normal, median 60;
  - references to earlier definitions: Poisson, mean 3;
  - recursion: 1 % mutually recursive pairs.
- **`ingest`**: loads a program in even-sized batches with names, rewriting drafts across batch boundaries into references.
- **`closure`**: walks the transitive dependencies of a definition.
- **`median_time`**: the median duration over several runs.

- **`arg`, `at_least`, `refuse`**: the programs' flags. A flag without its value, a number below its minimum or a missing argument ends the program with exit 2.
- **`directory_of`**: where to start `metamath.exe` for a file; `.` for a bare name.

`tests/review_gemini.rs` (issue 41) runs the four programs with bad arguments, and the two Metamath ones on a bare file name with a stand-in for `metamath.exe`.

Synthetic results say how the **store** scales, not how large **real** code is. B-07 on real code needs a frontend (M2) or ingested code (M7).

**Open (2026-12-27):** `tests/review_gemini.rs` writes a stand-in script and runs it from the same process. The same pattern in `sophia-query` failed now and then with "Text file busy" (B-133); there a child process writes the script. Not changed here, and not seen to fail here.
