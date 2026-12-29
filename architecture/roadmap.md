# Development roadmap

**Status:** Phase 2 complete; Phase 1 review gate open; Phase 3 core, Phase 4 native
core, the algebraic-types milestone, the shared-payload-layout + box/recursive
milestone, the target-aware-layout + path-sensitive-box-verifier milestone, the heap
provenance/interprocedural ownership-contracts milestone, the heap provenance
soundness-hardening milestone, the typed shared-payload choice milestone (M16) and the
generic monomorphization milestone (M17) are implemented (**227 workspace tests**;
reproducible algebraic and generic benchmarks recorded under `benchmarks/`).
Milestone 18 (native collections) is complete for its documented supported subset;
Milestone 19 (closures) remains not started/blocked in
`architecture/master-implementation-status.md`. Phases 4.5-4.6 and 5-8 remain future
work; each phase has explicit exit criteria and no phase starts before the previous
one produces a buildable, testable state.

## Phase 1 — Research, architecture, specification (documents complete; review gate open)

Deliverables: research comparison, memory alternatives, decision matrix, proposals for
memory/type/grammar, EBNF, 35 examples, compiler and repository architecture, roadmap,
risk register, 12 ADRs, normative specification chapters.

**Exit criteria (review gate):**

- [x] Deliverables written and internally cross-referenced.
- [ ] Human/technical review of the specification (open items in `architecture/risks.md`).
- [ ] EBNF validated against all 35 examples (the full syntax parser covers
      declarations, types, statements, expressions, places and patterns in all 36
      example files through milestone 2.4; formal rule-by-rule conformance manifests
      remain milestone 2.5 and human review remains open).
- [ ] No unresolved contradictions between spec chapters (review checklist).
- [x] Rust/Cargo toolchain available for Phase 2 (Rust 1.101.0 pinned in
      `rust-toolchain.toml`). LLVM 18+ is still not installed and is required from
      Phase 4 (risk R-01).

## Phase 2 — Frontend (complete)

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
4. [x] **2.3 Parser for statements.** All control flow, `attempt`, `inspect`, regions and
   `unsafe` parse into structured statement/block AST; expressions and patterns are
   deferred spans until milestone 2.4. Exit met: `debug_print(module, source)` emits
   canonical parseable Sushi and round-trip tests pass for all 36 example files, all
   17 statement forms, empty modules, escapes, deferred comments and canonical
   whitespace. `cargo test --workspace` passes 105 integration tests (11 source, 13
   diagnostics, 33 lexer, 4 lexer fuzz-smoke, 33 parser, 1 golden AST suite with three
   exact snapshots, 4 parser fuzz-smoke, 6 round-trip); all 36 example files parse
   declarations/types/statements with zero diagnostics; clippy and rustfmt checks are
   clean. Diagnostics add `E0107` expected pattern; statement nesting and pattern
   scanning are bounded at 64 levels. Known grammar boundaries (contextual `as`;
   expression statements absorbing a following `(`/`[`/operator starter without
   newlines) are recorded in R-11.
5. [x] **2.4 Expression parser + patterns.** Precedence/associativity, closures, calls,
   paths, struct/choice construction syntactically, full pattern grammar. Exit met:
   expression, place and pattern AST nodes replace the milestone 2.3 deferred spans;
   precedence climbing implements the grammar's precedence/associativity and
   non-associative comparisons; all expression and pattern forms parse; `E0108`
   expected place was added; expression and pattern nesting are bounded at 64 levels
   with `E0106` and local over-deep recovery; `Missing` placeholders appear only with
   diagnostics (fuzz-smoke enforced). `debug_print` prints expressions, places and
   patterns canonically from the AST (no raw slices; comments dropped). `cargo test
   --workspace` passes 117 integration tests (11 source, 13 diagnostics, 33 lexer, 4
   lexer fuzz-smoke, 44 parser, 1 golden AST suite with three exact snapshots, 4
   parser fuzz-smoke, 7 round-trip); all 36 example files parse the full implemented
   grammar with zero diagnostics and round-trip; clippy and rustfmt checks are clean.
   Known grammar boundaries (`foo(x)` pattern splitting, parameterless `taking` block
   closure ambiguity, contextual `as`, expression-statement absorption) are recorded
   in R-11.
6. [x] **2.5 Parser recovery + conformance harness.** Multiple diagnostics per file;
   conformance manifest runner. Exit met: `tests/conformance/manifest.tsv` and the
   `sushi-syntax` conformance runner cover a full-syntax positive case, every lexical
   and parser diagnostic code (`E0001`–`E0007`, `E0100`–`E0108`), and a multi-error
   file with recovery to later declarations. A parser regression test asserts all
   four errors from one file and verifies the recovered AST. `cargo test --workspace`
   passes 119 integration tests; clippy and rustfmt checks are clean. Phase 2 exit
   gate met.

## Phase 3 — Semantic engine (core implemented)

- [x] **3.0 HIR + module interfaces/name resolution.** `sushi-hir` collects module
  interfaces, resolves types/imports/visibility, checks duplicates and implementation
  method conformance; all 35 examples resolve.
- [x] **3.1 Type representation + primitive checking.** `sushi-types` checks literals,
  operators, conversions, Displayable, conditions and expressions with typed side
  tables.
- [x] **3.2 Generics, structures, choices, contracts, impls, method resolution.**
  First-order unification, occurs check, bounds, constructors/named args, built-in and
  user methods and operator overloading.
- [x] **3.3 Pattern checking + exhaustiveness.** Choice/option/result/truth/bool
  coverage and duplicate/unreachable cases.
- [x] **3.4 Control flow + definite initialization/return checking.** Flow-sensitive
  attempt/pattern lifetimes, missing-return diagnosis and loop-control checks.
- [x] **3.5 Ownership analysis.** Moves, copies, partial fields, move in/out of loops,
  closure capture moves and use-after-move diagnostics.
- [x] **3.6 Borrow checker (core).** Exclusive/immutable borrow conflict tracking,
  changing/borrowed views, auto-borrow call arguments, loop and pattern borrows.
  Known limit: statement/expression-scoped rather than full CFG NLL for returned
  borrows.
- [x] **3.7 Region-escape and Sendable/Shareable checks (core).** Scratch-region
  escape diagnostics and thread/channel boundary Sendable checks; conservative
  heuristics documented in the changelog.
- 15 new integration tests (134 total); all 35 examples pass type + ownership checks.
  Further borrow/region conformance refinement remains before a full Phase 3 exit
  claim, alongside the Phase 4+ pipeline.

## Phase 4 — Native compiler (first executable; SIR core started)

1. [x] **4.0 SIR definition + builder + verifier (core).** `sushi-ir` defines typed
   SSA functions/blocks/values, constants/operators/calls/drops/branches/returns,
   stack slots/conversions and verifies structural/type invariants.
2. [x] **4.1–4.2 Core lowering + LLVM backend + runtime + driver (subset).**
   `sushi-lower`, `sushi-llvm`, `sushi-runtime` and `sushi-driver` compile and execute
   10 examples natively through LLVM 18 (`llc` + `cc`): hello-world, variables,
   arithmetic, constants, conditions, loops, functions, structures,
   operator-overloading and destructors. 3 native integration tests
   assert exact output. `sushi-opt` adds constant folding and dead-code elimination
   with verification before and after (3 tests). Workspace total 162 tests (ownership engine v1 added: CFG data-flow, borrow checker, drop flags, SIR ownership verifier and 18 new tests).
   Structures, methods/operator dispatch and cleanup dropping are implemented;
   choices/collections, boxes, full ownership lowering and generics/contracts/closures
   (4.3–4.5) remain.
2. **4.1 Lowering for primitives, arithmetic, control flow, functions, calls, locals.**
3. **4.2 LLVM backend for SIR core; linker driver; runtime stub (`trap`, `show`).**
   Exit: `hello-world.sushi` compiles and runs natively with `-O0`.
4. **4.3 Aggregates, choices, pattern matching, globals/constants, option/result.**
   Core structures/methods/operators/cleanup, choices, option/result, nested
   patterns/exhaustiveness/reachability/`guarded by`, `attempt`, `option_or`/
   `result_or`, ownership-aware cleanup, shared-payload tagged layout (with
   zero-sized `nothing` payloads) and generated drop glue are implemented and
   tested (see `architecture/algebraic-types.md`). Collections/closures/imports
   remain.
5. **4.4 Ownership lowering: drops, Cleanup, moves, drop flags; bounds/div checks.**
   CFG ownership/borrow analysis and SIR ownership verifier implemented for the
   native subset, including algebraic payload cleanup, guards, `attempt` and early
   exits; runtime drop flags guard conditional/partial destruction.
6. **4.5 Generics monomorphization, contracts (static dispatch), closures.**
   Boxes (`box`/`unbox`, unique heap ownership, auto-deref borrows, recursive
   destruction), recursive choice types, and deterministic full generic
   monomorphization (`sushi-mono`: concrete instances only, bounds/arity validation,
   expanding-recursion diagnostics, collision-free symbols, per-instance ownership
   checks) are implemented natively; allocation failure aborts with an explicit
   runtime message after `sushi_alloc_box` fails. Lists/maps, closures, imported
   generic bodies and a pointer-based algebraic representation (to recover
   shared-layout performance) remain here.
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

*Benchmark subset started:* algebraic-type microbenchmarks comparing Sushi and Rust
exist under `benchmarks/` with a reproducible runner, environment record, raw timings,
allocation-call checks and generated IR/assembly samples. They show mixed results and
do not claim zero-cost behavior. Full C/C++/Go cross-language suite and hardening
remain future work.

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
