# Sushi (provisional name)

**Sushi** is a statically typed, memory-safe, compiled systems programming language with a
controlled-English syntax and deterministic, automatic memory management.

> **Status: Phase 2 complete; Phase 3 core and Phase 4 native core implemented, including the algebraic-types milestone (option/result/user choices, pattern matching with guards, exhaustive/reachability diagnostics, `attempt` error propagation, ownership-aware cleanup) and the shared-payload layout + `box`/recursive-choice milestone.**
> The specification and architecture are Phase 1 design artifacts. A Rust workspace
> implements the source manager, diagnostics, lexer/parser, HIR/name resolution, type
> checker, ownership/borrow CFG engine, SIR with verifier, lowering, optimizer, textual
> LLVM 18 backend, native runtime subset and `sushi` driver. Ten examples run natively;
> collections, boxes/recursive values, closures and imported functions/choices remain
> outside the native subset. Benchmark results are recorded in `benchmarks/`; nothing
> here is a broad performance claim.

The name, file extension (`.sushi`), and all syntax are provisional until the
specification is ratified (see `architecture/adr/0001-name-and-syntax-style.md`).

## Design in one paragraph

Sushi programs read like structured English. Every statement begins with a reserved
keyword, blocks end with `end`, and there is no semicolon or brace syntax. Under the
surface it is a conventional, strongly typed, ahead-of-time compiled systems language:
nominal structs, tagged unions ("choices"), generics, contracts (interfaces), exhaustive
pattern matching, optionals and result-based error handling. Memory is managed without a
tracing collector: owned values are moved or copied, non-owning views are checked by a
borrow checker, immutable sharing uses reference counting, scratch regions give
deterministic bulk reclamation, and cyclic graphs use generation-checked handles into an
arena. Unsafe code is quarantined behind `unsafe ... end` and `external` declarations.

## Where to start

| Audience | Read |
| --- | --- |
| Evaluators / reviewers | `architecture/research/language-comparison.md`, `architecture/research/memory-management-alternatives.md`, `architecture/research/decision-matrix.md` |
| Language users | `specification/overview.md`, then the rest of `specification/` |
| Compiler contributors | `architecture/compiler-architecture.md`, `architecture/ownership-analysis.md`, `architecture/algebraic-types.md`, `architecture/repository-architecture.md`, `architecture/roadmap.md` |
| Example-driven readers | `examples/README.md` (35 complete programs) |

## Phase 1 deliverables

| # | Deliverable | Location |
| --- | --- | --- |
| 1 | Comparison of C, C++, Rust, Go, Python, Java, Swift, Vale, Koka | `architecture/research/language-comparison.md` |
| 2 | Memory-management alternatives analysis | `architecture/research/memory-management-alternatives.md` |
| 3 | Proposed hybrid memory architecture | `architecture/memory-architecture.md`, `specification/memory-model.md`, `specification/ownership.md` |
| 4 | Proposed type-system design | `architecture/type-system.md`, `specification/type-system.md` |
| 5 | Proposed controlled-English grammar | `architecture/grammar-design.md`, `specification/lexical-rules.md`, `specification/grammar.ebnf` |
| 6 | At least 30 complete example programs | `examples/` (35 programs, indexed in `examples/README.md`) |
| 7 | Preliminary EBNF grammar | `specification/grammar.ebnf` |
| 8 | Compiler architecture | `architecture/compiler-architecture.md` |
| 9 | Repository architecture | `architecture/repository-architecture.md` |
| 10 | Development roadmap | `architecture/roadmap.md` |
| 11 | Technical risks | `architecture/risks.md` |
| 12 | Architecture decision records | `architecture/adr/` (12 ADRs) |

## Repository map

```
specification/   normative language specification (the authority on valid programs)
architecture/    research, proposals, ADRs, roadmap, risk register
examples/        35 complete, hand-checked (not yet compiler-validated) programs
compiler/        Rust compiler workspace (Phase 2–3: source/diagnostics, syntax, HIR, type checker, ownership checker)
runtime/         Native runtime support library (Phase 5+)
standard-library/ Library specification modules and future sources
tools/           Formatter, language server, debugger, package manager (Phase 7+)
tests/           Test suites and conformance harness (populated with each milestone)
benchmarks/      Reproducible Sushi vs Rust algebraic-type benchmark runner and recorded results
documentation/   Tutorials, reference and architecture notes
```

## Honest limitations of the current draft

- The frontend and native core exist: `sushi-source` (files, spans, line tables),
  `sushi-diagnostics` (structured diagnostics and plain-text rendering),
  `sushi-syntax` (the lexer, untyped AST, parser and canonical debug printer),
  `sushi-hir`, `sushi-types`, `sushi-ownership`, `sushi-ir`, `sushi-lower`,
  `sushi-llvm`, `sushi-runtime`, `sushi-opt` and `sushi-driver` (full frontend, typed
  SSA IR with ownership and variant verification, lowering for structures/methods/
  operators/cleanup/choices/option/result/pattern matching/`attempt`/`option_or`/
  `result_or`, LLVM 18 textual backend, native runtime subset, optimizer and `sushi`
  CLI), covered by `cargo test --workspace` from `compiler/` (196 integration tests).
  The algebraic tests plus `recursive-types` compile and run natively through LLVM
  (`hello-world`,
  `variables`, `arithmetic`, `constants`, `conditions`, `loops`, `functions`,
  `structures`, `operator-overloading`, `destructors`); algebraic behavior and the
  recursive `box`-backed `Tree` example are covered by native driver tests. Shared
  payload storage is inline (no per-value heap) and boxes allocate only through the
  documented `sushi_alloc_box` contract. Layout is computed by one canonical
  `DataLayout` in `sushi-ir` (x86-64 SysV; unsupported targets are rejected), and
  SIR box liveness is verified with a path-sensitive CFG fixpoint. Collections,
  closures, generics beyond existing substitution and imported functions/choices
  remain outside the native subset; the rest of Phases 4–8 remains future work. The
  parser bounds type,
  statement, expression and pattern nesting at 64 levels (`E0106`).
- All 36 `.sushi` source files in the 35 example programs lex, parse the full grammar,
  round-trip through the debug printer, and pass the implemented type and
  ownership/borrow checks with zero diagnostics; ten core examples compile and run
  natively, while the others exercise features (collections, boxes, imports, closures,
  standard modules) still outside the native lowering subset. Borrow/region/sendability
  analysis remains an intentionally conservative first implementation with known limits
  (risk R-20), and algebraic lowering/semantics are documented in
  `architecture/algebraic-types.md`.
- Known grammar/whitespace boundaries are recorded as risk R-11: expression
  statements can absorb a following `(`, `[` or operator starter without newlines;
  `as` is contextual; an unqualified pattern call `foo(x)` parses as a binding `foo`
  followed by an expression statement `(x)` because zero-field cases are qualified;
  and a parameterless `taking` block closure whose first statement starts with an
  identifier is ambiguous with a closure parameter.
- LLVM 18 is not installed system-wide in this environment; the driver locates a
  local LLVM 18.1.3 `llc` via `SUSHI_LLC`, PATH, `/usr/lib/llvm-18/bin/llc`, or
  `/tmp/opencode/llvmroot/...`. Native and benchmark evidence uses this local toolchain
  (risk R-01).
- The EBNF has been written by hand; the full syntax parser parses every construct in
  all 36 example files, and `tests/conformance/` provides the initial rule-tagged
  manifest harness for lexical/parser diagnostics.
- Numeric scores in the decision matrix are documented engineering judgements, not
  measurements. The first reproducible Sushi-vs-Rust algebraic microbenchmarks and raw
  data now exist in `benchmarks/results/`; they show mixed results and do **not**
  support a zero-cost claim (risk R-08).
- Several deliberate v0.1 scope limits exist (no dynamic trait objects, no generic
  user impls, no borrowed closures, no async/await, limited unsafe operations). They are
  listed in `specification/compatibility.md` and `architecture/risks.md`.

## Contributing and license

See `CONTRIBUTING.md`. Licensed under the MIT License (`LICENSE`).
# sushi
