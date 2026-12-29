# Proposed hybrid memory architecture

**Status:** Phase 1 proposal. Normative rules live in `specification/ownership.md` and
`specification/memory-model.md`; this document explains the design and how the compiler
is expected to implement it.

## 1. Overview

The memory model is **OBRRSG**: Owned values, Borrows, Regions, shared Reference
counting, and Generational handles. Each source-level pattern maps to one mechanism
chosen by the type of the value, not by a runtime decision.

```
                  Is the value shared across owners/threads?
                   /                                   \
                 no                                     yes
                 |                                       |
      Is it stored in a cyclic / stable-address graph?   Is it immutable?
              /                     \                     /            \
            no                     yes                  yes             no
            |                       |                    |               |
     Owned value + borrows    Arena + Handle       shared T (RC)   Lock/channel
     (stack if non-escaping)  (runtime generation  (atomic if      (runtime
                               check)               cross-thread)   synchronization)
```

Scratch regions are orthogonal: allocations performed syntactically inside
`within scratch region ... end` use a bump allocator unless they belong to a value
created outside the region.

## 2. Value categories

| Category | Type forms | Copy? | Drop? | Sendable? |
| --- | --- | --- | --- | --- |
| Scalar / plain data | `whole number`, `natural number`, `small whole number`, `byte`, `decimal`, `truth`, `nothing`, `Handle of T`, arrays/structs/choices of Copy fields | Yes | Trivial | Yes |
| Owned resource | `text`, `list`, `map`, `box`, user structs/choices with non-Copy fields | No (moved) | Yes, deterministic | Yes if all fields sendable |
| Borrowed view | `borrowed T`, `changing T` | No | No | No |
| Shared immutable | `shared T` | No (clone is explicit and cheap) | Decrements refcount; frees at zero | Yes if `T` is shareable |
| Arena slot reference | `Handle of T` | Yes | No | Yes (the handle, not the slot's address) |
| Raw pointer | `raw pointer to T` | Yes (in unsafe) | No | No |

`Copy` is a property derived structurally for types whose fields are all Copy and that
do not implement `Cleanup`. Users cannot declare `Copy` manually in v0.1. A user type
that owns resources is non-Copy, so copies must be explicit through `clone`.

## 3. Ownership and drops

Every non-Copy value has exactly one owner at a time: a local binding, a parameter, a
struct/choice field, a container element, or a temporary. The five ownership
operations are:

1. **Move** — ownership transfers to a new place; the old place becomes uninitialized.
   Compiler inserts no runtime work other than copying the representation (for heap
   values, a pointer); no refcount changes.
2. **Borrow** — create a `borrowed T` or `changing T` view for a region of the
   program; no ownership transfer.
3. **Copy** — duplicates a Copy value bitwise.
4. **Clone** — explicit deep copy via `clone(x)` for `Cloneable` types.
5. **Drop** — run `Cleanup.clean_up` if implemented, then recursively drop fields,
   elements and owned heap storage.

Drops happen at statically known points:

- end of a block, in reverse declaration order for locals;
- when a `remember` binding is overwritten? (v0.1 forbids `set` on an initialized
  binding of non-Copy type unless it is a re-assignment of a mutable place, which drops
  the old value first, left-to-right — see spec);
- when a branch/loop scope exits, when a value is moved out (no drop in old place),
  when a `moving` loop iteration leaves ownership with the loop variable;
- at the end of a moving loop for the unconsumed remainder;
- when a `within scratch region` ends (run destructors, then bulk-free);
- when an arena is dropped (drops live slots in index order) or a handle is removed.

Drop order is fixed by the specification so that tests can observe and verify it.

## 4. Borrows and lifetime inference

Borrows are tracked statically by the ownership CFG. There are no lifetime
parameters in v0.1 source. Temporary call borrows end after the call. When a
borrowed result is stored in a local, its borrow tokens are retained until that
local's lexical scope ends; the current implementation does not yet release these
tokens at last use. The rules:

- At any program point a place is either unborrowed, immutably borrowed by any number
  of live `borrowed` views, or exclusively borrowed by one live `changing` view.
- While borrowed, the place cannot be moved, overwritten, dropped, or accessed except
  through compatible borrows. A `changing` view grants read/write access; a `borrowed`
  view grants read-only access.
- A borrow is live from its creation (explicit or at a call with a borrowed parameter)
  through temporary call completion or, for a stored borrowed result, through the
  result local's scope. Nested `option`/`result` wrappers and borrowed helper results
  preserve the receiver/argument borrow.
- An owned value cannot be dropped while borrowed. Stored results may conservatively
  keep a borrow beyond its last use, so a mutation later in the same scope can be
  rejected.
- Borrowed views may not escape: they cannot be returned unless tied to an input by
  the elision rule, cannot be stored in struct/choice fields, and cannot be captured by
  closures (closures capture by value).
- `changing` views can be reborrowed as `borrowed` (read-only) or passed onward as
  `changing`; reborrowing suspends the original view for the reborrow's lifetime.
- `shared T` and `box of T` implicitly dereference for reads and borrows. A `box of T`
  can only be opened by moving the box: `unbox(b)` or pattern `box(p)`.

### Borrowed return values

A return type may contain `borrowed` at top level or nested in `option`/`result`.
Returned borrows must derive from a borrowed receiver or borrowed/changing parameter;
the ownership checker rejects a borrow derived from an owned local or owned
collection parameter. With no explicit lifetime syntax, if a call supplies multiple
borrowed parameters and returns a borrow, the caller conservatively retains all
borrowed argument loans for the stored result's scope.

Returned borrows are immutable views; returning `changing T` is forbidden. Auto-borrow
arguments at a call site are retained through the local scope of a stored returned
borrow, keeping the source borrowed for at least as long as required.

## 5. Scoped scratch regions

`within scratch region ... end` creates a region with a bump allocator. Rules:

- Any value constructed inside the region whose storage is heap-allocated and owned by
  a *local* binding is allocated in the region (unless allocated by cloning or
  constructing outside-owned data? see spec: constructors allocate in the current
  allocator).
- A region-allocated value may not flow out: assignment to an outer non-Copy binding,
  `give back`, closure capture, channel send, storing into an outer container element
  created outside, or sharing via `share` are compile-time errors when the value
  carries the current region.
- Copyable values computed in the region may flow out freely (no heap ownership).
- Operations on an outer-owned container use that container's allocator, so pushing
  into an outer list inside a region allocates in the outer list's region; that is
  safe because the list owns its storage.
- At region exit: live region values are dropped in reverse declaration order (running
  `clean_up`), then the whole region is freed in O(1). Leaks within the region are
  impossible for values that are dropped; leftovers due to early `stop repeating` etc.
  are still covered by bulk free, with destructors run for tracked live values.

The region restriction is enforced with an internal "allocation region" attribute on
owned values during type checking; it is not surface syntax.

## 6. Shared immutable values

`shared T` is a reference-counted immutable allocation:

- `share(x)` consumes `x` and returns `shared T`; requires `T` to be `shareable`
  (sendable and without borrowed/raw references). A `shared T` can be cloned cheaply
  with `clone(s)`; the atomic count is incremented. Reading requires no count change.
- Auto-deref provides `borrowed T` access for display, field reads, indexing, and
  method calls. Passing `shared T` where `borrowed T` is expected borrows the inner
  value for the call.
- Safe code can never obtain `changing T` from `shared T`; therefore a cycle cannot be
  constructed after allocation. Because a value can only reference values that already
  exist when it is constructed, and those references are immutable, the reachable
  graph of `shared` values is always acyclic. (An immutable value may be referenced by
  many `shared` handles, but no handle inside a value can point back to a value that
  contains it.)
- Reference count updates are non-atomic while the value is thread-local. If a
  `shared` value crosses a thread boundary (captured by a `threads.start` closure), it
  is marked shared-atomically at compile time and all subsequent clone/drop operations
  use atomic instructions. This is the same split as `Rc`/`Arc`, selected statically.
- Drop decrements; at zero, run `clean_up`, drop inner fields, free the allocation.
  Destruction is deterministic for a given execution order of handle drops.

## 7. Arenas and generational handles

`Arena of T` owns a slab of slots; `Handle of T` is a Copy value containing an index
and a generation. The standard operations (implemented by the runtime, exposed by the
`arenas` module) are:

- `arenas.add(arena, value)` -> `Handle of T`
- `arenas.get(arena, handle)` -> `option of borrowed T` (generation + liveness checked)
- `arenas.with_value(arena, handle, action)` -> `truth` (exclusive access through a
  `changing T` closure parameter; returns false for stale handles)
- `arenas.remove(arena, handle)` -> `option of T` (removes live value, invalidates all
  handles by bumping the slot generation, returns ownership of the value)

Generation width is 32 bits in v0.1. When a slot's generation would wrap after
2^32 removals, the slot is retired permanently rather than reused, so a stale handle
can never alias a new value. Stale handles return `none`/`false` and never cause
undefined behaviour. Arena drop drops every live value and frees the slab. Cycles among
arena values are collected when the arena drops; removing an individual node does not
trace the graph.

## 8. Compiler implementation plan

### 8.1 Analyses (Phase 3/5)

- **Type and move checker:** computes Copy/Clone/Cloneable, types of places, definite
  initialization, partial moves.
- **Borrow checker:** builds region constraints from uses; reports conflicting borrows
  with source spans and suggested fixes. Algorithm: location-sensitive (NLL-style)
  liveness plus a borrow-set dataflow over the typed CFG; checked for soundness
  against the operational rules. Where a function's borrow behaviour matters to
  callers, the signature's elision rule is sufficient; no inference across function
  bodies is required.
- **Escape analysis:** identifies values whose address never escapes (locals not
  captured/passed by pointer/stored in heap), enabling SROA and stack promotion in
  optimizations. It is an optimization, not relied on for correctness.
- **Region-escape checker:** tracks allocation region attributes and rejects escapes
  from scratch regions.
- **Sendable/shareable checker:** trait-like properties computed structurally and for
  built-in types, enforced at thread boundaries and `share`.

### 8.2 Lowering to typed IR and LLVM

- Owned values are SSA values; address-taken locals become `alloca` in entry blocks;
  non-escaping values are promoted by LLVM's `mem2reg`/SROA.
- Explicit drop calls become `drop` terminators/instructions in the typed IR, lowered
  to cleanup blocks along all exits (including `stop repeating`/`continue repeating`).
  `Cleanup.clean_up` calls are emitted before field drops; field drops are inlined or
  outlined as generated "drop glue" functions (monomorphized, deduplicated).
- Borrows normally erase completely: `borrowed T`/`changing T` parameters become
  pointers or `inreg` values when the optimizer proves aliasing; no metadata is kept at
  runtime.
- `shared T`: calls to runtime functions `sushi_shared_clone`, `_drop` with a
  compile-time flag selecting atomic or non-atomic variants; allocation via
  `sushi_alloc_shared`. Inlining and refcount elision (borrow-based optimization) are
  planned as IR passes.
- Arena handles: `arenas.get` lowers to a generation check loop/branch returning an
  optional pointer; `with_value` passes a pointer to the slot to the closure after the
  check. No code inside the closure can move out of the slot except via language rules
  (the closure receives `changing T`), so the slot cannot be deallocated during the
  closure call (arena is exclusively borrowed).
- Closures: a closure value is `{ fn_ptr, env_ptr }`; environment is an owned struct of
  captured values. Non-escaping closures whose captures are all trivial are promoted to
  raw function pointers (no allocation).
- Scratch regions: allocate a bump region object on entry, set thread-local/current
  allocator for region-local allocations, emit region drop at exit, call
  `sushi_region_free`. Values passed to runtime are accompanied by their allocator
  handle (collections carry an allocator pointer as in modern allocator-parametric
  containers), so outer collections remain valid when mutated inside a region.
- Panic/trap paths: bounds checks, division checks, unwrap traps call
  `sushi_trap` which writes a diagnostic and aborts. Destructors are not guaranteed to
  run on trap; the OS reclaims memory. (Unwinding was rejected: it complicates FFI and
  code size; documented in the memory model.)

### 8.3 Optimization pipeline (Phase 4/5)

| Pass | Purpose |
| --- | --- |
| Monomorphization | Instantiate generic functions/contracts for concrete types; eliminate generic dispatch statically |
| Constant folding/propagation | Typed IR and LLVM; compile-time constants and known sizes |
| Dead-code elimination | Unreachable branches, unused pure values, unused functions (after mono) |
| Drop elaboration + drop flags | Static insertion; flags only for conditionally moved values |
| Inlining | Small functions, contract method impls, closure bodies; enables borrow/refcount elision |
| Escape analysis + SROA | Stack promotion and scalar replacement of aggregates |
| Refcount elision (Perceus-inspired, optional) | Remove clone/drop pairs for provably unique `shared` and temporaries |
| Scratch region optimization | Confirm bump allocation and bulk free; remove individual frees inside regions |
| Loop optimization / vectorization | LLVM loop passes; alias metadata derived from borrow rules |
| LTO | Cross-crate optimization for release builds |

No claim is made that these passes eliminate all overhead; measured results are
required before any performance claim (Phase 8).

## 9. Guarantees, limits and open issues

- Safe code cannot cause undefined behaviour by design; the proof obligation is on the
  compiler implementation, to be tested by the conformance suite and Miri-like
  interpreter/UB-sanitizer runs on the runtime.
- Memory leaks caused by keeping arena nodes alive or by holding `shared` handles are
  possible; leaks are not memory-unsafety.
- `shared` reference cycles are impossible in safe code only because `changing` access
  to `shared` content is unavailable. Any future interior-mutability feature must
  revisit this proof (see risks).
- Explicit lifetime syntax, generic trait objects (`any Contract`), and borrowed
  closures are out of scope for v0.1; their absence is a usability limitation, not a
  safety hole.
- FFI and `unsafe` code can violate every guarantee; the boundary rules and documented
  contracts are specified separately.
