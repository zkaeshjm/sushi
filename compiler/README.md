# Compiler

**Status: Phase 2, milestone 2.2 complete.** The workspace implements the source
manager, diagnostics model/renderer, lexer, untyped AST and declaration/type parser
described in `architecture/compiler-architecture.md` §2–§4.2 and §10. Statement and
expression parsing, type checking, IR, backend and driver binary do not exist yet.
Function/method bodies, constant initialisers and `array ... with` lengths are raw
spans waiting for milestones 2.3 and 2.4.

## Implemented crates

- `crates/sushi-source` — `FileId`, byte `Span`s, `SourceMap`, UTF-8 validation, BOM
  stripping, line tables, CRLF-aware line text and one-based Unicode-scalar columns.
- `crates/sushi-diagnostics` — diagnostic codes (lexical `E0001`–`E0007`, parser
  `E0100`–`E0106`), severities, primary/secondary labels, notes, replacement
  suggestions with applicability, `DiagnosticBag`, and `HumanRenderer` for plain-text
  source snippets. The renderer handles gutter widths, tabs, multi-line spans,
  multiple files and out-of-bounds spans without panicking.
- `crates/sushi-syntax` — lexer, untyped AST and parser.
  - The total lexer produces tokens with exact byte spans, integers/decimals/text
    literals, keywords, punctuation, doc comments and `Error` tokens with
    diagnostics. Multi-word phrases stay as consecutive tokens for the parser. The
    lexer never panics on arbitrary validated UTF-8 input.
  - The AST has stable per-parse `NodeId`s and spans. The recursive-descent parser
    handles functions, structures, choices, contracts, implementations, constants,
    imports, externals, generics/bounds, method receivers and the complete type
    grammar, attaching `##` docs to top-level declarations. Syntax errors use
    `E0100`–`E0106`; type nesting is bounded at 64 levels. Bodies, constant
    initialisers and array lengths are captured as raw spans only.
  - Parser fuzz-smoke tests assert deterministic results and valid AST/span
    invariants over random Unicode, token soup and arbitrary UTF-8 bytes through
    `SourceMap`.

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

Milestones 2.0–2.2 have 87 integration tests: 11 for source maps/spans (including
invalid UTF-8, BOM, CRLF, Unicode, empty files and trailing newlines), 13 for
diagnostics and rendering (including an exact golden rendering with
primary/secondary spans, a note and a suggestion), 33 for the lexer (positive,
negative, edge-case, recovery, exact diagnostic rendering, keyword/spec sync and all
36 example files lexing with zero lexical errors), 4 lexer fuzz-smoke suites, 21 for
the parser (all declaration kinds, all type forms, deferred regions, contextual
`number`, recovery, all diagnostic codes, exact rendering and all 36 example files
parsing declarations/types with zero diagnostics), 1 golden AST suite (two exact
snapshots covering declarations and types) and 4 parser fuzz-smoke suites.

## Not yet implemented

Planned crates and milestones, created incrementally:

- `sushi-syntax` statement/expression/pattern parsers, extended recovery and
  conformance harness (milestones 2.3–2.5).
- `sushi-hir`, `sushi-types`, `sushi-ownership` — name resolution, type checking,
  borrow/move/region analysis (Phase 3).
- `sushi-ir`, `sushi-opt`, `sushi-llvm` — typed SSA IR, verifier, optimization passes
  and the LLVM 18+ backend (Phase 4+).
- `sushi-driver`, `runtime/src/` support — CLI, pipeline orchestration and runtime
  glue (Phase 4+).

See `architecture/roadmap.md` and risk R-01 in `architecture/risks.md`.
