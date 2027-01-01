# Sushi performance roadmap

**Status date:** 2027-01-01

**Current evidence:** stored benchmark suites are useful, narrow, single-host
measurements; they do not establish language-wide performance or release-build
behavior.

## Recorded baseline

Geometric means recomputed from checked-in TSV minimum times:

| Suite | Workloads | Sushi/Rust geometric mean |
| --- | ---: | ---: |
| Algebraic | 11 | 2.054x |
| Native collections | 4 | 1.824x |
| Generic | 2 | 1.838x |

The algebraic README result table disagrees with `benchmarks/results/timings.tsv`;
update or regenerate the prose table from the raw records before reusing it. The
records identify a Linux x86-64 host, LLVM 18.1.3 and Rust 1.101.0, with one warm-up
and five timed runs. There is no CPU pinning, broad hardware sample, or allocation-
count instrumentation. The environment record does not identify the source revision.

The benchmark runner compiles Sushi via `emit-ir`, `opt -O3`, `llc -O3`, and `cc`;
the normal `sushi build` path invokes `llc -O0`. Thus current measurements are not the
normal compiler-driver release path.

## Work plan

### 1. Make measurements trustworthy

- Regenerate prose tables from TSV/JSON using one script and verify ratio direction.
- Record repository commit, dirty status, compiler flags, tool versions, CPU model,
  OS/kernel and complete raw samples.
- Add repeatability and output/checksum checks; control CPU frequency/affinity where
  feasible and report variation, not only the minimum.
- Keep compile time, run time, binary size, peak RSS and allocation counts separate.
- Publish only claims bounded by the workload and host.

### 2. Establish comparable build modes

Add explicit debug and release compiler modes with documented LLVM pipeline flags.
Compare Sushi and Rust under equivalent settings and distinguish compiler/runtime
overheads from program execution. Keep debug/release output differential tests.
Never label optimized benchmark output as default-driver performance.

### 3. Correctness before optimization

Resolve the text representation, clone and cleanup defects first; performance work
must not preserve incorrect semantics. Complete M19.5 native closure validation and
existing M19.6 ownership/lifetime gates before optimizing closure allocation or drop
paths. Preserve SIR verification before/after optimizer passes.

### 4. Measure profiles and targeted changes

Add representative real workloads beyond small compiler-visible loops: text,
collections, generic dispatch, allocations, recursion, error paths and closure calls.
Use profiling to identify dominant costs; evaluate data layout, allocation, drop glue,
code size and compile time independently. The architecture's pointer-based
representation follow-up is a hypothesis to benchmark, not a promised win.

### 5. Release performance criteria

Require raw artifacts and reproducibility in CI or a controlled benchmark job.
Define regression tolerances from repeated variance; do not gate correctness on noisy
wall-clock numbers. Publish per-workload distributions and supported target data.
Avoid “zero-cost” claims without generated-code and runtime evidence.

Evidence references: [`benchmarks/README.md`](../../benchmarks/README.md),
[`benchmarks/results/timings.tsv`](../../benchmarks/results/timings.tsv),
[`benchmarks/results/native_collections_timings.tsv`](../../benchmarks/results/native_collections_timings.tsv),
[`benchmarks/results/generic_timings.tsv`](../../benchmarks/results/generic_timings.tsv).
