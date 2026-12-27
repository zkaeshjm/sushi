# Tests

**Status: Phase 2 in progress (milestone 2.2 complete).** The milestone 2.0–2.2
suites live next to their crates (`compiler/crates/sushi-source/tests/`,
`compiler/crates/sushi-diagnostics/tests/` and
`compiler/crates/sushi-syntax/tests/`) and run with `cargo test --workspace` from
`compiler/`. This top-level directory holds only reserved suite placeholders; no
conformance corpus or example compilation exists yet.

Reserved suites and their owners:

- `parser/` — milestone 2.2–2.5 unit, golden and negative tests. (Current lexer,
  parser, golden AST and fuzz-smoke tests live in
  `compiler/crates/sushi-syntax/tests/`; body and expression parsing is still
  deferred to milestones 2.3–2.4.)
- `semantic/` — Phase 3 name resolution, types, generics, patterns, control flow.
- `ownership/` — Phase 3 moves, drops, borrows, regions, Sendable checks.
- `memory/` — Phase 5 drop elaboration, scratch regions, `shared`, arenas,
  sanitizer and allocation-failure tests.
- `compiler/` — Phase 4 SIR verifier, lowering and LLVM backend tests.
- `integration/` — Phase 4+ complete programs compiled and executed.
- `regression/` — one test per fixed bug with an issue reference.
- `fuzz/` — lexer, parser, type checker and SIR verifier fuzz targets.
- `conformance/` — manifest mapping specification rules to positive, negative
  and edge-case tests with expected diagnostics and exit codes.

Every feature requires positive, negative, edge-case and regression coverage
before it is considered complete (`CONTRIBUTING.md`).
