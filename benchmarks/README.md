# Algebras and generic benchmarks

**Status:** implemented for the algebraic-types, shared-payload and generic
monomorphization milestones. No performance claim is made beyond the recorded
measurements and generated-code checks below.

M18 has a separate List/Map benchmark runner. Its current representative results
and exact environment are in `results/native_collections_timings.tsv`,
`results/native_collections_raw.json`, and
`results/native_collections_environment.txt`. These measurements do not cover every
collection operation and do not measure allocation counts.

## Layout

- `sushi/*.sushi` — Sushi benchmark programs.
- `rust/*.rs` — equivalent standalone Rust programs.
- `run_benchmarks.py` — reproducible build, output-check, timing and evidence runner.
- `run_generic_benchmarks.py` — reproducible generic-Sushi vs concrete-Sushi vs
  generic-Rust runner.
- `run_collection_benchmarks.py` — optimized Sushi List/Map/nested/collision
  workloads against equivalent Rust workloads.
- `results/` — generated environment records, raw timings, allocation checks and
  generated LLVM IR/assembly samples (`generic_*` files belong to the generic
  runner).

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
| option | 65.5 | 66.6 | 15.2 | 16.0 | 0.23 |
| result | 30.9 | 31.3 | 21.7 | 22.3 | 0.70 |
| variant | 51.0 | 53.7 | 35.6 | 36.0 | 0.70 |
| pattern | 37.5 | 38.7 | 12.7 | 13.0 | 0.34 |
| errors | 15.2 | 29.1 | 32.4 | 32.8 | 2.13 |
| destructors | 10.2 | 10.4 | 5.8 | 11.4 | 0.57 |
| nested | 98.4 | 99.5 | 6.4 | 7.0 | 0.07 |
| large_choice | 25.8 | 27.7 | 17.6 | 18.2 | 0.68 |
| small_choice | 74.0 | 77.6 | 45.2 | 46.8 | 0.61 |
| box_alloc | 103.8 | 105.5 | 9.5 | 10.1 | 0.09 |
| recursive | 1702.9 | 1879.0 | 1179.1 | 1522.0 | 0.69 |

Interpretation, kept deliberately narrow:

- All eleven programs produce byte-identical stdout between Sushi and Rust.
- Ordinary Option/Result/choice programs have **no allocation-like calls** in their
  optimized LLVM IR (`results/allocation_check.txt`) — they are inline tagged
  values, not heap objects. `box_alloc`/`recursive` call `sushi_alloc_box` and
  `sushi_free_box` once per box (recorded in their optimized IR).
- These numbers use the **typed shared-payload layout**: the shared storage field
  is the largest variant's payload struct (`{ i64, { i64 } }` for
  `option of whole number`, `{ i64, { i64, ptr, ptr } }` for the recursive tree)
  instead of a byte array, and the scratch slot is zero-initialized before
  construction (no uninitialized payload reads). Compared with the byte-array
  layout of the previous milestone, SROA now scalarizes per typed field instead
  of per byte, measurably restoring most of the shared-layout regression:
  `option` ~120→66 ms, `variant` ~153→51 ms, `nested` ~290→98 ms,
  `large_choice` ~136→26 ms, `recursive` ~3414→1703 ms, and `errors` is now faster
  than Rust in this run (ratio 2.13). `box_alloc` remains slow (runtime allocator
  plus drop glue dominate). `DataLayout`, box-liveness and provenance milestones
  are compile-time-only; the representation change is the runtime improvement
  measured here. Compile-time overhead of the new verifier is
  small: `sushi emit-ir` (debug build) measures roughly 7–13 ms (`option`), 16–18 ms
  (`recursive`) and 33–36 ms (`nested`) per file, dominated by parsing/lowering. Compared with the previous per-variant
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

## Native collections (Milestone 18)

Reproduce from the repository root after building the release driver/runtime:

```sh
(cd compiler && cargo build --release -p sushi-driver -p sushi-runtime)
python3 benchmarks/run_collection_benchmarks.py
```

The runner uses `sushi emit-ir`, LLVM 18 `opt -O3`, `llc -O3`, and `cc` with the
release Sushi runtime. Rust uses `rustc -C opt-level=3 -C debuginfo=0`. Each
executable gets one warmup and five timed process runs. Outputs are compared byte
for byte before timing. The runner records compilation milliseconds separately,
executable bytes, child peak RSS, optimized IR collection-runtime call-site count,
raw timing samples, CPU/OS/tool versions, and exact output. Allocation counts are
not available from existing runtime instrumentation and are left unreported.

| Workload | Coverage |
|---|---|
| `native_list` | reserve/growth, append integers, changing and sequential iteration, sequential and permuted indexed reads, pop removal, non-Copy text elements |
| `native_map` | insert, replacement/update, successful get, unsuccessful contains, even-key removal, iteration |
| `native_nested` | nested List values and Map-to-List values, nested iteration and destruction |
| `native_map_collisions` | 3,000 keys with a constant user Hashable hash, custom equality, successful collision-heavy lookups and map iteration |

`Sushi/Rust = Sushi elapsed / Rust elapsed`; below `1.0` means Sushi is faster.
Recorded results on the environment in `native_collections_environment.txt`:

| Workload | Sushi min / median ms | Rust min / median ms | Sushi/Rust min | Compile Sushi / Rust ms |
|---|---:|---:|---:|---:|
| `native_list` | 8.664 / 9.042 | 3.717 / 4.582 | 2.33 | 376.0 / 460.6 |
| `native_map` | 14.659 / 15.472 | 9.932 / 11.286 | 1.48 | 450.3 / 849.0 |
| `native_nested` | 8.546 / 9.508 | 5.513 / 6.025 | 1.55 | 461.0 / 821.5 |
| `native_map_collisions` | 82.476 / 87.680 | 39.731 / 40.275 | 2.08 | 456.4 / 684.5 |

These are single-host indicative measurements, not a broad performance claim.
The Sushi executable sizes are about 5.53 MB and Rust sizes about 4.61–4.64 MB;
peak RSS is about 11–12 MB. All exact outputs matched. Allocation counts remain
unmeasured. Raw samples, compilation times, executable/RSS evidence and static
collection-runtime call-site counts are in the generated TSV/JSON/environment files.
The runner also writes `results/native_*.optimized.ll`. Inspection shows the
List module retains calls for capacity construction, push, pointer access, length,
pop and destruction. Map modules retain calls for allocation, insertion, lookup or
removal where used, slot-state/key/value access for iteration, and destruction;
the nested module contains both collection families and recursive destruction
paths. These call-site observations do not establish safety by themselves; that
evidence comes from typed SIR verification, ownership checking and runtime/native
cleanup tests.

## Generic monomorphization benchmarks (Milestone 17)

`run_generic_benchmarks.py` compares three variants for each workload:

- `sushi/generic_ops.sushi` / `sushi/generic_tree.sushi`: generic Sushi functions,
  structures and choices (instances discovered and monomorphized by `sushi-mono`);
- `sushi/concrete_ops.sushi` / `sushi/concrete_tree.sushi`: handwritten concrete
  Sushi with type parameters removed;
- `rust/generic_ops.rs` / `rust/generic_tree.rs`: generic Rust compiled by `rustc`.

Reproduce from the repository root:

```sh
source "$HOME/.cargo/env"
(cd compiler && cargo build --release -p sushi-driver -p sushi-runtime)
python3 benchmarks/run_generic_benchmarks.py
```

The same Sushi (`emit-ir -> opt -O3 -> llc -O3 -> cc`) and Rust
(`rustc -C opt-level=3 -C debuginfo=0`) pipelines, warm-up, exact-output equality
check and 5 repetitions are used. Outputs are written to
`results/generic_timings.tsv`, `generic_raw_results.json`,
`generic_environment.txt`, `generic_allocation_check.txt`,
`generic_ir_observations.txt`, `generic_ops.optimized.ll`/`.s` and
`generic_tree.optimized.ll`/`.s`.

Recorded results (2026-12-28 local x86-64; median in parentheses):

| Workload | Generic Sushi min ms | Concrete Sushi min ms | Rust min ms | concrete_sushi_over_generic_sushi | rust_over_generic_sushi |
| --- | ---: | ---: | ---: | ---: | ---: |
| generic_ops | 6.420 (6.803) | 6.368 (6.903) | 1.680 (1.926) | 0.99 | 0.26 |
| generic_tree | 944.756 (950.588) | 763.203 (966.046) | 644.475 (727.629) | 0.81 | 0.68 |

Ratio definitions are numerator/denominator on minimum times:
`concrete_sushi_over_generic_sushi = concrete_min / generic_min` and
`rust_over_generic_sushi = rust_min / generic_min`. Executable sizes (unstripped
bytes): generic/concrete Sushi `generic_ops` 5,508,344 / 5,508,200, Rust 4,607,472;
`generic_tree` 5,508,352 / 5,508,304, Rust 4,609,048. Peak RSS was ~12 MB for all
variants.

Evidence from `results/generic_allocation_check.txt` and
`results/generic_ir_observations.txt`:

- `generic_ops` calls no allocation-like symbols in any variant; its optimized IR
  shows four monomorphized definitions before optimization
  (`identity`, `swap_pair`, `wrap`, `unwrap_or`) and only `abort`/
  `sushi_show_whole` after inlining.
- `generic_tree` retains one monomorphized definition (`fold_tree`) plus concrete
  recursive drop glue for `Tree of whole number`; Sushi allocates/frees boxes via
  `sushi_alloc_box`/`sushi_free_box`, while the Rust assembly uses
  `__rust_alloc`/`__rust_dealloc` (and drop-glue symbols).
- Generic Sushi is within timing noise of handwritten concrete Sushi on
  `generic_ops`, but the shared-host run is slower on `generic_tree` and Rust is
  faster on both. No broad zero-cost claim is supported by these measurements.
