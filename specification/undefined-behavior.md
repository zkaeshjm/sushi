# Undefined behaviour, unsafe code and FFI

**Status:** Normative for Sushi 0.1-draft.

## 1. Policy statement

1. **Safe Sushi has no undefined behaviour.** A well-typed program that does not enter
   `unsafe` and does not call an `external` function either has its specified result,
   terminates in a specified trap, or fails to terminate (including deadlock/looping).
   It never invokes UB due to the program's own operations.
2. **Traps are defined failures**, not UB: out-of-bounds indexing, integer
   division/remainder by zero, `whole number` MIN divided by -1, out-of-range `convert`,
   allocation failure, stack overflow (detected by guard page/stack probe), and `show`
   output failure. A trap prints a diagnostic to standard error and aborts the process
   with a nonzero exit status. Destructors are not guaranteed to run.
3. **UB exists only in `unsafe`, `external`, and compiler/runtime bugs.** The rules in
   this chapter define when unsafe operations have defined behaviour.
4. **Leaks, deadlocks, nontermination, and logic errors are not UB.** They are
   programming errors with defined (or no) memory-safety consequences.

## 2. Things that are defined in safe code (not UB)

- Signed and unsigned integer wrap-around on `plus`, `minus`, unary `minus`,
  `multiplied by`; shifts by any count (shift counts ≥ width or negative produce 0 or
  sign fill as specified).
- Division by zero of `decimal` and invalid floating operations: IEEE-754 results
  (`NaN`, ±infinity, signed zero); no trap.
- Out-of-range list/array indices, negative indices, and division by zero on integers:
  **trap** before any memory access.
- `convert` failure: trap, no value is produced.
- Uninitialized memory: cannot be read; rejected statically. Reading padding bytes is
  impossible in safe code.
- Dropping values, including during early loop exit: specified order, no double drop.
- Stale arena handles: return `none`/`false`, no memory access.
- Deadlock on lock/channel: blocks forever; not UB.
- Hash collisions or logical errors in user `Equal`/`Hashable`/`Ordered`
  implementations: may produce wrong results or panic? No memory unsafety in safe code
  (the map implementation must still be memory-safe under arbitrary user hash/equality
  methods, including ones that mutate captured state).
- Text operations on any valid UTF-8: totals, never UB.

## 3. Unsafe blocks

`unsafe ... end` is a statement block. Inside it the following additional operations
are permitted; outside them they are compile-time errors:

1. `address of PLACE` (expression, type `raw pointer to T` where `PLACE: T`).
2. `load PTR as T` (expression, reads a `T` from the address in `PTR`, which must have
   type `raw pointer to U` for some `U`; produces an owned Copy `T` only — `T` must be
   a Copy type; reading a non-Copy type by raw load is not allowed because ownership
   would be ambiguous).
3. `store VALUE into PTR as T` (statement; `T` must be a Copy type; writes the bit
   representation of `VALUE: T` to the address).
4. `null pointer to T` (expression; producing a null raw pointer of type
   `raw pointer to T`).
5. Calls to `external` functions declared at top level.
6. Assignments/reads/writes and borrows of values of raw-pointer type declared in the
   block (passing raw pointers to/from `external` calls, storing them in local
   variables inside the block, etc.).
7. `convert` between raw pointers? Not available in v0.1. Raw pointer equality and
   ordering are not available in v0.1; to test for null, pass it to an `external`
   helper or compare inside C.

Raw pointer variables may be passed to other `unsafe` blocks only as values of type
`raw pointer to T` stored in locals declared *inside* the unsafe block; they cannot
escape into safe bindings, struct fields, containers, closures, channels, or function
returns (`raw pointer to T` is not allowed in safe type positions; the only permitted
positions are locals inside `unsafe`, `external` signatures, and parameters/returns of
unsafe-only helper functions? v0.1 has no unsafe functions, so only locals inside the
block and direct arguments/returns of `external` calls).

`unsafe` does not disable type checking, ownership, drop checking or borrow checking
for safe values. Creating a raw pointer to a place does not extend its lifetime.

### 3.1 Semantics and programmer obligations of raw operations

- `address of PLACE` yields the address of the place's storage. It is valid only while
  that storage remains at the same address (the value is not moved/dropped and no
  enclosing container reallocates). Using a raw pointer after the place's lifetime ends
  is UB if dereferenced.
- `load PTR as T`:
  - `PTR` must be non-null, correctly aligned for `T` (natural alignment of the
    representation of `T`), and point to storage that is valid for reads of
    `sizeof(T)` bytes for the duration of the load;
  - the bytes must contain a valid bit pattern for `T` (for integers/floats/trues/
    pointers: for `truth`, only 0 or 1 is valid; other byte values are UB; padding bytes
    are ignored);
  - if a raw load reads data that is concurrently written by another thread without
    synchronization, that is a data race and UB.
- `store VALUE into PTR as T`:
  - same validity/alignment requirements for writes, and the memory must be writable;
  - the write must not overlap memory that safe code is concurrently reading or
    writing without synchronization (data race → UB); it must also respect live safe
    borrows: while an immutable borrow of a place is live, modifying its bytes through
    a raw pointer is UB; while an exclusive borrow is live, any access through another
    path is UB.
- Raw access does not create or destroy ownership: storing a Copy value copies bits;
  the stored value must not contain pointers/resources needing drop (Copy types never
  own resources, so this is automatic). Loading a pointer value copies the pointer.
- `null pointer to T` has an all-zero address. Null may be passed to C or stored/loaded
  as a pointer value; dereferencing null (load/store) is UB.
- The compiler does not track raw pointers for aliasing in its optimization model:
  operations through raw pointers may alias any safe or unsafe memory the programmer
  has made reachable. Code is UB if raw accesses conflict with live safe borrows or
  violate validity as above. Optimizations assume safe references obey the rules; raw
  pointer code breaking them is undefined.

## 4. FFI `external` declarations

```
external "symbol" function name with p1 as T1 and p2 as T2 giving R
```

- `"symbol"` is the linker symbol name (C ABI). The declaration has no body and must
  appear at top level; `public`/`private` affect only Sushi-side visibility.
- Parameter and return types must be FFI-safe: `byte`, `small whole number`,
  `whole number`, `natural number`, `decimal`, `truth`, `nothing`, `raw pointer to T`
  where `T` is an FFI-safe type (or `nothing` for `void*`-like opaque pointers).
  `text`, lists, maps, boxes, shared, options, results, structures, choices, closures
  and borrows are NOT FFI-safe in v0.1.
- The C ABI of the target platform is used:
  - `byte`: `uint8_t`; `small whole number`: `int32_t`; `whole number`/`natural
    number`: `int64_t`/`uint64_t`; `decimal`: `double`; `truth`: one byte, 0 = false,
    nonzero = true; `nothing` return: `void`; `raw pointer to T`: `T*` (or `void*` when
    T is `nothing`).
- **Declaring an external function asserts** that the symbol exists with exactly the
  declared C ABI signature and that calling it with the given argument values obeys the
  C function's preconditions. A wrong declaration, wrong symbol, calling convention
  mismatch, or violated C precondition is UB unless the C function itself is documented
  to tolerate it.
- Calling any `external` function requires an `unsafe` block.
- C code may not unwind (C++ exceptions, `longjmp`, `pthread_exit` affecting Sushi
  frames) through Sushi frames; such unwinding is UB. Sushi traps never unwind into C.
- C code must not retain pointers to Sushi stack/heap values after the `unsafe` block
  unless the programmer ensures those values live and are not moved while C uses the
  pointer; the `unsafe` programmer is responsible for lifetime and synchronization.
- Sushi-allocated memory must not be freed by C's `free`; C-allocated memory must not
  be freed by Sushi's drop unless a runtime/FFI helper explicitly documents the
  transfer. In v0.1 no such transfer helper is standard; use C functions to free C
  memory.
- Callbacks from C into Sushi are not supported in v0.1 (no exported closures or
  function addresses to Sushi functions). Exporting Sushi functions to C is not in
  v0.1.

## 5. Runtime primitives and trusted code

The runtime (allocator, reference counts, arenas, locks, channels, OS wrappers) is
trusted code implemented partly with Rust `unsafe`/OS APIs. Its correctness is an
implementation obligation verified by tests, sanitizers, fuzzing and review. A bug in
the runtime that causes memory unsafety would be a defect, not a language feature;
the conformance/UB test suites target these boundaries.

## 6. Diagnostic expectations

When safe code would invoke a potential fault, the compiler traps at a defined point
with a message including the operation and location (when debug info/source mapping is
available):

- `index out of bounds: the length is 3 but the index is 5`
- `attempt to divide by zero`
- `integer overflow in conversion from ...`
- `allocation failed`
- `stack overflow`

The exact message wording is not normative, but the failure class, location and
nonzero exit status are. Runtime libraries are encouraged to keep messages actionable
and consistent with compiler diagnostics.
