# Contributing to Sushi

Sushi is in **Phase 2 (compiler frontend)**, completed through milestone 2.5. The Phase 1
review gate is still open, so compiler work proceeds milestone by milestone with tests
and honest status notes rather than broad feature claims.

## Ground rules

1. **The specification is the authority.** If behaviour and `specification/` disagree,
   that is a bug in one of them; never silently change behaviour or the spec.
2. **No invented semantics.** Every feature needs grammar, typing rules, ownership
   rules, runtime semantics and tests before it is called complete.
3. **No fake implementations.** The interpreter is not the compiler, and examples must
   be checked against the real frontend once it exists.
4. **No tracing garbage collector.** This is a hard project constraint.
5. **No manual memory management in safe code.** Raw pointers, FFI and unchecked
   operations live behind `unsafe` or `external`.
6. **Record decisions.** Significant changes require an ADR in `architecture/adr/`.
7. **Report limitations honestly.** Never publish benchmark numbers without a script,
   environment record and raw output.

## Reviewing Phase 1

Useful review comments right now:

- Contradictions between `specification/grammar.ebnf` and any example in `examples/`.
- Unsound combinations in the ownership/borrowing rules.
- Missing static rules for a feature claimed in `specification/`.
- A grammar construct that is ambiguous or not LL(k) for a documented `k`.
- Standard-library signatures that cannot be implemented under the memory model.

## Workflow for later phases

- Branch from `main`; keep each change independently buildable and testable.
- From `compiler/`, run `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`; later add the conformance suite.
- Add positive, negative, edge-case and regression tests for every language change.
- Update `CHANGELOG.md`, the relevant specification chapter and any affected ADR.

## Style

- Markdown: one sentence per line is welcome; wrap at ~100 columns.
- EBNF: one production per line, terminals in double quotes, comments in `(* ... *)`.
- Rust: `rustfmt` defaults, `clippy` clean, `unsafe` forbidden in compiler crates
  unless reviewed and documented.
- Commit messages: imperative mood, reference the spec section or ADR.
