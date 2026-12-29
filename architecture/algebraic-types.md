# Algebraic data types, pattern matching and error handling

**Status:** implemented for the native subset in `sushi-types`, `sushi-ownership`,
`sushi-ir`, `sushi-opt`, `sushi-lower`, `sushi-llvm` and the driver test suites.
This document records the operational, typing, layout and ownership rules used by
the compiler. Normative surface syntax remains in `specification/grammar.ebnf`,
`specification/type-system.md`, `specification/ownership.md` and
`specification/error-handling.md`.

## 1. Types and values

### 1.1 Choices

```
define choice Shape
    case circle with radius as decimal
    case rectangle with width as decimal and height as decimal
    case point
end
```

A `choice` is a nominal sum type. Each `case` is a variant with an ordered list of
payload fields. Cases may have zero fields, one field or several fields; payloads may
themselves be choices, options, results, structures or generic type parameters.

- Construction is positional and qualified: `Shape.circle(2.0)`,
  `Shape.rectangle(3.0, 4.0)`, and a zero-field case without parentheses:
  `Shape.point`.
- Case names are scoped to the choice; `Shape.point()` is not a constructor call and
  an unknown case is `E0302`; a wrong case argument count is diagnosed during type
  checking (`E0303` for pattern arity, `E0300` for mismatched value arity/types).
- Generic choices (`define choice Pair of A, B`) are instantiated at construction
  and pattern matching by substituting type parameters in case payloads. Concrete
  generic instances (functions, structures and choices, including nested and
  recursive generic choices) are monomorphized by `sushi-mono` and lower natively;
  see `architecture/monomorphization.md`.
- Recursive choices must place recursion behind `box`, `list`, `map`, `shared`, or an
  arena handle. The parser, type checker and ownership checker accept such examples,
  but box/collection native lowering is still outside this milestone's subset.

### 1.2 Option and Result

`option of T` and `result of T or E` are built-in choices:

| Type | Tag 0 | Tag 1 |
| --- | --- | --- |
| `option of T` | `some(T)` | `none` |
| `result of T or E` | `success(T)` | `failure(E)` |

Surface spelling uses `some(e)`, `none`, `success(e)` and `failure(e)`, with patterns
`some(p)`, `none`, `success(p)` and `failure(p)`. `none` requires an expected option
type. Null is never used to represent absence, and the active variant is always
carried by an explicit tag, including for Copy payloads.

### 1.3 Fallback helpers

The prelude includes `option_or(value, default)` and `result_or(value, default)` as
specified in `specification/standard-library.md`:

```
option_or(value) = case value of some(x) -> x | none -> default
result_or(value) = case value of success(x) -> x | failure(e) -> default
```

Both arguments are evaluated once, left-to-right, and consumed. On the payload path
the default is completely destroyed if it owns resources; on the fallback path the
failure payload (for `result_or`) is destroyed or the empty `none` carries no payload.
The selected payload is transferred to the result. No allocation or hidden GC is
involved.

## 2. Typing and pattern matching

### 2.1 Pattern grammar

Patterns are:

- `some(p)`, `none`, `success(p)`, `failure(p)`;
- `box(p)`;
- `Choice.case(p1, ..., pn)` / `Choice.case` (zero fields);
- integer/decimal/text/truth literals (with `minus` on numeric literals);
- identifier bindings.

A bare identifier always binds; zero-field cases must be qualified. A case's pattern
is checked against the scrutinee type; wrong constructors/cases produce `E0302`,
wrong scrutinee or payload types `E0300`, and wrong subpattern count `E0303`.
Bindings are immutable in the case body. Non-moving `inspect` binds owned payloads as
borrowed views (`borrowed T` for non-Copy payloads, Copy values for Copy payloads).
`inspect moving` binds owned payloads by value.

### 2.2 Exhaustiveness and reachability

`inspect` is checked using a normalized pattern usefulness matrix (Maranget-style):

- `Pat` normalizes literals, truth values, variant tags/payloads and boxes.
- A pattern is **useful** against the prior pattern matrix if some value matches it
  and not any prior row. An unguarded case that is not useful is reported as
  unreachable (`E0308`).
- `inspect` without `otherwise` is exhaustive iff a wildcard query is not useful
  against the matrix of unguarded cases; otherwise `E0307` is reported.
- Finite constructors are variants of choices/option/result and `true`/`false`;
  integer/decimal/text literals require a catch-all (`otherwise` or binding).
- Nested patterns are split by constructor and field type. To keep recursive choices
  (which may contain themselves behind `box`) terminating, usefulness selects a
  column containing a concrete pattern pattern first and short-circuits when a
  matrix row is all wildcards. This removes infinite expansion of recursive columns.

### 2.3 Guarded cases

A case may carry a guard using unambiguous syntax:

```
case some(value) guarded by value is greater than 10
    show value
```

`guarded by` is part of the `inspect` grammar (`case pattern [guarded by expr] block`).
`guarded` is a reserved word. The guard expression must have type `truth` (`E0311`).

- A guarded case is tested only after its pattern matches. If the guard is false,
  execution continues with later cases.
- Pattern bindings are in scope in the guard and are **read-only** during guard
  evaluation: moving a non-Copy binding out of a guard is rejected as `E0404`.
- A guarded case does not contribute coverage for exhaustiveness; an `inspect` whose
  only case for a variant is guarded still requires `otherwise` or an unguarded case.
  Unreachable detection uses only prior unguarded cases, so a later unguarded case
  after a guarded case is reachable.
- Runtime evaluation of a moving inspect does not transfer payload ownership into
  case bindings until the pattern and guard both succeed. A failed guard leaves the
  original tagged scrutinee intact for the next case; no payload is destroyed early
  or twice.

## 3. Ownership and destruction

Let `T` be a choice/option/result type.

- **Copy:** `T` is Copy iff all payload field types of all variants are Copy and `T`
  does not implement `Cleanup` (inherited structural rule).
- **Construction:** payload arguments are consuming contexts. A place argument of
  non-Copy type is moved into the variant; the source becomes moved.
- **Non-moving `inspect e`:** if `e` is a place it is borrowed immutably for the
  whole statement; bindings are borrowed views (or copies) and are never dropped.
  If `e` is a temporary with cleanup-capable payloads, the lowering materializes a
  hidden owning temporary slot, runs the cases against it, and destroys it on every
  fallthrough/early exit path after the case body completes. A borrowed view or
  receiver is never destroyed.
- **Moving `inspect moving e`:** `e` is consumed once. The lowering first moves the
  value into a hidden owning temporary slot (original place marked moved). The
  pattern is tested against the tagged value. For a successful unguarded/guarded case,
  each non-Copy payload binding becomes an owned immutable local, and the hidden
  temporary's drop flags are cleared so the payload is owned exactly once by the
  binding(s). Bindings are dropped at case exit in reverse creation order. If no case
  matches and `otherwise` runs (or the scrutinee is discarded), the hidden temporary
  destroys the active variant payload. Early `give back`, loop `stop`/`continue` paths
  drop case bindings and any still-live hidden temporary through the normal scope-drop
  machinery.
- **Partial/mixed payloads:** each binding slot carries its own runtime drop flags;
  a binding moved out of a case body is not dropped again. A pattern literal on a
  Copy payload destroys nothing.
- **Destruction of a value:** `Cleanup.clean_up` runs first if the algebraic type
  itself implements `Cleanup`, then the active variant's payload fields are destroyed
  in declaration order, recursively for nested structures/choices/options/results.
  Inactive variant payloads are never touched because destruction branches on the
  runtime tag. This is implemented by `emit_cleanup_complete` with one drop action per
  cleanup-capable local/field/aggregate.

### 3.1 `attempt`

`attempt e [as x] otherwise problem B end` requires `e: result of T or E`.

- `e` is evaluated once and moved.
- `success(v)`: if `as x` is present, `x: T` is owned and bound in the enclosing
  scope; otherwise `T` must be `nothing`. The success payload is extracted from the
  result without re-dropping the result.
- `failure(e)`: `problem: E` is an owned local of `B`, initialized from the failure
  payload. It is dropped at the end of `B` unless moved out (for example into
  `failure(problem)` returned from `B`). If `B` falls through, the success binding is
  not initialized and ownership analysis reports `E0401` on use; if `B` diverges
  (`give back`, loop control) the success binding remains usable after `end`.
- There is no exception/unwinding mechanism. Early error returns are ordinary
  `give back failure(...)` control flow; every scope exited by `give back` runs its
  drops, including locals declared before the `attempt`, pattern bindings, and
  cleanup-capable values moved into the returned failure payload exactly once.
- Error conversion is explicit only: a handler may inspect/construct/map a different
  error type and return `failure(converted_error)`. There is no implicit conversion
  or postfix propagation operator.

## 4. SIR instructions and verifier rules

SIR adds explicit algebraic operations:

| Instruction | Semantics | Verifier rules |
| --- | --- | --- |
| `MakeVariant { dest, ty, tag, fields }` | Construct `ty` with `tag` and payload `fields` | `ty` must be option/result or a declared named enum; `tag` must index a variant; field count must equal that variant's arity; each field type must equal the substituted payload type |
| `VariantTag { dest, value }` | Read active tag of `value` as `WholeNumber` | `value` must have algebraic type |
| `VariantField { dest, value, tag, index, field_ty }` | Extract payload field at statically known `(tag, index)` | `value` algebraic; `(tag, index)` in range; declared substituted payload type equals `field_ty` |

`Module.enums: BTreeMap<String, EnumLayout>` stores `generics` and `variants` (payload
types in tag order) for user choices. `variants_for_type` synthesizes the layouts of
`option`/`result` and substitutes generic arguments for named choices. The structural
verifier checks all operand definitions/types, tag/field indices and payload types;
the ownership verifier checks move/drop/borrow discipline around values regardless of
variant. Lowering always guards every `VariantField` extraction by a matching
`VariantTag` branch, so extraction is tag-safe by construction. The driver verifies
SIR before and after optimization; DCE treats variant instructions as pure and
preserves them when their destination is used and removes them only when dead.

## 5. LLVM lowering and shared-payload layout

An algebraic type lowers to a literal LLVM tagged struct with shared payload
storage:

```
%Enum = type { i64, [N x i8] }      // payload alignment requires 8 (typical)
%SmallEnum = type { i32, [N x i8] } // max payload alignment <= 4
%EmptyEnum = type { i32 }           // all variants are zero-sized
```

- The tag is the first field, `i32` normally and widened to `i64` whenever any
  payload needs alignment > 4 (i.e. whenever any payload is/contains an `i64`,
  `double`, pointer, box or nested enum whose own alignment is 8). Widening keeps
  the shared storage at an 8-byte offset from a struct whose natural alignment is 8.
- Payload storage is the **typed payload struct of the largest variant** (size
  `N` = the maximum over variants of the padded payload size, computed with
  standard struct padding and the target x86-64 SysV layout); `N = 0` means no
  storage field at all. Every variant's payload is written into the shared storage
  via a `bitcast` to that variant's payload struct type, so inactive variants are
  never read and only the active payload is ever destroyed. The scratch slot is
  **zero-initialized** before construction, so trailing bytes of a smaller
  variant are defined (no uninitialized payload reads), and LLVM SROA scalarizes
  the storage per typed field instead of per byte — which measurably restores
  most of the performance lost by the earlier byte-array layout (see
  `benchmarks/README.md`).
- `nothing` payload fields are zero-sized: they are removed from payload structs,
  from `MakeVariant` field lists and from `VariantField` indices; `option of nothing`
  and `result of nothing or E` use `{ i64 }`/`{ i32 }` with no storage.
- Construction: `alloca` a scratch slot (hoisted to the function entry block),
  store the tag, `bitcast` the storage pointer to the active payload struct type,
  `store` the payload (built by `insertvalue`), then `load` the whole enum SSA value.
  Extraction: `store` the enum into the scratch slot, `bitcast`, GEP to the field,
  `load`. Tag inspection is a single `extractvalue`. The scratch slots are entry
  block allocas, so loop bodies keep constant stack usage.
- Ordinary `option`/`result`/choice construction, matching, copying and destruction
  do not call the allocator or use a heap representation. The shared storage is
  inline (no per-value heap), so memory footprint is `tag + max payload size` per
  value rather than a per-variant sum. Because payload access goes through typed
  scratch memory, construction/matching in tight loops is slower than the previous
  pure-`insertvalue`/`extractvalue` per-variant layout; benchmarks record this
  measured regression (see `benchmarks/README.md`). A pointer-based representation
  that avoids the SSA byte-materialization roundtrip is the planned follow-up.
- Text payloads use the runtime's null-terminated text representation and compare
  through `sushi_text_equal`/`sushi_text_compare`; those are runtime string
  operations, not algebraic-representation overhead.

## 5.1 Boxes, heap ownership and recursive choices

`box of T` is a unique owning heap pointer:

- `box(e)` moves `e` into a fresh allocation and yields `box of T`.
- `unbox(b)` moves the inner value out and frees the allocation (the inner
  payload is never destroyed by `unbox`).
- Passing a `box of T` to a `borrowed T` parameter auto-derefs (reads the inner
  value for the call); `changing` access through a box is rejected in the native
  subset. Moving a box transfers the pointer; the old place becomes moved.
- Dropping a box runs recursive destruction of the inner value (structures,
  choices, nested boxes) and then frees the allocation exactly once. Recursive
  types (a choice/struct that reaches itself through `box`, `option`, `result` or
  other cleanup types) are destroyed by generated drop-glue functions instead of
  inline cleanup, so cleanup code generation terminates and destruction depth is
  the value depth at runtime.
- Direct value recursion (`case self_ref with value as Bad`) is rejected with
  `E0315`; recursion through `box of T` is accepted.

SIR operations: `AllocBox { dest, ty, value }` (allocate `ty` aligned, store
`value`) and `FreeBox { value }` (free a box after the payload was destroyed).
The verifier rejects `FreeBox` of non-box values, double `FreeBox`, loads/calls
through freed boxes, and `box` of borrowed/changing views.

**Allocator contract.** `sushi_alloc_box(size, align)` allocates at least
`size` bytes aligned to `align` (powers of two, ≤ 16) through the process global
allocator, with a 16-byte header before the returned pointer storing the layout.
On failure it prints `runtime error: allocation failure (out of memory)` and
aborts — it never returns null and never fabricates a successful allocation.
`sushi_free_box` frees a pointer previously returned by `sushi_alloc_box`. Traps
(including allocation failure) do not run destructors; recoverable failures use
`result` values.

## 5.2 Target-aware layout and path-sensitive box verification

**Canonical layout.** `sushi_ir::DataLayout` is the single source of type sizes,
alignments, structure field offsets, shared-payload enum storage and zero-sized
types. The LLVM emitter's size/enum helpers delegate to it; no other compiler stage
recomputes these properties. The emitted module pins `target datalayout`/`triple`
for x86-64 SysV, and the driver rejects any other target (`SUSHI_TARGET`) instead of
applying x86-64 rules silently. Layout unit tests cover primitives, padded structs,
shared payloads and zero-sized enums.

**Box liveness (SIR verifier).** `sushi_ir::box_liveness` runs a forward CFG
data-flow fixpoint tracking each box value's originating allocation in
`Uninit / Live / Freed / Moved / MaybeFreed`. Transfer functions cover
`AllocBox`, `FreeBox`, `MoveOut`, `Load` (through-box and nested-box deref),
`Call` (box arguments become moved/transferred), `Store`/`Reinitialize`,
`VariantField` (box payloads become new live owners), `Copy` (alias shares
provenance) and `Return`. Joins are monotone bitwise unions, so loops converge
without iteration limits. Uses through a box or a derived pointer require the
origin to be live on every path; frees require it not to be freed or moved on any
path. Diagnostics name the invalid operation, the originating allocation and
whether the lifetime is definitely or potentially invalid.

**Allocation identity and provenance.** Each `AllocBox` introduces a fresh
allocation identity (distinct from the SSA `ValueId`). The identity survives
`Copy`, `MoveOut`, slot `Load`/`Store`, `VariantField` payloads and nested box
derefs; `FreeBox` invalidates it; reinitializing a slot creates a new identity even
when the slot is reused. Provenance is a set of identities per value; box slots
carry a may-set so branch/loop joins merge slot contents conservatively; unknown
provenance is an explicit fresh per-value tag (copies of an unknown share the tag).

**Interprocedural ownership contracts.** Function summaries are derived from
signatures: `Boxed` parameters are owned (consumed), borrowed box views keep the
caller's ownership, box results are returned-owned, and calls to external or
unverified functions are conservative (the allocation may be freed or retained, so
later uses are rejected as possibly invalid). Recursive summaries are
signature-derived and converge trivially.

**Conservative limitations.** Unknown-provenance cross-value aliasing is
under-reported; interprocedural freeing is modeled only through summaries, not
callee body analysis; a loop that re-executes the same `AllocBox` reuses its
abstract identity (reset to Live on re-allocation); flag-guarded drop glue is
trusted by construction. The verifier proves, for well-formed lowering, that (a) a
box is never dereferenced after its allocation is definitely or maybe freed, (b) no
allocation is freed twice on any path, (c) freed/moved values never reach calls or
returns, and (d) owned/borrowed box arguments follow their signature contract.

## 6. Known limitations in this milestone
## 6. Known limitations in this milestone

- Native lowering supports `nothing` payloads (`option of nothing`,
  `result of nothing or E`/`result of T or nothing`, empty variants, void returns);
  standalone `nothing` expressions as values (e.g. `remember x as nothing = nothing`
  or `option_or`/`result_or` over `nothing`) are still rejected. Collections,
  closures and imported functions/choices remain outside the native subset. Static
  checking and diagnostics for all constructs remain in place; unsupported native
  constructs report a clear lowering error instead of generating fake code.
- Guards are read-only and use the `guarded by` syntax; they cannot move non-Copy
  bindings. Guards are conservatively excluded from exhaustiveness coverage even if
  the condition is a constant `true`.
- Copyable payloads are matched by value; generic choices are monomorphized per
  concrete type (`sushi-mono`) and payload-free generic case values infer their
  arguments from expected-type context. Standard-library generic choices remain
  future work.
- Temporary cleanup is implemented for algebraic inspect scrutinees and fallback
  builtins; arbitrary expression temporary cleanup for non-algebraic heap values is
  governed by the existing native-subset limitations.
- Runtime traps do not run destructors (documented in `specification/ownership.md`);
  recoverable failures use `result` values.
