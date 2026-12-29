# Tests

**Status: Phase 2 complete; Phase 3 core and Phase 4 native core implemented through
M17. M18 native collections is complete for the documented supported subset. The milestone 2.0–4, algebraic,
layout/box, target-aware/path-sensitive, provenance/contracts, soundness-hardening,
typed-choice, monomorphization and collection suites (**240 tests**) live next to their crates
under `compiler/crates/*/tests/` (`sushi-source`, `sushi-diagnostics`, `sushi-syntax`,
`sushi-hir`, `sushi-types`, `sushi-ownership` including `generic_instances.rs`,
`sushi-mono` including `monomorphize.rs`, `sushi-ir` including `concrete_types.rs`,
`sushi-opt`, `sushi-llvm` including `mangling.rs`, `sushi-runtime` collection unit
tests, and `sushi-driver` native collection integration tests) and run with
`cargo test --workspace` from `compiler/`. This top-level directory holds only
reserved suite placeholders; `tests/conformance/` now contains a manifest-driven
syntax conformance corpus (`manifest.tsv` and `cases/`), while semantic and
execution conformance cases are added as their phases land.

Reserved suites and their owners:

- `parser/` — milestone 2.2–2.5 unit, golden and negative tests. (Current lexer,
  parser for declarations/types/statements/expressions/patterns, debug-printer
  round-trip, golden AST, fuzz-smoke and manifest-driven conformance-runner tests live
  in `compiler/crates/sushi-syntax/tests/`.)
- `semantic/` — Phase 3 name resolution, types, generics, patterns, control flow.
- `ownership/` — Phase 3 moves, drops, borrows, regions, Sendable checks.
- `memory/` — Phase 5 drop elaboration, scratch regions, `shared`, arenas,
  sanitizer and allocation-failure tests.
- `compiler/` — Phase 4 SIR verifier, lowering, monomorphization and LLVM backend
  tests (colocated in `compiler/crates/`).
- `integration/` — Phase 4+ complete programs compiled and executed.
- `regression/` — one test per fixed bug with an issue reference.
- `fuzz/` — lexer, parser, type checker and SIR verifier fuzz targets.
- `conformance/` — manifest mapping specification rules to positive, negative
  and edge-case tests with expected diagnostics and exit codes. Current syntax rows
  are in `tests/conformance/manifest.tsv`; the runner lives in
  `sushi-syntax/tests/conformance.rs`.

Every feature requires positive, negative, edge-case and regression coverage
before it is considered complete (`CONTRIBUTING.md`).
