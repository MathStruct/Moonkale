#implementation #benchmark

> What the printer's check of itself costs (B-110): prints the sample program and a generated one in the `julia` profile, with [[print]] and with [[read_back]]'s `print_checked`. Source: `sophia-bench-print.rs`.
>
> code: `sophia-bench-print.rs`

```sh
cargo run --release -p sophia-bench --bin sophia-bench-print -- --n 10000 --runs 5
```

- Definitions are printed as `export` prints them, one text per recursive group. Names are looked up in memory, so the times are the printer's and not a store's.
- Medians of `--runs`. The last column counts groups that did not read back; it must be 0, and the reasons go to stderr.

## Results

See [[Benchmark Results]] (B-110).
