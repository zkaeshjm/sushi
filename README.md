# Sushi (provisional name)

**Sushi** is a statically typed, memory-safe, compiled systems programming language with a
controlled-English syntax and deterministic, automatic memory management.

> **Status: Phase 2 — compiler frontend in progress (milestone 2.2 complete).**
> The specification and architecture are Phase 1 design artifacts. A Rust workspace now
> contains the source manager, diagnostics, lexer and an untyped AST with a parser for
> top-level declarations, signatures and types. Statement and expression parsing, type
> checking, IR, backend and runtime do not exist yet. Nothing here is a claim of
> measured performance or broad implemented functionality.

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
| Compiler contributors | `architecture/compiler-architecture.md`, `architecture/repository-architecture.md`, `architecture/roadmap.md` |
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
compiler/        Rust compiler workspace (Phase 2: source manager, diagnostics, lexer, declaration/type parser)
runtime/         Native runtime support library (Phase 5+)
standard-library/ Library specification modules and future sources
tools/           Formatter, language server, debugger, package manager (Phase 7+)
tests/           Test suites and conformance harness (populated with each milestone)
benchmarks/      Reproducible benchmark harnesses (Phase 8; no results yet)
documentation/   Tutorials, reference and architecture notes
```

## Honest limitations of the current draft

- Only milestones 2.0–2.2 of the compiler exist: `sushi-source` (files, spans, line
  tables), `sushi-diagnostics` (structured diagnostics and plain-text rendering) and
  `sushi-syntax` (the lexer, untyped AST and parser for top-level declarations,
  signatures and types), covered by `cargo test --workspace` from `compiler/`.
  Function and method bodies, constant initialisers and `array ... with` lengths are
  captured as raw source spans, not parsed or validated; there is no statement or
  expression parser, type checker, IR, backend, runtime, standard library or tooling
  yet.
- All 36 `.sushi` source files in the 35 example programs lex and pass the
  declaration/type parser with zero diagnostics, but bodies and expressions are not
  parsed, and nothing has been compiled or executed; syntax and semantic errors may
  remain (risk R-20).
- LLVM 18+ is not installed yet; it is required from Phase 4, not for milestones
  2.0–2.2.
- The EBNF has been written by hand and is not yet fully machine-validated;
  milestone 2.2 covers declarations and types only.
- Numeric scores in the decision matrix are documented engineering judgements, not
  measurements. No benchmark results exist and none are claimed.
- Several deliberate v0.1 scope limits exist (no dynamic trait objects, no generic
  user impls, no borrowed closures, no async/await, limited unsafe operations). They are
  listed in `specification/compatibility.md` and `architecture/risks.md`.

## Contributing and license

See `CONTRIBUTING.md`. Licensed under the MIT License (`LICENSE`).
# sushi
