# Ownership, borrowing and lifetimes

**Status:** Normative for Sushi 0.1-draft. This chapter defines compile-time ownership
rules; runtime layout/allocation is in `memory-model.md`.

## 1. Places and values

A **place** denotes storage: a local binding, a parameter, `this`, a field of a place
(`p.f`), an element of a list/array place (`p[i]`), or the contents of a box (opened
explicitly by `unbox`/`box(pattern)`). A **value** is the content of a place or a
temporary produced by an expression.

Every place is in one of these states at each program point:

- **uninitialized** (declared but not assigned, or moved out);
- **initialized** (owned);
- **partially moved** (a struct/choice/array with some fields/elements moved out);
- **borrowed** (has one or more active borrows; ownership state unchanged).

Reading a place moves it, copies it, or borrows it, according to its type and context:

| Context | Copy type | Non-Copy type |
| --- | --- | --- |
| owning context (initializer of `remember`, owned argument, `give back`, owned field/element, `box(e)`, `share(e)`, owned receiver) | copied; original stays initialized | **moved** from a movable place; original becomes uninitialized/partially moved. A non-movable place (through an index/borrow) is an error; use `clone` |
| borrow expected (`borrowed T`/`changing T` parameter, borrowed receiver, `show`, implicit deref) | copied or borrowed as required | borrowed (auto-borrow); original stays initialized |
| inferred local binding (`remember x = e`) with no type annotation | copied | if `e` is a movable place, moved; otherwise error requesting `clone`/annotation |
| `set place to e` | RHS copied | RHS moved; old value of `place` dropped if still initialized |

A place reached through a `borrowed` or `changing` view is never **movable**; moving
out of borrowed storage is forbidden. Reading it in a borrowing context creates a
reborrow. `box(expr)` is movable even through an owned local; field access through a
box auto-derefs for reads/borrows/method calls, but moving a field out of a box
requires opening the box with `unbox` or `case ... box(...)` in an `inspect moving`.

### 1.1 Copy

A type is Copy iff it is one of the scalar/unit types, `Handle of T`, `raw pointer to
T`, or an `array`, `structure`, or `choice` all of whose fields/payloads are Copy and
which does not implement `Cleanup`. Copy values are duplicated bitwise by reading;
there is no user-defined copy operation. Explicit duplication of non-Copy values uses
`clone(x)` (requires `Cloneable`) and is a normal function call with its own
allocation/copy semantics.

`text` is non-Copy. Moving it transfers its owned handle; `clone(text)` creates an
independent owned copy of the complete UTF-8 byte sequence. A borrow of Text does not
transfer ownership and must not be destroyed by the borrower.

### 1.2 Moves

Moving transfers ownership from the source place to the destination with no runtime
work beyond copying the representation. The source becomes uninitialized.

- Moving out of a field marks that field moved and the aggregate partially moved.
  Other fields remain usable; using the aggregate as a whole, re-initializing the
  whole aggregate by `set`, or dropping it as a whole is restricted as described in
  §1.3.
- Moving out of a list/array element through `p[i]` is forbidden for non-Copy types
  (the index is dynamic). Use `pop`, pattern-matching/`moving` loops, or `clone`.
- Moving out of a place while any borrow of it or its subplaces is live is an error.
- A value moved into a loop body/closure/`box`/`share`/channel cannot be used again
  on the path where it was moved.

### 1.3 Partial moves and re-initialization

If a field has been moved out, the aggregate is partially moved: reading the moved
field or dropping the aggregate as a whole is an error until the field is
re-initialized with `set agg.field to value` (the write makes the field initialized and
restores the whole aggregate when all fields are initialized). Dropping a partially
moved aggregate drops only fields that are still initialized. A partially moved value
may not be passed by value or moved as a whole.

## 2. Destruction (drops)

A value is destroyed when its owner's lifetime ends or its place is overwritten:

1. **Drop order.** Locals of a block are dropped in reverse order of declaration
   (last declared first). Temporaries are dropped at the end of the statement in
   which they are created, in reverse order of creation, unless moved into a longer-
   lived place. On function exit, owned parameters are dropped in reverse parameter
   order after locals (the receiver, if owned, counts as the first parameter). Pattern
   bindings in a `case` body are dropped at the end of the case body in reverse order
   of appearance/binding creation. Loop variables are dropped at the end of each
   iteration (after the body's locals).
2. **What drop does.** For a value of type `T`:
   - if `T` implements `Cleanup`, call `clean_up` on the value (through a `changing`
     borrow) first;
   - drop fields in declaration order for a structure, active-case fields in
     declaration order for a choice, elements in index order for a list/array,
     payload for option/result/box, captured values in capture order for a closure
     environment, inner value on the last handle for `shared T`;
   - release heap storage for `text`, `list`, `map`, `box`, `shared` control block, etc.
   Dropping a moved/uninitialized place is skipped. Dropping a partially moved
   aggregate drops only initialized fields. For a choice/option/result, destruction
   branches on the active tag and drops only that variant's payload fields; inactive
   payloads are never destroyed. A non-moving `inspect` of an owning temporary keeps
   that temporary alive through the case body and drops it at every exit path; a
   moving `inspect` owns the scrutinee until a case matches (and then through its
   payload bindings) or destroys it if discarded by `otherwise`.
3. **`Cleanup`.** `Cleanup` implementors are never Copy. `clean_up` must not `give
   back` a value other than `nothing`, must not return a borrowed view, and is called
   only by drop. A trap inside `clean_up` (or any drop) aborts the process. It is
   permitted to `show` or perform recoverable I/O; errors must be handled inside
   `clean_up` (they cannot be propagated).
4. **Traps and drops.** A runtime trap (bounds check, integer division by zero,
   trapping `convert`, explicit trap helper called by user code, allocation failure)
   aborts the process immediately; destructors are **not** guaranteed to run. The
   operating system reclaims address space. Recoverable failures use `result`, not
   traps.
5. **`set`.** Evaluating `set place to e`: evaluate `e` to a temporary; if `e` moved
   out of `place` or a subplace, the old value there is already absent; otherwise drop
   the old value at `place` (if initialized); store the temporary. Destructors of the
   old value run before the new value is stored but after `e` is evaluated.

## 3. Definite initialization and move checking

Before borrow checking, the compiler computes initialized/moved states over the
control-flow graph:

- Reads, copies, moves, borrows and drops of uninitialized or moved places are errors.
- Using a place after a conditional move is an error unless it is re-initialized on
  every path that reaches the use.
- Loop bodies are analyzed with a fixpoint: a place moved in an iteration is
  considered uninitialized at the loop head on subsequent iterations until
  re-initialized before the use in the same iteration. A `remember` declaration inside
  a loop is a fresh binding each iteration.
- `stop repeating`/`continue repeating`/`give back` paths drop all initialized locals
  of exited scopes (except values moved into the result/loop exit).
- After `attempt e as x otherwise p B end`, `x` is initialized on the fallthrough path
  only if `B` cannot fall through (it always returns, breaks/continues, or loops
  forever). The same rule applies to pattern bindings that exist on only one branch.

A value may be moved at most once along any execution path; a value still initialized
at scope exit is dropped exactly once. These are the obligations the SIR verifier
re-checks after every optimization pass.

## 4. Loops

- **Range loops** `repeat for each n from a to b`: the bounds are evaluated once;
  `n` is a fresh Copy local per iteration; drops behave as a normal block.
- **Borrowing collection loop** `repeat for each x in c`:
  - evaluates a place/view `c`; borrows it immutably for the whole loop;
  - `x` is a `borrowed T` view for non-Copy `T`, or a Copy copy for Copy `T`. Bindings
    are immutable. Mutating, moving, borrowing-changing, or dropping `c` inside the
    loop conflicts with the loop borrow and is an error (except through unrelated
    disjoint fields? collection borrow covers the whole collection).
- **Changing collection loop** `repeat for each changing x in c`:
  - `c` must be an owned mutable list/array place (or a `changing list/array` view).
    It is exclusively borrowed for the loop;
  - `x` is a `changing T` view bound immutably as a reference binding: `set x to v`
    writes `v` into the element (dropping the old element value); field writes through
    `x.field` are allowed; moving out of `x` is forbidden. Resizing/assigning/using `c`
    in the body is forbidden;
  - after the loop, the collection is usable again.
- **Map loop** `repeat for each key k and [changing] value v in m`:
  - borrows the map for the whole loop; `k` and an unchanged `v` are immutable
    views for non-Copy types (Copy types are copied);
  - `changing value` gives `v` an exclusive view of that value, while keeping the
    key and map structure immutable. Insertion, removal and other structural
    mutation conflict with the loop borrow;
  - iteration order is unspecified.
- **Moving map loop** `repeat for each key k and value v in moving m`:
  - consumes the map. Each occupied slot's key and value transfer to owned loop
    bindings exactly once; empty and tombstone slots are skipped;
  - each yielded pair is dropped at iteration end unless moved. On break, continue,
    or return, the current pair is cleaned up according to its ownership state and
    the consumed map destroys only entries that remain occupied.
- **Moving loop** `repeat for each x in moving c`:
  - consumes `c` (non-Copy must be a movable place/value);
  - each iteration moves the next owned element into the immutable binding `x`; the
    element is dropped at the end of the iteration unless moved out;
  - leaving the loop early (`stop repeating`, `give back`, a trap is excluded) drops
    the current unbound remainder of the collection (remaining elements and the
    unconsumed iterator state) before control transfers. `continue repeating` drops the
    current element at iteration end and proceeds to the next.
- `stop repeating` exits only the nearest loop; `continue repeating` starts its next
  iteration. Neither may appear outside a loop.

## 5. Borrowing

### 5.1 Creating borrows

- **Call-site auto-borrow:** passing an argument to a `borrowed T` parameter creates an
  immutable borrow of the argument place; passing an argument to a `changing T`
  parameter creates an exclusive borrow of a mutable place. A non-place argument
  (temporary) may be borrowed immutably only. Auto-borrows never require syntax.
- **Receiver borrows:** default methods auto-borrow the receiver (inside a box/shared
  chain, auto-deref applies); `changing this` methods take an exclusive borrow of a
  mutable place; `owning this` moves the receiver.
- **Pattern binds:** a non-moving `inspect` binds payloads as `borrowed` views.
  Moving `inspect` transfers the scrutinee once; non-Copy payload bindings become
  owned immutable locals and are dropped at case exit unless moved. A guard
  expression reads bindings only: moving a non-Copy pattern binding out of a guard
  is forbidden (`E0404`). If a moving-inspect guard fails, bindings do not take
  ownership and the scrutinee remains intact for later cases; the lowering delays
  drop-flag activation until a case's pattern and guard succeed.
- **`this`:** the implicit receiver inside an implementation is a `borrowed` view by
  default; `changing this` is an exclusive view; `owning this` is an owned local.

A borrow of a place borrows that place and all places that contain it; a borrow of a
field borrows only that field and its subfields. List/array indexing borrows the
collection as a whole for the duration of the access/borrow.

### 5.2 Borrowing rules (aliasing exclusivity, "XOR")

At every program point, for every place `p`:

- Either there are zero or more live **immutable** borrows of `p`, or exactly one
  live **exclusive** (`changing`) borrow of `p`, but never both and never two
  exclusive borrows.
- While any borrow of `p` is live: `p` cannot be moved, overwritten, dropped,
  `set`, or have a `changing` borrow created of `p` (immutable borrows may be created
  if no exclusive borrow exists).
- An exclusive borrow of `p` permits reads and writes through it, creation of
  immutable or exclusive **reborrows** of the view, and passing it onward. Creating a
  reborrow suspends the original view for the reborrow's lifetime; the original is
  usable again after the reborrow ends.
- An immutable borrow permits reads, copies (if Copy), creation of further immutable
  reborrows, and cannot be converted to a `changing` borrow.
- `shared T`/`box of T`: reading/borrowing through them borrows the underlying value
  immutably (no exclusive access to `shared` is ever possible; a `box` can be opened
  only by moving the box itself).

### 5.3 Lifetimes and borrow retention

A borrow's **lifetime** is the set of program points at which it may still be used.
The ownership CFG tracks conflicts through branches and loops. Temporary call borrows
end after the call. When a borrowed result is stored in a local, the compiler keeps
its borrow tokens through that local's lexical scope, including nested `option` and
`result` wrappers and results returned by borrowed helpers. This is conservative:
the current checker does not end a stored borrow at its last use, so a safe mutation
later in the same scope may be rejected. Borrow-return checking rejects a reference
derived from an owned local or owned collection parameter; supported returned borrows
must derive from a borrowed view/parameter. The compiler inserts no runtime checks
for borrows.

### 5.4 Returning borrows and elision

There is no explicit lifetime syntax in v0.1. A returned borrow must derive from a
borrowed receiver or borrowed/changing parameter; returning a reference derived from
an owned local or owned collection parameter is rejected with `E0405`. The caller of
a function returning a borrow must keep its source place alive and unmoved/unmutated
while the result is live. When the result is stored, its argument borrow currently
lasts through the local scope rather than only through the last use. This rule also
applies when the result is wrapped in `option` or `result`.

### 5.5 Forbidden escapes

Borrowed/changing types may not appear in: structure or choice fields; generic type
arguments other than the built-in `option`/`result` wrappers (i.e. not in `list`, `map`,
`array`, `box`, `shared`, `Handle`, `Arena`, `Lock`, channels, user generics); closure
captures; `external` declarations; type arguments in bounds; `changing` return types;
constants. Borrowed views may not be sent to threads or stored in channels (they are
not `Sendable`). These restrictions are checked syntactically and during type
checking.

## 5.6 Boxes

- `box of T` is a unique heap owner. `box(e)` moves/copies `e` into a fresh
  allocation; `unbox(b)` moves the inner value out and frees the allocation without
  destroying the inner value. Moving a box transfers the pointer; the source place
  becomes moved and is never freed by it.
- Reading through a box auto-derefs for `borrowed T` parameters, field/method
  access and reads; `changing` access through a box is not available in v0.1 safe
  code (open the box first with `unbox`/`box(p)`).
- Dropping a box runs recursive destruction of the inner value and then frees the
  allocation exactly once. Recursive types must pass through `box of T`; direct
  value recursion is ill-formed (`E0315`).
- Allocation failure prints a runtime error and aborts (traps do not run
  destructors); recoverable failures use `result` values.
- The SIR verifier checks box liveness path-sensitively: it rejects dereferencing
  or returning a freed/moved box and rejects double frees on any control-flow
  path, while drop-glue frees guarded by runtime flags are treated as conditional
  (trusted by construction because the flag is cleared when the value is moved).
- Box verification uses explicit allocation identities and alias provenance:
  copies, slot loads, aggregate/variant payloads and nested box derefs preserve
  the originating allocation identity; freeing an allocation invalidates every
  tracked alias. Owned box arguments are consumed by the callee, borrowed box
  views keep caller ownership, and calls to unverified functions are conservative.

## 6. Closures and captures

A closure expression `taking params ...` captures every binding of the enclosing
function that it references and that is not shadowed by its parameters or locals.
Capture semantics are **by value**:

- A captured Copy value is copied into the closure environment.
- A captured non-Copy value is **moved** into the closure environment at closure
  creation; the enclosing binding becomes uninitialized and cannot be used afterward
  (unless `clone`d beforehand and the clone is what the closure names).
- Captured bindings are read-only inside the closure. Assigning to a captured name is
  a compile error; the closure parameter/local must be used, or state must live in a
  synchronization handle passed by value.
- A closure may refer to a captured variable any number of times within its body (it
  is one captured field). The closure's environment owns captures and drops them when
  the closure value is dropped, in the order captures first appear in the body
  (deterministic; compiler records first-reference order).
- Closures may be called any number of times; their parameters are fresh owned/borrowed
  locals per call. A closure that returns borrowed views from its parameters is not
  supported in v0.1 (closure return types cannot contain borrows).
- Because captures are owned, a closure's `Sendable`/`Shareable` status is simply the
  conjunction of its captures' statuses; `threads.start` checks this.
- `taking x as changing T` parameters are borrowed views valid only for that call; they
  are not captures and cannot be returned from the closure.

## 7. Scratch regions

`within scratch region B end` evaluates `B` with a fresh region allocator. The
compiler tracks an **allocation region** for each owned value:

- Values of heap-owning types (`text`, `list`, `map`, `box`, `shared`, closures with
  environments) constructed directly inside `B` and stored in locals/containers that
  are themselves region-local are allocated in the scratch region.
- A region-local non-Copy value MUST NOT **escape** the region. Forbidden escapes:
  assignment (`set`/`remember` initialization) into a place declared outside the
  region; `give back`; capture by a closure that outlives the region (conservatively:
  any closure capture where the closure is not consumed entirely within the region);
  sending through a channel; `share(x)`; storing into a container created outside the
  region; passing to a function that could store it (conservatively: any owned
  parameter of a function whose body is outside the region, unless the function is a
  known built-in that only reads or operates within the region).
- Copy values computed in a region may leave (they own nothing). Borrows of outer
  values may be used inside; mutating an outer-owned container inside the region (e.g.
  `outer_list.push(x)`) allocates into the outer container's allocator and is safe, so
  `x` becomes outer-owned and MUST NOT itself be region-local if non-Copy. (Pushing a
  region-local value into an outer container would be an escape and is rejected.)
- At region exit, all initialized region-local values are dropped in reverse
  declaration order (Cleanup then fields/elements as §2), then the region's memory is
  freed in bulk. Paths leaving the region early (`give back`, `stop`, `continue`) drop
  region values on the way out before exiting.
- Nested regions are allowed; a value allocated in an inner region cannot be stored
  into a place from the outer region or from an outer region-local container.

The rule is conservative: if the compiler cannot prove a value stays inside, it
rejects the escape and asks for the allocation to be created outside the region.

## 8. Sharing and arenas (ownership summary)

- `share(e)` consumes an owned `T` (`T` must be an owned, `Shareable` type) and returns
  `shared T`; dropping the last `shared` handle drops `T` (running Cleanup) and frees
  the control block. `clone(shared)` adds a handle. `shared` inner values are never
  mutably accessible in safe code.
- `Arena of T` owns all slots. `arenas.add` moves a `T` into the arena and returns a
  Copy `Handle of T`. `arenas.get` returns `option of borrowed T`; `arenas.with_value`
  lends `changing T` to a closure for the call; `arenas.remove` removes the slot,
  increments its generation, and returns `option of T`. `Arena` drop drops all live
  slots in index order. Handles do not own values and may outlive their arena; using a
  handle requires the arena and returns `none`/`false` if stale. Removing a node in a
  cycle leaves other nodes pointing to a stale handle; no tracing or automatic cycle
  collection is performed.
- Details of representation and safety are in `memory-model.md` §7.
