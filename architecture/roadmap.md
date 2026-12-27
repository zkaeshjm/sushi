# Development roadmap

**Status:** Phase 2 in progress. Phase 1 documents are complete but several review-gate
items remain open; milestones 2.0, 2.1 and 2.2 are complete. Each phase has explicit
exit criteria; no phase starts in earnest before the previous one produces a
buildable, testable repository state.

## Phase 1 — Research, architecture, specification (documents complete; review gate open)

Deliverables: research comparison, memory alternatives, decision matrix, proposals for
memory/type/grammar, EBNF, 35 examples, compiler and repository architecture, roadmap,
risk register, 12 ADRs, normative specification chapters.

**Exit criteria (review gate):**

- [x] Deliverables written and internally cross-referenced.
- [ ] Human/technical review of the specification (open items in `architecture/risks.md`).
- [ ] EBNF validated against all 35 examples (declaration/type parsing covers all 36
      example files in milestone 2.2; full-body and expression validation is tracked
      as milestone 2.4).
- [ ] No unresolved contradictions between spec chapters (review checklist).
- [x] Rust/Cargo toolchain available for Phase 2 (Rust 1.101.0 pinned in
      `rust-toolchain.toml`). LLVM 18+ is still not installed and is required from
      Phase 4 (risk R-01).

## Phase 2 — Frontend (current)

Small, independently testable milestones:

1. [x] **2.0 Workspace + source manager + diagnostics skeleton.** Cargo workspace,
   spans, source maps, diagnostic rendering and test harness in `sushi-source` and
   `sushi-diagnostics`. Exit met: `cargo test --workspace` passes 24 integration tests,
   `cargo clippy --workspace --all-targets -- -D warnings` and
   `cargo fmt --all -- --check` are clean, and golden tests render a hand-written
   Sushi source sample with primary/secondary spans, notes and suggestions.
2. [x] **2.1 Lexer.** Tokens, literals, comments, doc comments, keyword classification,
   error tokens. Exit met: `sushi-syntax` implements the lexer with `E0001`–`E0007`
   lexical diagnostics; `cargo test --workspace` passes 61 integration tests (11
   source, 13 diagnostics, 33 lexer, 4 deterministic fuzz-smoke), including
   spec-synchronized keyword checks and lexing all 36 example files with zero
   lexical errors; clippy and rustfmt checks are clean; fuzz smoke asserts no panics
   and stable invariants over random Unicode, ASCII and arbitrary-byte inputs.
3. [x] **2.2 AST + parser for declarations and types.** Functions, structs, choices,
   contracts, impls, constants, imports, externals, generics/bounds and all type
   forms. Exit met: `sushi-syntax` provides the untyped AST with stable node IDs and
   spans plus a recursive-descent declaration/type parser with diagnostics
   `E0100`–`E0106` and bounded type nesting (64 levels). Function/method bodies,
   constant initialisers and array lengths are explicitly captured as raw spans, not
   parsed. `cargo test --workspace` passes 87 integration tests (11 source, 13
   diagnostics, 33 lexer, 4 lexer fuzz-smoke, 21 parser, 1 golden AST suite with two
   exact snapshots, 4 parser fuzz-smoke); all 36 example files parse declarations and
   types with zero diagnostics; clippy and rustfmt checks are clean. A spec ambiguity
   around `following` in generic contracts is pinned by a regression test and
   recorded in R-11.
4. [ ] **2.3 Parser for statements.** All control flow, attempt, inspect, regions, unsafe.
   Exit: round-trip tests with a debug printer.
5. [ ] **2.4 Expression parser + patterns.** Precedence/associativity, closures, calls,
   paths, struct/choice construction syntactically, full pattern grammar. Exit: all 35
   examples parse with zero syntax errors; negative syntax suite passes.
6. [ ] **2.5 Parser recovery + conformance harness.** Multiple diagnostics per file;
   conformance manifest runner. Exit: exit gate for Phase 2.

## Phase 3 — Semantic engine

1. **3.0 HIR + name resolution.** Modules, imports, visibility, scopes, symbol table.
2. **3.1 Type representation + primitive checking.** Expressions, statements, numeric
   literal typing, no conversions.
3. **3.2 Generics, structures, choices, contracts, impls, method resolution.** First-
   order unification; bound checking; monomorphization plan.
4. **3.3 Pattern checking + exhaustiveness.** Usefulness algorithm.
5. **3.4 Control-flow analysis + definite initialization/return checking.**
6. **3.5 Ownership analysis.** Moves, copies, partial moves, drop schedules, Cleanup,
   moving loops, closure captures.
7. **3.6 Borrow checker.** NLL-style regions, changing exclusivity, returned borrows,
   elision rules; negative suite for UAF/double-free/dangling/aliasing.
8. **3.7 Region-escape and Sendable/Shareable checks.**
   Exit: all semantic tests including conformance negative suite pass; typed HIR dump.

## Phase 4 — Native compiler (first executable)

1. **4.0 SIR definition + builder + verifier** for a core subset (integers, functions,
   calls, branches, returns, text printing via runtime).
2. **4.1 Lowering for primitives, arithmetic, control flow, functions, calls, locals.**
3. **4.2 LLVM backend for SIR core; linker driver; runtime stub (`trap`, `show`).**
   Exit: `hello-world.sushi` compiles and runs natively with `-O0`.
4. **4.3 Aggregates, choices, pattern matching, globals/constants, option/result.**
5. **4.4 Ownership lowering: drops, Cleanup, moves, drop flags; bounds/div checks.**
6. **4.5 Generics monomorphization, contracts (static dispatch), closures.**
7. **4.6 Basic optimization passes: constant folding, DCE, inlining, escape analysis
   metadata; LLVM O2; debug line tables.**
   Exit: representative examples run correctly in debug and release; sanitizer tests
   clean; Phase 4 gate.

## Phase 5 — Memory system (complete OBRRSG)

1. **5.0 Substitute test-only SIR interpreter** for semantic differential tests
   (explicitly not a user execution backend; never shipped as the compiler).
2. **5.1 Drop elaboration hardening + leak/double-drop tests.**
3. **5.2 Scratch regions:** region checker, runtime bump allocator, allocator-
   parametric collections, escape tests.
4. **5.3 `shared T`:** runtime counts (non-atomic/atomic), clone/drop, auto-deref,
   Sendable/Shareable checks, refcount-elision pass experiments.
5. **5.4 `box of T`, recursive ADTs, `shared` strings/containers.**
6. **5.5 Arena + generational handles:** runtime slab, generation checks, stale handle
   tests, cycle tests, generation-wrap retirement tests.
7. **5.6 Memory-safety test suite + sanitizers + allocation-failure tests.**
   Exit: memory conformance suite passes; documented guarantees/limits verified.

## Phase 6 — Standard library

1. **6.0 Prelude stabilization:** Cloneable, Equal, Ordered, Displayable, Cleanup,
   arithmetic contracts, text/list/map essentials.
2. **6.1 Mathematics and strings modules.**
3. **6.2 Filesystem module** with `result`-based APIs and resource cleanup.
4. **6.3 Threads, synchronization (`Lock`), channels.**
5. **6.4 Networking (TCP client/server).**
6. **6.5 Package layout of stdlib, documentation tests, examples converted to tests.**
   Exit: standard-library conformance tests; examples for files, networking,
   concurrency, FFI compile and run in CI.

## Phase 7 — Ecosystem

Formatter (CST-based, opinionated), language server (diagnostics, completion, goto,
hover, rename, formatting), debugger integration (DWARF + DAP or GDB/LLDB pretty
printers), package manager (`sushi.toml`/lockfile, registry, fetch/build/test),
documentation generator (`##` doc comments), REPL deferred (not needed for native
goal). Exit: external users can create, build, test and publish a package.

## Phase 8 — Production readiness

Security review of runtime/FFI/unsafe; large fuzz campaigns; cross-platform CI;
performance benchmark suite vs Rust/C/C++/Go with reproducible scripts and environment
records; spec stabilization to 1.0; compatibility policy and migration tooling.
Exit: benchmark report published with raw data; no known soundness bugs; 1.0 spec.

## Sequencing rules

- No LLVM code before typed HIR and SIR verifier exist.
- No optimization before a correct unoptimized executable and debug/release
  differential tests.
- Every phase leaves `main` buildable; features land behind tests and spec updates.
- Time estimates are deliberately not given; milestones are gated on exit criteria.
