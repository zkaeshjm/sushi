# ADR-0002: No tracing garbage collection; adopt a hybrid deterministic memory model

- **Status:** Accepted for Phase 1
- **Date:** 2026-12-27

## Context

The brief makes memory management the most important requirement: no manual
allocation in safe code, no tracing GC, deterministic reclamation, memory safety,
native performance, and ordinary programs that do not require ownership expertise.
Six alternatives were analyzed in
`architecture/research/memory-management-alternatives.md` and scored in
`architecture/research/decision-matrix.md`.

## Decision

Adopt the **OBRRSG hybrid**:

1. **Owned values** with move semantics, Copy for plain data, and deterministic
   compiler-inserted drops (including `Cleanup` destructors).
2. **Borrowed views** (`borrowed T`, `changing T`) verified by a non-lexical-lifetime
   borrow checker, with call-site auto-borrowing and elision rules instead of user
   lifetime parameters in v0.1.
3. **Scoped scratch regions** (`within scratch region ... end`) for bump allocation and
   bulk reclamation, with a compile-time no-escape rule.
4. **`shared T`** immutable reference-counted sharing (atomic only when transferred
   across threads); safe code cannot obtain mutable access, so shared cycles are
   unconstructible.
5. **`Arena of T` + `Handle of T`** generation-checked handles for cyclic graphs and
   stable-address storage; stale handles return `none`, never touch freed memory.
6. **`unsafe`/`external`** as the only boundary for raw pointers, FFI and unchecked
   operations.

Tracing GC and universal reference counting are explicitly rejected.

## Alternatives considered

- Tracing GC (Java/Go/Python) — violates the no-GC constraint and determinism.
- Universal reference counting (Koka Perceus, Swift ARC) — cycles leak or need weak
  references; per-operation cost everywhere; rejected as universal mechanism.
- Pure Rust-style ownership without the additions — fails the "no lifetime
  annotations in ordinary code" and cycle-ergonomics goals.
- Universal region inference — high implementation and error-message cost.
- Universal generational references (Vale) — runtime check on every reference and does
  not solve data races or leaks.

## Consequences

- Positive: zero-cost common case; deterministic destruction; cycles and immutable
  sharing are safe; each mechanism has a clear, testable rule set.
- Negative: four memory mechanisms increase implementation and teaching surface;
  arena handles cost a check per access; `shared` costs refcount traffic; scratch
  region escape rules may reject some programs that a GC would accept.
- Follow-up: interior mutability for `shared` data would invalidate the no-cycle proof
  and requires a new ADR.

## References

`architecture/research/decision-matrix.md`,
`architecture/memory-architecture.md`, `specification/memory-model.md`,
`specification/ownership.md`.
