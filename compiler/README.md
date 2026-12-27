# Compiler

**Status: Phase 2 complete; Phase 3 core and Phase 4 native-core/algebraic milestone
implemented.** The workspace implements the source manager, diagnostics, lexer, untyped
AST, full parser, canonical debug printer, syntax conformance runner, HIR/module
interfaces, type checker with generic inference/exhaustiveness/guards/contract
resolution, ownership/borrow/region/Sendable analysis including CFG data-flow and drop
flags, SIR with structural/ownership/variant verification, lowering for the core
subset plus choices/option/result/patterns/`attempt`/fallbacks, textual LLVM 18
backend, optimizer, runtime subset and `sushi` driver/CLI. Collections, boxes,
closures, imported functions/choices and full generic monomorphization remain outside
the native subset.

## Implemented crates

- `crates/sushi-source` — `FileId`, byte `Span`s, `SourceMap`, UTF-8 validation, BOM
  stripping, line tables, CRLF-aware line text and one-based Unicode-scalar columns.
- `crates/sushi-diagnostics` — diagnostic codes (lexical `E0001`–`E0007`, parser
  `E0100`–`E0108`, resolution `E0200`–`E0205`, types `E0300`–`E0317`, ownership
  `E0400`–`E0409`), severities, primary/secondary labels, notes, replacement
  suggestions with applicability, `DiagnosticBag`, and `HumanRenderer` for plain-text
  source snippets. The renderer handles gutter widths, tabs, multi-line spans,
  multiple files and out-of-bounds spans without panicking.
- `crates/sushi-syntax` — lexer, untyped AST and parser.
  - The total lexer produces tokens with exact byte spans, integers/decimals/text
    literals, keywords, punctuation, doc comments and `Error` tokens with
    diagnostics. Multi-word phrases stay as consecutive tokens for the parser. The
    lexer never panics on arbitrary validated UTF-8 input.
  - The AST has stable per-parse `NodeId`s and spans. The recursive-descent parser
    with precedence climbing handles functions, structures, choices, contracts,
    implementations, constants, imports, externals, generics/bounds, method receivers,
    the complete type grammar, all statement forms (`remember`, `set`, `show`,
    `give back`, `when`, `repeat`, `inspect`, `attempt`, `within scratch region`,
    `unsafe`, `stop`/`continue repeating`, `store` and expression statements),
    expressions with the full precedence/associativity table (`or`, `and`, prefix
    `not`, single non-associative comparisons, bitwise operators, shifts,
    `joined with`, arithmetic, unary, postfix, calls with named/positional arguments,
    collections, closures, `some`/`success`/`failure`/`box`/`unbox`, `address of`,
    `load`, `null pointer`, `convert`), place chains and the full pattern grammar,
    with structured blocks and `##` docs attached to top-level declarations. Syntax
    errors use `E0100`–`E0108`; type, statement, expression and pattern nesting are
    bounded at 64 levels (`E0106`). Over-deep delimited expressions recover to their
    closer and over-deep patterns are skipped iteratively; `Missing` placeholder nodes
    occur only in parses with diagnostics.
  - `debug_print(module, _source)` emits canonical, parseable Sushi source from the
    AST for round-trip testing: declarations, types, statements, expressions, places
    and patterns are printed from AST nodes with canonical indentation, explicit AST
    parentheses are retained, decimal literals always carry a decimal point, and
    documentation comments and escaped text are preserved. Non-documentation
    comments (including comments inside expressions) are not represented in the AST
    and are dropped; it is a debug tool, not a lossless formatter.
  - Parser fuzz-smoke tests assert deterministic results and valid AST/span
    invariants over random Unicode, token soup, statement fragments and arbitrary
    UTF-8 bytes through `SourceMap`, and verify that diagnostic-free parses contain
    no `Missing` nodes.

The workspace forbids `unsafe` code and has no external crate dependencies. Rust
1.101.0 (with `rustfmt` and `clippy`) is pinned in the repository-root
`rust-toolchain.toml`. LLVM is not required until Phase 4 and is not installed yet.

## Commands

Run from `compiler/`:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Regenerate the golden AST snapshots after an intentional AST/debug-format change
with `SUSHI_UPDATE_GOLDEN=1 cargo test -p sushi-syntax --test golden`.

The workspace has 196 integration tests (milestones 2.0–4 plus ownership engine v1,
the algebraic-types milestone, the shared-payload layout + box/recursive milestone,
and the target-aware layout + path-sensitive box-verifier milestone):
11 for source maps/spans (including
invalid UTF-8, BOM, CRLF, Unicode, empty files and trailing newlines), 13 for
diagnostics and rendering (including an exact golden rendering with
primary/secondary spans, a note and a suggestion), 33 for the lexer (positive,
negative, edge-case, recovery, exact diagnostic rendering, keyword/spec sync and all
36 example files lexing with zero lexical errors), 4 lexer fuzz-smoke suites, 45 for
the parser (all declaration kinds, all type forms, all 17 statement forms, expression
precedence/associativity, unary/pointer/conversion/collection/postfix forms,
closures, place chains, all pattern forms, comparison/`not` rules, malformed
expression/pattern/place diagnostics, contextual `as`/`number`, depth-64 recovery,
exact rendering and all 36 example files parsing the full grammar with zero
diagnostics), 1 golden AST suite (three exact snapshots covering declarations, types
and statements), 4 parser fuzz-smoke suites and 7 debug-printer round-trip suites
(all 36 example files, all statement/declaration forms, expressions/closures/patterns
and literal formatting, empty modules, escapes and canonical whitespace), plus 1
conformance-runner suite over 18 manifest cases (full syntax, all lexical/parser
diagnostic codes and multi-error recovery), 4 HIR interface tests, 7 type-checker
tests, 5 ownership AST/CFG integration tests, 7 CFG ownership-v1 tests, 6 native
ownership tests, 4 SIR variant-verifier tests, 5 SIR ownership-verifier tests, 3
optimizer tests, 3 native core/driver tests, and 8 algebraic native/diagnostic tests.
All 35 example programs pass syntax, type and ownership checks with zero diagnostics;
ten core examples and the algebraic test programs compile and run natively.

## Not yet implemented

Planned crates and milestones, created incrementally:

- Remaining Phase 4 features (lists/maps, closures, full generic monomorphization,
  imported/standard-library lowering, more optimization passes, release `-O` driver
  path, a pointer-based algebraic representation to recover shared-layout
  performance) and Phases 5–8 (full memory system, standard-library implementation,
  tools, broader benchmarks). Boxes/recursive choices are native now; collections
  remain.
- Algebraic types, pattern matching/guards, `attempt` and ownership cleanup semantics
  are documented in `../../architecture/algebraic-types.md` and
  `../../architecture/ownership-analysis.md`; benchmark methodology/results are in
  `../../benchmarks/README.md`.
- `sushi-driver`, `sushi-opt`, `sushi-llvm`, `sushi-runtime` — CLI, pipeline,
  optimizer, LLVM 18 textual backend and native runtime subset exist for the
  implemented native subset (core examples plus algebraic tests).

See `architecture/roadmap.md` and risk R-01 in `architecture/risks.md`.

Ownership, borrow checking and drop tracking are documented formally in `../../architecture/ownership-analysis.md`.
