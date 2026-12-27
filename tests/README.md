# Tests

**Status: Phase 2 complete; Phase 3 core and algebraic-types milestone implemented.**
The milestone 2.0–4/algebraic + layout/box + target-aware/path-sensitive suites (196 integration tests) live next to their crates
(`compiler/crates/sushi-source/tests/`, `compiler/crates/sushi-diagnostics/tests/`
and `compiler/crates/sushi-syntax/tests/`) and run with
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
- `compiler/` — Phase 4 SIR verifier, lowering and LLVM backend tests.
- `integration/` — Phase 4+ complete programs compiled and executed.
- `regression/` — one test per fixed bug with an issue reference.
- `fuzz/` — lexer, parser, type checker and SIR verifier fuzz targets.
- `conformance/` — manifest mapping specification rules to positive, negative
  and edge-case tests with expected diagnostics and exit codes. Current syntax rows
  are in `tests/conformance/manifest.tsv`; the runner lives in
  `sushi-syntax/tests/conformance.rs`.

Every feature requires positive, negative, edge-case and regression coverage
before it is considered complete (`CONTRIBUTING.md`).
