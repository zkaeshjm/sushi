# Error handling

**Status:** Normative for Sushi 0.1-draft.

## 1. Principles

1. Recoverable failure is part of a function's type: `result of T or E`.
2. Absence is part of a value's type: `option of T`; there is no null.
3. There are no exceptions, no stack unwinding, no hidden `throw` or `try`.
4. Defined runtime faults that cannot reasonably be recovered (bounds, division by
   zero, out-of-range `convert`, allocation failure) are **traps**, documented in
   `undefined-behavior.md`.
5. Destructors (`Cleanup`) cannot fail recoverably; they run deterministically except
   on traps.

## 2. `option of T`

Built-in choice:

```
define choice Option of T
    some with value as T
    none
end
```

(Surface spelling: type `option of T`, values `some(e)` and `none`; patterns
`some(p)` and `none`.)

- `some(e)` moves/copies `e` into `T`; `none` requires an expected type to determine
  `T`.
- Pattern matching must cover `some` and `none` or provide `otherwise`/a binding.
- No implicit unwrapping, no truthiness. Use `inspect`/`case`, or standard helpers
  listed in `standard-library.md`.

## 3. `result of T or E`

Built-in choice:

```
define choice Result of T, E
    success with value as T
    failure with problem as E
end
```

(Surface spelling: type `result of T or E`, values `success(e)` and `failure(e)`;
patterns `success(p)` and `failure(p)`; type arguments are written in order with `or`
as separator: `result of text or Problem`.)

- `success(e)` and `failure(e)` construct the two cases.
- `T` or `E` may be `nothing` (e.g. `result of nothing or Problem`).
- Pattern matching must cover both cases or use a catch-all.
- The prelude provides the canonical error type:

```
public define structure Problem
    message is text
end
```

`Problem` implements `Displayable` (its text is `message`), `Cloneable`, and `Equal`
(message equality). Users construct `Problem(message = "...")`; library functions
return `failure(Problem(message = "..."))`.

## 4. `attempt` statement

```
attempt EXPRESSION [as NAME]
otherwise PROBLEM_NAME
    HANDLER
end
```

Static rules:

- `EXPRESSION` MUST have type `result of T or E`.
- If `NAME` is present, on success `NAME: T` is bound as an immutable local in the
  remainder of the enclosing block. If `NAME` is omitted, `T` MUST be `nothing`.
- On failure, `PROBLEM_NAME: E` is bound in `HANDLER` (owned if non-Copy; moved out of
  the failure payload).
- `HANDLER` is a block. If it can fall through, then `NAME` is NOT definitely
  initialized after `end` and any use of it is a compile-time error. To use `NAME`
  after `end`, every path through `HANDLER` must diverge (`give back`, `stop
  repeating`, `continue repeating`). If `NAME` is omitted (`T = nothing`), fallthrough
  is harmless and execution continues after `end` on both paths.
- `attempt` may appear anywhere a statement may appear. It introduces no new runtime
  mechanism: evaluating `EXPRESSION` yields a tagged value; success binds the moved
  payload, failure runs `HANDLER` with the error payload. The successful result is not
  double-dropped.

Dynamic semantics:

1. Evaluate `EXPRESSION` once.
2. If `success(v)`: bind `NAME` (or discard `nothing`) and continue after `end`;
   `HANDLER` is not run.
3. If `failure(e)`: bind `PROBLEM_NAME` to `e` and execute `HANDLER`. If it returns
   normally, continue after `end` (with `NAME` uninitialized; only valid when `NAME` is
   absent). If it diverges, control leaves as written.

Example:

```
attempt filesystem.read_text("config.txt") as content
otherwise problem
    show "cannot read config: " joined with problem.message
    give back 1
end
show content
```

## 5. Propagating errors

To return an error to the caller, return `failure(problem)` explicitly:

```
define load_number with path as borrowed text giving result of whole number or Problem
    attempt filesystem.read_text(path) as content
    otherwise problem
        give back failure(problem)
    end
    attempt mathematics.parse_whole_number(content) as number
    otherwise problem
        give back failure(problem)
    end
    give back success(number)
end
```

This is deliberately explicit. There is no postfix `?` operator. Desugaring `attempt`
into a match shows it is ordinary control flow; pattern matching on `result` works
equally well when both outcomes produce values:

```
inspect filesystem.read_text("a.txt")
case success(content)
    show content
case failure(problem)
    show problem.message
end
```

## 6. Recoverable vs trapping failures

| Failure | Classification | Behaviour |
| --- | --- | --- |
| File not found, permission denied, network error, parse failure | Recoverable | Returned as `failure(Problem)` |
| Index out of bounds on list/array/`text`? (text is not indexable by `[]` in v0.1), `[]` on list/array | Trap | Process aborts after `runtime error: index out of bounds` |
| Integer division/remainder by zero, `whole number` MIN / -1 | Trap | Abort |
| Integer overflow in `+ - *`, unary minus, shifts | Defined wrap | No error |
| Floating point division by zero / invalid operations | IEEE-754 | NaN/infinity per IEEE-754; no trap |
| `convert` integer/decimal out of range, decimal→int NaN/inf | Trap | Abort |
| Allocation failure | Trap | Abort |
| Stack overflow | Runtime fault | Abort (guard page) |
| Explicit standard helper with precondition (e.g. `unwrap_some`, if provided) | Trap on violation | Abort |
| Deadlock | Liveness failure | Program hangs; not a trap, not UB |
| `Cleanup.clean_up` failure | Cannot be reported | Must handle internally or trap |
| FFI / unsafe contract violation | Undefined behaviour | Outside safe guarantees |

Bounds checks and division checks are inserted by the compiler where it cannot prove
the operation safe; an implementation MAY elide a check only when the source semantics
guarantee it cannot trap (e.g. statically valid constant index).

## 7. Error-handling API conventions

- Functions that can fail return `result of T or Problem` unless a more specific error
  type is documented.
- Every error carries a human-readable `Problem.message`; libraries SHOULD make the
  message actionable and SHOULD NOT expose raw OS error codes as the only text (a
  numeric code may be included in the message until `Problem` gains structured fields
  in a later version).
- Functions with no possible failure return `T` directly, not `result of T or nothing`.
- Option-returning functions are used for lookups where absence is ordinary (`get`,
  `receive`, arena access); result-returning functions are used for operations that
  can fail with a reason.
- `Cleanup` implementations must not propagate errors; they should release resources
  best-effort and may record diagnostics separately if needed.
- The standard library defines no function that silently discards a `failure` or
  replaces it with a default without saying so in its name (e.g. `unwrap_or`).
