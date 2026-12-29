# Ownership and borrowing engine (v1)

**Status:** implemented in `sushi-ownership`, `sushi-ir` and `sushi-lower`. This document
records the formal rules and the analysis algorithm used by the compiler.

## 1. Places, leaves and states

A **place** is `(local, path)` where `local` is one declared binding, parameter,
loop variable, pattern binding, `attempt` binding or `this`, and `path` is a sequence
of structure field names. A place is flattened into **leaf places** by recursively
expanding structure fields. Non-structure values have the empty path.

Each leaf has a set of possible data-flow states encoded as a four-bit lattice:

```
State = Uninit | Init | Moved | Dropped
```

At a join point the state is the bitwise union of predecessor states (for example
`Init | Moved` means "initialized on some paths and moved on others"). This is a
finite lattice with join `|` and height 4, so the worklist terminates.

A place is **available** iff its state is `Init` (not a union with another state).
`Moved | Init` is not available for reads/moves/borrows; it is a conditional
initialization error when used.

## 2. Ownership rules

Judgments are written `Γ ⊢ event ⇒ Γ'`.

```
Γ(local) = Init                  (availability)
───────────────────────────────  Read
Γ ⊢ read(local.path) ⇒ Γ

Γ(local) = Init ∧ ¬view(local) ∧ movable(local) ∧ unborrowed(local)
────────────────────────────────────────────────────────────────── Move
Γ ⊢ move(local.path) ⇒ Γ[local.path ↦ Moved]

Γ(local) × = Init
────────────────────────────────────────────────────────────────── Reinitialize
Γ ⊢ reinit(local.path) ⇒ Γ[local.path ↦ Init]

view(local) = Borrowed ∨ view(local) = Changing
────────────────────────────────────────────── Forbidden move out of view
Γ ⊢ move(local.path) ⇒ error E0404

indexed(place) ∧ ¬copy(place)
─────────────────────────────  Forbidden move out of indexed place
move(place) ⇒ error E0316
```

* **Copy types** never transition to `Moved`; reading or passing them copies.
  Copy is structural over scalars, raw pointers, handles, arrays/options/results of
  Copy, and structures/choices whose fields/payloads are Copy and which do not
  implement `Cleanup`.
* **Owned parameters** are initialized owned places, mutable, movable and dropped at
  function exit in reverse parameter order after locals.
* **Borrowed parameters** are immutable, non-movable views and are never dropped.
* **Changing parameters** are exclusive mutable views, non-movable and never dropped.
* **Pattern bindings, loop variables, attempt bindings**: non-moving views are
  borrowed/immutable; `changing` loop variables are exclusive mutable views; moving
  loop/pattern bindings are owned immutable values (movable, not assignable).
* **Partial moves**: moving field path `p` marks every leaf under `p` as `Moved`.
  Reading or moving the whole aggregate requires all leaves `Init`; reading/writing a
  disjoint field only touches its own leaves. Reinitializing a field restores only
  that field's leaves.

## 3. Borrowing rules

A borrow token has a place, a mutability flag and an origin span. Two places
**overlap** iff they have the same local and one path is a prefix of the other.

```
immutable borrow b of p:
  require available(p)
  require no active mutable borrow overlapping p

mutable borrow b of p:
  require available(p) ∧ mutable_place(p)
  require no active borrow overlapping p

read p:
  require available(p)
  require no active mutable borrow overlapping p

move/reinitialize/drop p:
  require available(p) (reinit: mutable_place)
  require no active borrow overlapping p
```

Borrows are introduced by borrowed/changing call arguments, method receivers,
non-moving `inspect`, borrowing collection loops, and explicit borrowed/changing
bindings. Temporary call borrows end after the call; pattern/loop/borrow-binding
tokens end at the end of their scope. If a call returns a borrowed type, the borrow
tokens of its elided source (receiver or borrowed argument) are kept alive until the
borrow binding leaves scope.

### Lifetime / return rules

A function or method returning a type containing `borrowed`/`changing` (directly or
inside one `option`/`result` wrapper):

1. the returned reference must originate from a borrowed/changing parameter or
   borrowed receiver (elision source), following local view bindings back to their
   origin; returning a reference to an owned local is rejected with `E0405`;
2. a value borrowed from an argument remains borrowed until the returned borrow's
   binding scope ends, so mutating/moving that source while the result is live is
   rejected with `E0403`.

v1 uses **lexical (scope) lifetimes** for returned borrows rather than full NLL
liveness; this is conservative (it may reject a mutation after the last use of a
returned borrow) and never accepts a dangling borrow.

## 4. CFG and data-flow

Each function and implementation method is lowered to a CFG of basic blocks whose
edges are `Goto`, `Branch` (when/attempt), `Switch` (inspect cases), and `Return`.
Events are appended to blocks in evaluation order:

`Declare`, `Undefine`, `Read`, `Move`, `Reinitialize`, `Drop`, `Borrow`,
`EndBorrow`.

Control-flow construction handles `when/otherwise when/otherwise`, `repeat while`,
`repeat for each ... from ... to`, collection loops, `inspect`, `attempt`, loop
control and early `give back` (which schedules drops for all active scopes).

Forward data-flow is a worklist fixpoint over blocks:

```
In(entry) = ∅
Out(B)    = transfer(In(B), events(B))
In(S)     = ⋃ { Out(P) | P → S }
```

State maps leaf places to four-bit states and records active borrow tokens. A loop
body is analyzed to fixpoint through its back edge; a value moved near the end of an
iteration is therefore reported as unavailable at the loop head on the next
iteration unless reinitialized on every path. Diagnostics are deduplicated by
`(code, span, message)` and sorted by source position.

## 5. Drop tracking

Owned, non-Copy, non-view locals are dropped at every scope exit (normal end, early
`give back`, loop `stop`/`continue` of the exited scopes, and overwritten places)
in reverse declaration order; owned parameters are dropped after body locals.

The transfer function for `Drop(local)` maps each leaf:

```
Init    → Dropped   (drop happens once)
Init|X  → Dropped|X (conditional drop; runtime flag guards execution)
Moved   → Moved     (moved values are never dropped)
Uninit  → Uninit
Dropped → Dropped
```

Partial aggregates therefore drop only initialized fields; moved or uninitialized
leaves are skipped. `Cleanup.clean_up` is called for cleanup types before their
fields are dropped. Lowering instruments each cleanup-capable local/field with a
runtime drop flag (`alive` and per-action flags): initialization/`set` sets flags,
moving clears them, and scope-exit/overwrite cleanup branches on the flag before
calling `clean_up`, clearing the flag afterwards. This guarantees exactly-once
destruction on conditional and early-return paths and avoids dropping borrowed,
moved, or uninitialized values.

## 6. SIR ownership operations and verifier

SIR represents ownership explicitly with:

| Operation | Meaning |
| --- | --- |
| `Reinitialize { pointer, value }` | initialize/reinitialize an owned place |
| `MoveOut { dest, pointer }` | load an owned value and mark the place moved |
| `Borrow { dest, pointer, mutable }` | create an immutable or mutable borrow token |
| `EndBorrow { borrow }` | release a borrow token |
| `DropPlace { pointer }` | destroy an owned place |

`verify_module` checks:

* pointer-to-place paths derived from `Alloca`/`FieldPtr`;
* `MoveOut`/`Borrow`/`DropPlace` require an initialized place (`Init` bit);
* moving twice, using/dropping after destruction, borrowing unavailable places,
  duplicate drops, end-borrow for unknown/inactive tokens and overlapping
  immutable/mutable borrows are rejected;
* moving a partially moved aggregate is rejected;
* field reinitialization in a wholly moved/dropped aggregate is rejected.

The verifier runs a forward ownership data-flow to a fixpoint over SIR CFG blocks,
and runs both before and after optimization in the driver.

## 7. Diagnostics

| Code | Meaning |
| --- | --- |
| `E0400` | use after move / conditionally moved value |
| `E0401` | use of uninitialized value (including attempt fallthrough binding) |
| `E0402` | mutation of immutable/borrowed place or borrowed view |
| `E0403` | borrow conflict (aliasing, mutation/read while borrowed, return borrow source) |
| `E0404` | move out of borrowed or immutable view |
| `E0405` | borrow escape: captured view or returned borrow of a local |
| `E0406` | non-Sendable value at thread/channel boundary |
| `E0407` | scratch-region value escapes |
| `E0408` | loop control outside loop |
| `E0410` | use after destruction (SIR verifier) |
| `E0316` | move of indexed non-Copy element |

## 7.5 Boxes and heap ownership

`box of T` is a unique heap owner. Moving a box transfers the pointer; the source
place becomes moved and is never freed by it. `unbox` moves the inner value out and
frees the allocation without destroying the inner value. Dropping a box runs
recursive cleanup of the inner value (via generated drop glue for recursive types)
then frees exactly once. Passing a box to a `borrowed T` parameter auto-derefs;
mutating through a box is rejected. Allocation failure aborts with an explicit
runtime error after printing a message (traps do not run destructors). See
`architecture/algebraic-types.md` §5.1.

## 7.6 Target-aware layout and path-sensitive box verification

- Layout properties (sizes, alignments, offsets, shared-payload storage) come from
  `sushi_ir::DataLayout` (x86-64 SysV); unsupported targets are rejected by the
  driver and the emitted LLVM module pins the target datalayout/triple.
- The SIR box-liveness verifier is a forward CFG fixpoint over
  `Uninit/Live/Freed/Moved/MaybeFreed` keyed by explicit allocation identities
  (distinct from SSA `ValueId`s; each `AllocBox` gets a fresh identity, copies and
  slot loads preserve it, `FreeBox` invalidates it, reinitialization creates a new
  identity). Provenance is a set of identities per value; box slots record a
  may-set so branch/loop joins merge slot contents conservatively and unknown
  provenance is represented explicitly as fresh per-value tags. Calls use
  signature-derived ownership summaries: owned box arguments are consumed,
  borrowed box arguments stay live, returned boxes are owned, and calls to
  functions without a verified summary are conservative (the allocation may be
  freed or retained). The verifier rejects dereferences of definitely or possibly
  freed allocations, double frees (including through different aliases and across
  branches/loops), and passing freed/moved boxes to calls or returns. It remains
  conservative: unknown-provenance cross-value aliasing is under-reported,
  interprocedural heap freeing is modeled only through summaries (not body
  analysis), and loop re-execution of the same `AllocBox` reuses its abstract
  identity (reset to Live on re-allocation). See
  `architecture/algebraic-types.md` §5.2.

## 8. Known v1 limitations

* Returned-borrow lifetimes are lexical (conservative) rather than full NLL
  last-use liveness.
* Closure **block** bodies are validated by the AST pass; the CFG analyzer
  analyzes closure capture moves and expression bodies.
* Lowering implements native code for functions, structures, methods, operators,
  cleanup, conditionals/loops, choices, option/result, pattern matching (including
  read-only `guarded by` guards), `attempt`, and `option_or`/`result_or`. Collections,
  boxes/recursive choices, closures, and imported functions/choices remain outside
  the native subset (reported with clear lowering errors); their ownership rules are
  still enforced statically. Algebraic layout, guard and payload-drop semantics are
  specified in `architecture/algebraic-types.md`.
* Raw pointer aliasing is intentionally outside safe borrow checking and remains
  confined to `unsafe`/`external`.

## 9. Algebraic payload ownership and guards

Algebraic values follow the same owner/move/drop lattice with per-variant dynamic
cleanup:

* A choice/option/result value is one owner. Construction moves non-Copy payload
  fields into the tagged aggregate.
* Static pattern bindings are scoped to their case. Non-moving `inspect` bindings are
  borrowed views/copies and have no drop obligation. Moving `inspect` pattern
  bindings are owned immutable locals; each non-Copy binding has its own drop flags
  and is destroyed at case exit in reverse binding order unless moved first.
* At lowering time, `inspect moving e` stores the consumed scrutinee in a hidden
  owning temporary (so `otherwise` and cleanup-on-discard are correct). Drop flags on
  bindings are activated only after the pattern and any `guarded by` condition
  succeed; on success the hidden temporary's flags are cleared. Guard failures
  therefore do not destroy or consume payloads that later cases may match.
* Guard expressions are evaluated read-only: ownership marks pattern bindings
  non-movable while checking a guard, so moving a non-Copy binding out of a guard is
  `E0404`.
* `attempt` moves the result once. The success payload is owned by the `as` binding
  (initialized only on the success branch); the failure payload is an owned handler
  local. Handler fallthrough merges the success binding as conditionally initialized
  (`E0401` on use). Early `give back` from the handler or from any case drops every
  exited scope before returning; payloads moved into the returned failure are not
  dropped again.
* `option_or`/`result_or` consume both arguments. On the present/success path the
  default is completely destroyed; on the fallback path the failure payload is
  destroyed (if any) and the default is transferred to the result. Neither path
  double-drops a payload.
