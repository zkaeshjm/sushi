# ADR-0005: Custom typed SSA IR with an LLVM backend

- **Status:** Accepted for Phase 1
- **Date:** 2026-12-27

## Context

The compiler needs an intermediate representation that carries ownership, drop,
borrow and layout information clearly, then lowers to native code. Options include
emitting LLVM IR directly from the AST/typed HIR, using MLIR, or designing a custom
typed IR that lowers to LLVM.

## Decision

1. Design **SIR** (Sushi IR), a custom typed SSA CFG IR with explicit drops, region
   and shared/arena operations, checked operations, aggregates, closures and
   monomorphized functions.
2. Make ownership/borrow/drop/region metadata explicit in SIR and verify it after every
   pass with an SIR verifier.
3. Lower SIR to **LLVM IR** (LLVM 18+) in a dedicated backend crate; use LLVM for
   optimization, code generation, object emission, LTO and DWARF debug information.
4. Do not make LLVM part of the language specification; the spec defines behaviour in
   terms of the abstract machine and memory model. A test-only SIR interpreter is
   permitted for differential testing but is never a user execution backend.
5. Package the frontend (source/syntax/HIR/types/ownership) independently of LLVM.

## Alternatives considered

- **Direct AST → LLVM IR:** fewer layers, but drop elaboration, pattern matching
  lowering, monomorphization and ownership verification would be tangled with LLVM
  builder code; hard to test/optimize independently.
- **MLIR:** strong infrastructure for dialect-based optimization and progressive
  lowering. However, Sushi-specific analyses (drops, escapes, refcount elision) would
  still be custom dialects/passes; MLIR adds a large dependency and C++ boundary to a
  Rust compiler, and the team's optimization needs for v0.1 are modest. MLIR remains
  an option behind the SIR boundary if future loop/array optimizations justify it.
- **Cranelift:** simpler than LLVM but weaker optimization, debug info and LTO story;
  LLVM matches the brief's requirement.

## Consequences

- Positive: frontend and memory analyses are pure Rust and independently testable;
  pass verification catches ownership/drop bugs; LLVM version churn is isolated.
- Negative: two IRs to maintain; SIR→LLVM lowering for aggregates, choices, cleanup
  edges and closures is substantial work; optimization effort split between SIR and
  LLVM.

## References

`architecture/compiler-architecture.md` §6–8, `architecture/roadmap.md` Phase 4.
