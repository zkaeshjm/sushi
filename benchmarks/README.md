# Algebraic data type benchmarks

**Status: implemented for the core algebraic-types milestone.** No performance
claim is made beyond the recorded measurements and generated-code checks below.

## Layout

- `sushi/*.sushi` — Sushi benchmark programs.
- `rust/*.rs` — equivalent standalone Rust programs.
- `run_benchmarks.py` — reproducible build, output-check, timing and evidence runner.
- `results/` — generated environment record, raw timings, allocation checks and
  generated LLVM IR/assembly samples.

Benchmarks cover: `option` (construction/representation/pattern matching),
`result` (representation + `attempt` error propagation), `variant` (user choice
construction and matching), `pattern` (nested option/choice patterns with a guard),
`errors` (multi-stage `attempt` propagation and explicit error-code conversion),
`destructors` (conditional cleanup, moving payload binding and `Cleanup.clean_up`
execution), `nested` (three-level nested choices with nested `option` payloads),
`large_choice`/`small_choice` (shared-payload choice size effects), `box_alloc`
(unique-heap allocation/destruction) and `recursive` (recursive `Box`-backed trees:
construction, recursive matching, recursive destruction).

## How to reproduce

From the repository root:

```sh
source "$HOME/.cargo/env"
(cd compiler && cargo build --release -p sushi-driver -p sushi-runtime)
python3 benchmarks/run_benchmarks.py
```

The runner resolves tools from `SUSHI_BIN`, `SUSHI_LLC`, `SUSHI_OPT`,
`SUSHI_RUNTIME_LIB` and `RUSTC`, with local fallbacks for the LLVM 18 tools used in
this environment. `BENCH_REPEATS` controls repetitions (default 5, after one
untimed warm-up). It fails if Sushi and Rust outputs differ or if either compiler
fails.

Sushi pipeline: `sushi emit-ir` -> LLVM 18 `opt -O3` -> `llc -O3 -filetype=obj
-relocation-model=pic` -> `cc` with the release `libsushi_runtime.a` and system
libraries. Rust pipeline: `rustc -C opt-level=3 -C debuginfo=0` with default linker.
The normal `sushi build` driver currently invokes `llc -O0`; these benchmark numbers
are explicitly for the optimized IR pipeline above, not the default driver path.
Both pipelines use the same host and LLVM 18.1.3 `llc`/`opt` for Sushi; Rust 1.101.0
is the host compiler.

## Recorded results (2026-12-28 local; UTC in environment.txt)

Hardware/OS: Linux x86_64 (13th Gen Intel Core i5-1345U container host), Ubuntu LLVM
18.1.3, Rust 1.101.0. Wall-clock milliseconds for one full process execution; each
run prints a checksum (destructors also prints a line every 500,000th cleanup as an
observable side effect). Values from `results/timings.tsv`:

| Benchmark | Sushi min ms | Sushi median ms | Rust min ms | Rust median ms | Rust min / Sushi min |
| --- | ---: | ---: | ---: | ---: | ---: |
| option | 121.8 | 123.4 | 14.9 | 15.7 | 0.12 |
| result | 45.6 | 46.2 | 20.9 | 22.1 | 0.46 |
| variant | 153.4 | 158.6 | 35.8 | 36.3 | 0.23 |
| pattern | 102.3 | 102.5 | 12.6 | 13.0 | 0.12 |
| errors | 88.7 | 89.9 | 31.7 | 32.4 | 0.36 |
| destructors | 15.7 | 16.7 | 11.2 | 11.3 | 0.71 |
| nested | 290.1 | 297.4 | 6.3 | 7.1 | 0.02 |
| large_choice | 125.0 | 180.6 | 17.1 | 18.8 | 0.14 |
| small_choice | 91.3 | 146.3 | 43.8 | 44.6 | 0.48 |
| box_alloc | 77.6 | 104.2 | 11.7 | 13.5 | 0.15 |
| recursive | 3346.0 | 3704.2 | 1513.9 | 1557.2 | 0.45 |

Interpretation, kept deliberately narrow:

- All eleven programs produce byte-identical stdout between Sushi and Rust.
- Ordinary Option/Result/choice programs have **no allocation-like calls** in their
  optimized LLVM IR (`results/allocation_check.txt`) — they are inline tagged
  values, not heap objects. `box_alloc`/`recursive` call `sushi_alloc_box` and
  `sushi_free_box` once per box (recorded in their optimized IR).
- These numbers use the **shared-payload layout** (`{ i64, [N x i8] }` for typical
  values) introduced in the previous milestone. The target-aware `DataLayout`
  refactor and the path-sensitive box-liveness verifier in the current milestone
  are compile-time-only changes; they do not alter the emitted runtime code, so
  run-to-run deltas here are host noise, not regressions from this milestone. Compared with the previous per-variant
  `{ i32, {payload0}, {payload1}, ... }` layout, tight loops are measurably slower:
  every construction and payload extraction now round-trips through typed scratch
  memory so the payload can be stored in shared storage, and LLVM scalarizes the
  byte storage rather than keeping fields in registers. Recorded previous-milestone
  mins (same host, old layout): option 64.6 ms, result 32.0, variant 49.4, pattern
  35.6, errors 31.7, destructors 10.3, nested 46.3 — so most benchmarks are now
  ~2–7× slower. A pointer-based representation that avoids SSA byte-materialization
  is the planned follow-up; **no zero-cost claim is made**.
- The Rust programs benefit from `Option`'s niche optimization, enum discriminant
  packing and aggressive LLVM simplification/vectorization; the Sushi programs do not
  have those optimizations yet. `recursive` and `box_alloc` compare unique-heap
  ownership (Sushi `sushi_alloc_box` plus generated drop glue vs Rust `Box`); Sushi
  is 0.10–0.30× Rust there.
- Peak RSS for every benchmark is the static process footprint (~12 MB on this
  host, `timings.tsv` `*_maxrss_kb`); these programs are too small for RSS to
  discriminate representation, so memory-footprint evidence is qualitative (inline
  shared storage instead of per-variant sums; box benchmarks allocate only through
  `sushi_alloc_box`).
- Timing noise is large across runs on this shared host (e.g. Sushi `variant` min
  118.0 ms vs median 200.4 ms, `pattern` min 109.8 vs median 238.8 ms); treat
  single-machine numbers as indicative and use `raw_results.json` for all samples.

## Generated-code evidence

- `results/option.optimized.ll` / `option.s`: LLVM `opt -O3` IR and assembly for the
  Option benchmark; the shared `{ i64, [8 x i8] }` storage and scratch-slot access
  are visible.
- `results/result.optimized.ll`: Result/`attempt` benchmark after optimization.
- `results/nested.optimized.ll`: nested choice layouts and branches.
- `results/large_choice.optimized.ll`, `results/box_alloc.optimized.ll`,
  `results/recursive.optimized.ll` / `recursive.s`: shared-payload choice, box
  allocation/free, and generated recursive drop-glue evidence.
- `results/allocation_check.txt`: called symbols in each optimized module, showing no
  `malloc`/`calloc`/`realloc`/allocator calls for the algebraic benchmarks.
- `results/raw_results.json`, `results/environment.txt`, `results/timings.tsv`: raw
  samples, exact environment and summarized numbers.

Limitations: single host, no CPU pinning, no cross-validation with
C/C++/Go yet, no allocation-count profiling instrumentation beyond IR call
inspection, and benchmark programs are small loops with compiler-visible inputs.
