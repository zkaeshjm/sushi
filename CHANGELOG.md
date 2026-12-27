# Changelog

All notable changes to the Sushi language project are recorded here. The project
follows a milestone-based pre-1.0 process; the language version is `0.1-draft` until the
Phase 1 specification is ratified.

## [Unreleased] — Phase 2: Compiler frontend

### Added — milestone 2.2 (AST + declaration/type parser)

- Untyped AST in `sushi-syntax` for modules, all eight top-level declaration kinds,
  visibility, documentation comments, generic parameters and bounds, parameters and
  method receivers, and every type form. Every node carries a stable per-parse
  `NodeId` and an exact byte `Span`.
- Recursive-descent parser (`parse`/`parse_file`) for functions, structures, choices,
  contracts, implementations, constants, imports, externals, generics/bounds,
  receivers and types. `##` doc comments attach to the next top-level declaration.
- Milestone boundary: function/method bodies, constant initialisers and
  `array ... with <expression>` lengths are captured as raw spans, not parsed or
  validated; statement and expression parsing arrive in milestones 2.3 and 2.4.
- Syntax diagnostics in `sushi_diagnostics::codes`: `E0100` expected token, `E0101`
  expected identifier, `E0102` expected type, `E0103` unexpected token, `E0104`
  missing `end`, `E0105` expected expression and `E0106` type nesting too deep
  (bounded at 64 levels to prevent stack exhaustion). Diagnostics are sorted by
  source position and recover at declaration/member boundaries.
- 26 new integration tests (21 parser positive/negative/edge/recovery/diagnostic-
  rendering tests, 1 golden AST suite with exact snapshots for declarations and type
  forms, and 4 deterministic parser fuzz-smoke tests), bringing the workspace suite to
  87 tests. All 36 example files parse declarations and types with zero diagnostics
  (bodies and deferred expressions remain unparsed).
- Known specification ambiguity recorded for resolution (risk R-11): in a generic
  contract, `following` can parse either as a type-parameter bound or as a
  supercontract list. The parser greedily attaches it to the type parameter and a
  regression test pins that behaviour until the spec is clarified.

### Added — milestone 2.1 (lexer)

- New `sushi-syntax` crate providing the lexer for validated UTF-8 source text:
  identifiers, all 102 reserved words including `Self`, punctuation, integer and
  decimal literals, decoded text literals with Unicode escapes, line/block/doc
  comments, exact byte spans and an always-final EOF token.
- Total, non-panicking error recovery: malformed lexemes produce `Error` tokens and
  every lexical error has a diagnostic with a stable code in
  `sushi_diagnostics::codes`: `E0001` invalid character with keyword hints, `E0002`
  invalid identifier, `E0003` unterminated block comment, `E0004` unterminated text
  literal, `E0005` invalid escape, `E0006` malformed number, `E0007` number out of
  range. A literal with multiple invalid escapes is one `Error` token with one
  diagnostic per bad escape.
- `##` documentation comments are collected per line with their text and spans;
  they produce no tokens. Multi-word Sushi phrases remain parser concerns, not
  lexer tokens.
- 37 new integration tests (33 lexer behavior/golden/recovery tests and 4
  deterministic fuzz-smoke tests). The lexer test suite includes a synchronization
  check against the specification's reserved-word list and lexes all 36 `.sushi`
  example files with zero lexical errors.
- Specification correction: `choice` and `from` were grammar terminals missing
  from the reserved-word list; both are now reserved, making the exhaustive list
  101 words plus `Self` (102 keywords). A test now keeps the spec list and
  `Keyword::ALL` in sync.

### Added — milestone 2.0 (workspace, source manager, diagnostics)

- Rust workspace under `compiler/` with `sushi-source` and `sushi-diagnostics` crates;
  Rust 1.101.0 is pinned in `rust-toolchain.toml`.
- Source manager: UTF-8 validation, BOM stripping, `FileId`, byte spans, CRLF-aware line
  tables, Unicode-scalar columns and line/column lookup.
- Diagnostics skeleton: stable codes, severities, primary and secondary labels, notes,
  replacement suggestions with applicability, diagnostic bags, and plain-text rendering
  with source snippets, gutter alignment, tabs, multi-line spans and multiple files.
- 24 integration tests covering positive, negative and edge cases, including an exact
  golden rendering of a hand-written Sushi source sample.

### Not yet implemented

- Statement, expression and pattern parsers, extended recovery and conformance
  harness (milestones 2.3–2.5). Bodies, constant initialisers and array lengths are
  currently raw spans.
- Semantic engine, ownership/borrow checking, SIR, LLVM backend, runtime, standard
  library, tooling and benchmarks.

## [Unreleased] — Phase 1: Research, architecture and formal specification

### Added

- Research comparison of C, C++, Rust, Go, Python, Java, Swift, Vale and Koka.
- Analysis of six memory-management strategies and a weighted decision matrix.
- Proposed hybrid memory architecture: ownership/moves, inferred borrows, scoped
  regions, immutable shared reference counting, and generational arena handles.
- Proposed type system, controlled-English grammar and preliminary EBNF.
- Normative specification chapters: overview, lexical rules, grammar, types, ownership,
  memory model, concurrency, error handling, standard library, compatibility and
  undefined-behaviour policy.
- 35 complete example programs with an index (hand-checked, not yet compiled).
- Placeholder READMEs for future compiler, runtime, standard-library, tools, tests,
  benchmarks and documentation areas.
- Compiler architecture, repository architecture, roadmap and risk register.
- Twelve architecture decision records (ADR-0001 through ADR-0012).

### Clarified

- Added `unbox(e)` as a reserved built-in expression form, matching its existing use
  in the ownership, memory-model and arena specifications.
- Clarified mutability of `attempt` success bindings, pattern bindings, loop variables
  and owned versus borrowed parameters.
- Clarified the `arenas.with_value` signature: the action returns `nothing` and
  `with_value` returns `truth`.

### Not implemented at the end of Phase 1

- Compiler frontend (Phase 2), semantic engine (Phase 3), LLVM backend (Phase 4),
  memory-system implementation (Phase 5), standard library (Phase 6), ecosystem
  (Phase 7), production hardening (Phase 8).
- No benchmarks have been run and no performance claims are made.
