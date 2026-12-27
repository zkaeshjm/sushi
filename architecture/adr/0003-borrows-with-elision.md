# ADR-0003: Borrow checking with elision, auto-borrowing and no lifetime syntax in v0.1

- **Status:** Accepted for Phase 1
- **Date:** 2026-12-27

## Context

Rust's borrow checker delivers memory safety without runtime overhead, but explicit
lifetime parameters (`&'a T`) and sigils are a recognized learning barrier. The brief
asks for borrowing "inferred whenever possible" and for beginner-readable code.

## Decision

1. Borrow types are written in words: `borrowed T` (shared read-only view) and
   `changing T` (exclusive mutable view). No `&`, `&mut`, `'a` syntax.
2. Borrows are created:
   - **automatically at call sites** when a parameter is declared `borrowed`/`changing`;
     the argument is a place expression and the borrow lasts as long as needed by the
     call and any returned borrow;
   - implicitly for method receivers (`this` is `borrowed` by default, `changing this`
     or `owning this` when declared);
   - implicitly when reading through `shared T` or `box of T` for borrowing contexts.
3. Lifetimes are inferred with non-lexical lifetimes; no lifetime parameters or
   annotations exist in v0.1 source.
4. **Elision rules** for returned borrows: tie to the borrowed receiver if one exists;
   otherwise to the unique borrowed parameter; more than one borrow source without a
   receiver is a compile error suggesting an owned return or borrowed receiver API.
5. **Borrowed views cannot escape** into struct/choice fields, generic container type
   arguments (except built-in `option`/`result` wrappers), closure captures, thread
   data, or `changing` returns.
6. `changing T` is affine: it can be reborrowed (suspending the original) or moved
   onward; a `set` through a `changing` binding writes to the referent.
7. `Copy` is structural and never applies to types implementing `Cleanup`; `clone` is
   explicit.

## Alternatives considered

- Full Rust-style lifetime syntax — rejected for v0.1 usability; may be added later as
  an opt-in for advanced APIs.
- No borrows (moves only, clone everywhere) — rejected: unacceptable performance and
  ergonomics.
- Universal reference counting — rejected in ADR-0002.

## Consequences

- Positive: simple signatures, no lifetime annotations in ordinary or most library
  code, zero-cost borrows.
- Negative: some APIs cannot be expressed (e.g. returning a view chosen from two
  borrowed inputs, self-referential structs, borrowed closures); these require owned
  results, indices, or future lifetime syntax. The borrow checker may reject programs
  a more expressive system would accept.
- Follow-up: track demand for explicit lifetimes; do not add ad hoc escape hatches.

## References

`specification/ownership.md`, `architecture/memory-architecture.md`,
`architecture/type-system.md` §8.
