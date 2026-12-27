# ADR-0008: Unsafe code and FFI quarantine

- **Status:** Accepted for Phase 1
- **Date:** 2026-12-27

## Context

A systems language must call C libraries and occasionally perform raw memory
operations. The brief requires an explicitly isolated unsafe mechanism and a precise
UB policy; safe code must never require it for ordinary tasks.

## Decision

1. Safe Sushi cannot form raw pointers, dereference them, call `external` functions,
   or use unchecked memory operations. All such operations are confined to:
   - `external "symbol" function name with ... giving ...` top-level declarations;
   - `unsafe ... end` statement blocks, which may call `external` functions and use
     the raw operations `address of PLACE`, `load PTR as TYPE`, `store EXPR into PTR as
     TYPE`, and `null pointer to TYPE`.
2. `raw pointer to T` is a type usable only inside `unsafe` code and `external`
   signatures. It is not Sendable and cannot be stored in safe struct fields (the type
   checker rejects it outside unsafe/FFI contexts; passing raw pointers across
   safe/unsafe boundaries is allowed only as parameters/returns of `external` or as
   locals inside `unsafe`).
3. FFI-safe types in v0.1: `byte`, `small whole number`, `whole number`, `natural
   number`, `decimal`, `truth` (1 byte), `nothing`, and `raw pointer to T`. Structs are
   not passed by value across FFI in v0.1; pointers to them require explicit unsafe
   layout reasoning by the programmer. `external` functions use the platform C ABI.
4. `unsafe` blocks do not disable the borrow checker for safe values; they add raw
   capabilities. Calling an `external` function inside `unsafe` is unchecked by the
   compiler (arity/types are checked against the declaration; the declaration's
   correctness is the programmer's responsibility).
5. Undefined behaviour is possible only inside `unsafe`, in `external` functions or
   FFI callbacks, or due to a compiler/runtime bug. Safe code has no UB; runtime
   checks trap deterministically.
6. Library authors should expose safe wrappers around unsafe internals; the standard
   library's OS bindings are implemented with a small reviewed unsafe core in the
   runtime.
7. FFI callbacks (C calling Sushi) are out of scope for v0.1; `external` functions are
   called from Sushi only.

## Alternatives considered

- No unsafe language construct (everything through compiler intrinsics) — too
  inflexible for systems work and FFI.
- C++-style `unsafe` blocks plus raw pointer arithmetic in v0.1 — deferred; alignment,
  pointer arithmetic and lifetimes of raw pointers need a careful design. v0.1 offers
  only address/load/store/null intrinsics.
- Extern blocks implicitly safe — rejected; calls into unknown code cannot be
  guaranteed safe.

## Consequences

- Positive: small auditable unsafe surface; safe-code guarantees are clear; FFI works
  for scalar/pointer APIs.
- Negative: v0.1 cannot easily pass strings/structs to C without manual pointer
  handling; no inline assembly, no custom allocators, no callbacks; unsafe syntax is
  deliberately minimal. Raw pointer operations can violate all memory guarantees and
  trap/UB policy applies inside `unsafe`.

## References

`specification/undefined-behavior.md`, `specification/standard-library.md` (FFI
section), `architecture/risks.md` R-09/R-19.
