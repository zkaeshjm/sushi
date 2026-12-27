# ADR-0006: Errors as values; no exceptions; traps for unrecoverable faults

- **Status:** Accepted for Phase 1
- **Date:** 2026-12-27

## Context

The brief requires Result-based error handling and lists error-handling in the
language. Sushi also needs defined behaviour for bounds checks, division by zero,
allocation failure and explicit failure. Exceptions interact poorly with FFI and
deterministic destruction; exceptions as a general control-flow mechanism were
rejected in the research.

## Decision

1. Recoverable errors are ordinary values of type `result of T or E` with constructors
   `success(value)` and `failure(problem)`. Standard error type in the prelude:
   `structure Problem` with `message is text` (plus room for future fields).
2. Functions that can fail say so in their return type. There is no unchecked error
   propagation operator or exception unwinding.
3. `attempt EXPR [as NAME] otherwise PROBLEM ... end` is a statement form:
   - `EXPR` must have type `result of T or E`;
   - on `success`, `NAME: T` is bound after `end` (omitting `NAME` requires `T` to be
     `nothing`);
   - on `failure`, `PROBLEM: E` is bound in the handler; the handler may fall through,
     in which case the success binding is not definitely initialized and uses are
     rejected.
   `attempt` is sugar and does not add runtime overhead beyond the tag check; users
   can also use `inspect` on results.
4. **Traps** (defined, unrecoverable runtime failures) occur for: out-of-bounds list or
   array indexing, division/remainder by zero, integer `MIN divided by -1`, out-of-range
   `convert` numeric conversions, failed `unwrap`-style helpers that explicitly promise
   success, and allocation failure. A trap prints `runtime error: ...` and exits with a
   nonzero status. It is not undefined behaviour.
5. Traps do not run destructors (abort semantics); OS cleanup follows. Resource
   cleanup that must happen on recoverable failures uses `result` and explicit handling.
6. Integer overflow wraps (two's complement) and is not a trap; `checked_*` helpers in
   the stdlib return optionals.
7. FFI errors are returned as C error codes from `external` functions; safe wrapper
   functions translate them into `result`.

## Alternatives considered

- Exceptions with unwinding — rejected: runtime tables, FFI complexity, hidden control
  flow, conflicts with deterministic memory goals.
- Panic + unwind for traps — rejected in v0.1 to keep the backend simple and binary
  size small; abort is defined and honest about resource cleanup.
- Checked overflow traps — rejected as default for performance; wraparound is defined
  and memory-safe, checked helpers available.

## Consequences

- Positive: error paths are visible in types; no hidden unwinding; clean FFI; simple
  codegen.
- Negative: error propagation requires explicit handler blocks or chaining; traps skip
  destructors; `attempt` handlers that fall through require definite-initialization
  reasoning by users.

## References

`specification/error-handling.md`, `specification/undefined-behavior.md`.
