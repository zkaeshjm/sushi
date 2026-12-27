# ADR-0004: Static nominal type system with contracts, generics and monomorphization

- **Status:** Accepted for Phase 1
- **Date:** 2026-12-27

## Context

Sushi needs static typing, inference, generics, algebraic data types, interfaces,
optionals, results and pattern matching without implicit conversions or surprising
coercions. It must remain implementable and keep method resolution predictable.

## Decision

1. **Nominal types:** `structure` (product) and `choice` (tagged union); no structural
   typing, no classes or inheritance.
2. **Contracts** (interfaces) with explicit `implement Contract for Type` blocks,
   method signatures only, single receiver (`this`) with explicit `changing`/`owning`
   modes, and contract inheritance via `following`.
3. **Generics** on functions, structures, choices and contracts; bounds with
   `following`; call-site type inference via first-order unification and bidirectional
   expected types; **monomorphization** for all generic instantiations (zero-cost
   static dispatch).
4. **No dynamic trait objects** (`any Contract`) in v0.1; no default methods, no
   associated types, no generic methods, no generic user implementations. The standard
   library gets generic behaviour through compiler-known built-ins and free generic
   functions.
5. **No subtyping**; the only coercions are auto-borrowing/reborrowing,
   auto-dereference of `shared T`/`box of T` for read/borrow positions, and numeric
   literal adoption when the literal fits the expected numeric type. No implicit
   widening, narrowing or truthiness.
6. **Optionals and results** are built-in generic choices (`option of T`,
   `result of T or E`) with `some`/`none` and `success`/`failure`; no null.
7. **Exhaustive pattern matching** via `inspect`/`case`; unreachable cases are errors.
8. **Operator overloading** only through fixed contracts (`Addable`,
   `Subtractable`, `Multipliable`, `Dividable`, `Remainderable`, `Negatable`,
   `BitwiseNot`, `Equal`, `Ordered`) with same-type operands and fixed result types;
   logical operators, assignment and text concatenation are not overloadable.
9. **Local inference only** (no let-generalization): polymorphism comes from declared
   generic items.

## Alternatives considered

- Structural interfaces / duck typing — rejected: slower resolution, surprising
  accidental implementations, worse errors.
- Type erasure or GC-style dynamic dispatch everywhere — rejected: runtime cost and
  complexity; dynamic objects deferred.
- Hindley–Milner let-generalization — rejected for v0.1: harder errors and closures
  with mutable captures; explicit generic declarations suffice.
- Implicit numeric widening (C-style) — rejected: surprising conversions and bugs.

## Consequences

- Positive: predictable, fast, good error locality; monomorphized code is inlinable.
- Negative: more verbose declarations than dynamic languages; no heterogeneous lists
  of unrelated types by contract in v0.1; no shared generic code (code-size growth
  possible; deduplication mitigates).
- Follow-up: evaluate dynamic trait objects, generic impls/methods and associated
  types after v0.1 based on real user demand.

## References

`architecture/type-system.md`, `specification/type-system.md`.
