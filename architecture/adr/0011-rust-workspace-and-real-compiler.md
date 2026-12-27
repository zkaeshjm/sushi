# ADR-0011: Rust workspace with independently testable compiler subsystems and no interpretation shortcut

- **Status:** Accepted for Phase 1
- **Date:** 2026-12-27

## Context

The compiler must be written in Rust, use LLVM for native code, keep frontend,
semantic engine, memory analysis, IR and backend independently testable, and never
replace the real compiler with an interpreter or script backend. The repository has to
stay maintainable across phases.

## Decision

1. Use a Cargo workspace with crates for source/diagnostics, syntax (lexer/parser/AST),
   HIR, types, ownership/borrow analysis, SIR, optimizations, LLVM backend, driver and
   runtime bindings, following the dependency DAG in
   `architecture/compiler-architecture.md`.
2. LLVM is isolated in `sushi-llvm`; no frontend or analysis crate depends on it. LLVM
   is not part of the language specification.
3. Build a real ahead-of-time native pipeline: Rust frontend → typed HIR → SIR →
   optimized LLVM IR → object → linked executable. Python/JavaScript/bytecode-VM
   execution backends are forbidden. A test-only SIR interpreter may exist in
   `tests/`/tools for differential testing and must never be used by the `sushi`
   produced binary to run user programs.
4. Every pass and subsystem is testable through library APIs, textual dumps (tokens,
   AST, HIR, SIR, LLVM IR) and a conformance harness keyed to specification rules.
5. Keep each phase's repository buildable and testable; no feature is "done" without
   positive, negative and edge-case tests.
6. Repository layout adapts the brief's suggested `language/` wrapper away because the
   repository is itself the language; other directories follow the brief (see
   `architecture/repository-architecture.md`).

## Alternatives considered

- Single monolithic Rust crate — faster to start, but frontend/LLVM coupling and long
  compile/test cycles make iteration and independent testing harder.
- Tree-walking interpreter or transpiler first — rejected by the brief and by the
  project's goal; an interpreter could hide backend/ownership bugs and would not prove
  native performance.
- C++ compiler implementation — the brief specifies Rust; Rust's safety and Cargo
  ecosystem also fit compiler construction well.

## Consequences

- Positive: clear boundaries, parallel work possible, frontend fuzzable without LLVM,
  backend replaceable (e.g. MLIR later).
- Negative: more crates and dependency wiring; Rust+LLVM build setup is heavy (and the
  current authoring environment lacks both, see R-01); some cross-crate data structures
  need careful design (interned types, IDs).

## References

`architecture/compiler-architecture.md`, `architecture/repository-architecture.md`.
