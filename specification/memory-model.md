# Memory model

**Status:** Normative runtime model for Sushi 0.1-draft.

## 1. Abstract machine

A Sushi program runs on one or more OS threads. Each thread has a call stack of
frames containing locals, temporaries and compiler temporaries for borrows and
destructor state. Heap objects are allocated in one of three kinds of storage:

1. the **global heap** (allocator of the process), used for owned heap values created
   outside scratch regions;
2. a **scratch region**, a bump-allocated arena created by `within scratch region`;
3. **specialized allocations**: `shared` control blocks (reference counted) and arena
   slab storage (`Arena of T`).

All reads and writes of memory are typed and checked by the static rules except inside
`unsafe`/FFI. Traps are defined runtime errors, not undefined behaviour.

## 2. Values and layout

Implementations MUST provide the following value representations semantically; exact
byte layout is an implementation detail except where FFI or `Handle` size is specified.

| Type | Required semantics |
| --- | --- |
| `whole number`, `natural number`, `decimal` | 64-bit; two's-complement for integers, IEEE-754 binary64 for decimals |
| `small whole number` | 32-bit two's-complement |
| `byte` | 8-bit unsigned |
| `truth` | Boolean; one byte in `external` signatures, otherwise representation-defined |
| `nothing` | zero-sized |
| `text` | owned UTF-8 byte sequence with length; immutable contents; stored on heap (may use small-string optimization without observable difference) |
| `list of T` | owned contiguous growable sequence with length and capacity; elements stored inline in the buffer |
| `map from K to V` | owned hash table mapping keys to values; iteration order unspecified |
| `array of T with N` | inline storage of N elements, no heap allocation |
| `structure` | fields in declaration order, inline (with padding/alignment) |
| `choice` | discriminant tag plus storage for the active case's fields |
| `option of T`, `result of T or E` | built-in choices; `none`, `some`, `success`, `failure` tags |
| `box of T` | owned pointer to a single `T` allocation |
| `shared T` | non-null pointer to a control block containing strong reference count and the `T` value |
| `Handle of T` | index and generation, each 32-bit unsigned; total 8 bytes; Copy |
| `Arena of T` | owned slab(s) of slots with per-slot generation and liveness state |
| `Lock of T`, channels, `ThreadHandle of T` | opaque runtime handles; construction and use only through their module APIs |
| `borrowed T` / `changing T` | non-null reference; may be represented as a pointer or optimized away/inlined when non-escaping |
| `function from ... to ...` | code pointer plus pointer to owned environment (or just a function pointer for environment-free closures) |
| `raw pointer to T` | machine address; may be null |
| `Self` | resolved statically |

Zero-sized types occupy no storage; references/borrows to them are still non-null
valid references and may share a dangling-but-aligned sentinel that is never
dereferenced for reads/writes. `box` and `shared` allocations are always non-null.

### Native Text representation

In the current native runtime ABI, a Text handle points to an 8-byte-aligned object
whose first word is a tagged UTF-8 byte length and whose payload begins at offset 8.
The high bit marks an immortal static literal; the remaining bits encode the byte
length. Dynamic Text owns an allocation of exactly `8 + length` bytes and has no
NUL terminator. Embedded NUL bytes are ordinary payload. Runtime-created Text is
valid UTF-8; invalid byte input is rejected. This layout is a compiler/runtime ABI
detail, not a promise that every future backend uses the same object representation.
Text is non-Copy: clone allocates and copies the payload, move transfers ownership,
and drop skips static literals or deallocates the unique dynamic object.

## 3. Allocation and failure

- Global heap allocation uses the system allocator or a runtime allocator built on it.
- Allocation failure (out of memory, size overflow) invokes a **trap** (abort with a
  runtime error message). Allocation is not fallible in v0.1; there is no
  `try_allocate`.
- `list`/`map`/`text` growth allocates new storage, moves/copies elements (Copy
  bitwise, non-Copy by move), and drops/frees the old storage. Growth may allocate in
  the allocator associated with the container (global heap or scratch region in which
  the container was created).
- Collections are allocator-parametric internally: a container created inside a
  scratch region allocates from that region; a container created outside and mutated
  inside a region keeps using its original allocator. Element values pushed into a
  container become owned by the container and live in the container's allocation
  region.

## 4. Destruction semantics

Destruction follows `ownership.md` §2. The observable order of side effects in
`Cleanup.clean_up` calls and `show` inside them is exactly the specified order:
Cleanup first, then fields/elements/captures in declaration/index/capture order; locals
in reverse declaration order; parameters in reverse declaration order after locals.

A destructor MUST terminate, MUST NOT return a value, and MUST NOT transfer ownership of
fields out of the value (it has only a `changing` view, so moves out are statically
forbidden). Panics/traps in destructors abort.

When a program's `main` returns normally, all remaining locals/parameters are dropped
in the specified order before the process exits. If `main` returns `failure(problem)`,
the problem is printed and exit status is 1 after drops. A trap aborts without
guaranteeing drops.

## 5. `box of T`

`box(e)` allocates storage for one `T`, moves `e` in, and returns an owned box.
`unbox(b)` moves the `T` out and frees the box's storage (if `T` is Copy it copies and
frees). Opening a box by pattern `box(p)` moves the box and matches `p` against its
moved-out contents, freeing the storage. Field access/method calls/borrows through a
box auto-dereference for reading/borrowing only. A box is safe for recursion because
its size is one pointer.

## 6. `shared T`

- `share(e)`: `e` must be an owned `Shareable` value (see `concurrency.md` §2).
  Allocates a control block (strong count = 1) holding `e`; returns `shared T`.
- `clone(s)` (or the `Cloneable` method on `shared T`) increments the strong count and
  returns another handle. Reference count updates are atomic **iff** the value can
  cross a thread boundary (compiler marks a `shared` allocation atomic when a handle
  is captured by `threads.start`, sent through a channel, placed in another shared
  allocation that crosses, etc.); otherwise non-atomic counts may be used. The choice
  of atomicity is static per allocation site; converting a non-atomic shared handle to
  an atomic one is not allowed. (Implementation may conservatively use atomic counts
  everywhere; this is a performance choice, not a semantic difference.)
- Dropping a handle decrements the count; if it reaches zero, `clean_up` runs on the
  inner value (if `Cleanup`), then fields are dropped and the control block is freed.
  Last-handle drop order is deterministic for a given execution.
- Safe code obtains only `borrowed T` access to the inner value. There is no safe way
  to mutate, replace, move out of, or drop the inner value while shared. Consequently
  a safe program cannot construct a reference cycle consisting of `shared`
  allocations: each allocation can only reference values that existed before it and
  are immutable, so following references cannot return to an ancestor.
- `shared T` where `T` is a reference-counted container (`shared list of T`) exposes
  only immutable list methods through auto-deref; no push/clear/pop is available.
- FFI/unsafe code can violate the immutability/acyclicity assumptions; such code is
  outside the safe guarantee.

## 7. Arenas and generational handles

`Arena of T` is an owned container of slots created by `arenas.new_arena()` (a generic
prelude function inferred from the expected type). Each slot stores:

- a 32-bit generation counter;
- a liveness flag (occupied/free/retired);
- storage for one `T` when occupied.

Rules:

1. `arenas.add(arena, value)` finds a free slot (or allocates a new one), moves
   `value` in, and returns a `Handle of T` containing the slot index and current
   generation. Allocation failure traps. If generation counters cannot be advanced
   without wrapping, the slot is retired instead of reused.
2. `arenas.get(arena, handle)` checks: index in bounds, slot occupied, generation
   equals handle's generation. On success returns `some(borrowed T)` valid for the
   borrow of `arena`; otherwise returns `none`. No access to freed/removed values is
   possible.
3. `arenas.with_value(arena, handle, action)`: checks the handle like `get`;
   if valid, calls `action` with a `changing T` view of the slot for the duration of
   the call. Because `arena` is exclusively borrowed for the call and the closure
   cannot store the `changing` view or move out of it, the slot cannot be removed,
   resized or invalidated during the call. Returns `true` if the handle was valid,
   `false` otherwise. (For a non-Copy `T`, `action` can use `set` and field writes;
   whole-value moves out of a `changing` view are forbidden.)
4. `arenas.remove(arena, handle)`: if valid, removes the value and returns `some(T)`
   (ownership transferred to the caller), increments the slot's generation (modulo
   2^32; if wrapping to a previously issued value, retire the slot), marks the slot
   free/retired, and returns it. If invalid returns `none`. Dropping the removed value
   happens in the caller per normal ownership.
5. Dropping an arena drops every occupied value in ascending slot index order, then
   frees all slab storage. Handles are Copy and own nothing; after arena drop, using a
   handle is impossible through safe API because the arena value is gone (handles
   stored elsewhere simply cannot be passed to a live arena of the same allocation).
   Handles from one arena accidentally passed to another arena are checked by index
   and generation against that arena's slots; the type system does not distinguish
   arenas of the same `T`, so a handle can only hit a slot with matching generation
   by extremely low-probability coincidence (same index and generation), which yields
   a live value of the correct type — memory-safe though logically wrong. Users
   needing stronger provenance must encode it in `T` or keep handles with their arena.
6. Cycles: a `T` may contain `option of Handle of T` fields. Removing one node makes
   handles to it stale; other nodes remain alive in the arena until removed or arena
   drop. No tracing is performed. Memory is reclaimed at arena destruction even for
   cyclic structures.

`Handle of T` has no drop glue. It is Copy/Sendable/Shareable regardless of `T` as a
value, but operations require access to the corresponding arena.

## 8. Safety guarantees

Subject to compiler and runtime correctness, the following hold for all safe code (no
`unsafe` block, no `external` call, no execution inside a called `external` function):

1. **No use-after-free or dangling reference.** Owned values are dropped only when not
   borrowed and never used afterward (move/borrow rules); references cannot outlive
   owners; `shared` frees only on last handle; arena handles check generations.
2. **No double-free.** Each owned value is dropped exactly once along each path
   (definite initialization + drop elaboration + SIR verification).
3. **No invalid memory access or out-of-bounds buffer access.** List/array indexing
   checks bounds and traps before access; slicing/copy routines check lengths; raw
   pointers do not exist in safe code.
4. **No uninitialized reads.** Definite initialization forbids reads of uninitialized
   places, including partially moved aggregates.
5. **No data races.** Safe code can share across threads only `shared` immutable data,
   `Lock`-protected data, channels, and owned sendable values moved to one thread.
   Borrowed views and raw pointers are not `Sendable`.
6. **No null dereference.** No null values exist in safe types; `option` is explicit;
   `box`/`shared` pointers are always valid.
7. **Defined arithmetic and conversions.** Integer overflow wraps; division/remainder
   by zero, `MIN / -1`, invalid shifts? (shifts are defined), and out-of-range
   `convert` trap deterministically.
8. **Deterministic destruction order** as specified, except when a trap aborts the
   process.
9. **No tracing collector.** Reclamation is by drops, region free, reference counts,
   or arena drops only.

## 9. Leaks and resource limits

A safe program can still:

- leak memory intentionally or accidentally by keeping values reachable (e.g. never
  removing arena nodes, storing unbounded data in a `shared` graph, blocking forever);
- deadlock on locks/channels;
- exceed stack (stack overflow is a runtime fault; implementations MUST detect
  guard-page overflow and abort, not corrupt memory) or exhaust heap (trap);
- abort via traps with cleanup skipped.

A "leak" in the sense of unreachable memory not reclaimed is impossible in safe code:
every owned value is dropped at a statically known point; every scratch region is
freed at exit; every `shared` control block is freed when its last handle drops; every
arena frees all slots at arena drop. Reachable-but-unused arena slots are retained by
design until removed or arena drop.

## 10. Atomically shared data and ordering

`shared T` reference count operations provide the synchronization needed for safe
lifetime management (release on decrement, acquire on the final decrement before
destruction). `Lock` operations use the platform mutex with acquire/release semantics.
Channels provide happens-before between a successful send and the corresponding
receive (release/acquire). User code cannot perform raw atomic operations in v0.1;
a future atomic API will specify orderings. Within a single thread, evaluation order
is left-to-right for operands, arguments, fields of literals, and statements.

## 11. FFI boundary

`external` functions use the platform C ABI for FFI-safe types (see
`undefined-behavior.md`). The Sushi runtime and `external` code share the global
allocator only through documented helpers; memory allocated by C must be freed by C
and vice versa unless a documented API says otherwise. `unsafe` blocks may form raw
pointers to Sushi values; those values must not be moved/dropped while the pointer is
in use (programmer obligation).
