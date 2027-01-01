# M19 Closure Semantics and Environment Architecture

**Status:** M19.1–M19.4 complete; M19.5 supported scope complete and natively
verified. Textual LLVM lowering and IR-level cleanup ordering are implemented and
covered for the supported non-escaping, by-value capture subset. Native LLVM 18
execution (`llc-18`) is verified: the driver and `sushi-llvm` native tests build
and run the emitted closure executables, confirming deterministic, reverse-order,
exactly-once capture cleanup. The SIR verifier rejects unfinished or
moved-field environments at finish/drop/construct/move boundaries; runtime
per-field flags are not implemented and remain out of the M19.5 scope.
M19.6 (escape/lifetime analysis) has not started.

## 1. Executive summary

Sushi closures use the syntax `taking ... giving ...` or `taking ...` followed by a
block ending in `end`. The repository supports parsing, function-value typing,
capture discovery, ownership analysis, and partial native lowering for non-escaping
closures. Escaping-closure lowering and fully verified deterministic destruction
remain unsupported.

M19.1 adopts the repository's accepted Phase 1 policy:

- closures capture by value only;
- `Copy` captures are copied;
- non-`Copy` captures are moved into the closure;
- captured bindings are read-only inside the closure;
- borrowed/changing views cannot be captured;
- escaping closures own all captures;
- mutable capture, borrowed capture, explicit `move`, lifetime parameters, and closure
  traits are deferred;
- closure signatures use the existing structural `function from (...) to R` type;
- capture environment layout is compiler-generated and does not appear in source types;
- non-escaping closures prefer stack environments; escaping closures require heap
  environments.

These choices preserve the existing ownership model and avoid garbage collection,
hidden reference counting, inferred lifetimes, and runtime alias checking.

## 2. Repository implementation audit

The following table and §2.1 findings record the M19.1 baseline before M19.2–M19.5
implementation. Current closure lowering and verification status is summarized in
the M19.5 audit section at the end of this document.

| Area | Already implemented | Partially implemented | Missing | Relevant files |
|---|---|---|---|---|
| Parsing | `taking` parameters, expression/block bodies | No `move` syntax | No source-level capture syntax | [ast.rs](../../compiler/crates/sushi-syntax/src/ast.rs), [parser.rs](../../compiler/crates/sushi-syntax/src/parser.rs), [parser.rs tests](../../compiler/crates/sushi-syntax/tests/parser.rs) |
| HIR | Resolved AST expression remains `ExpressionKind::Closure` | Closure represented by the syntax AST rather than a dedicated HIR node | Dedicated HIR capture/environment metadata | [ast.rs](../../compiler/crates/sushi-syntax/src/ast.rs), [sushi-types checker](../../compiler/crates/sushi-types/src/checker.rs) |
| Type system | `Type::Function { parameters, result }`, context inference, `FunctionValue` calls | Function types are structural and no environment identity is modeled | Callable environment type, closure coercion metadata | [hir types](../../compiler/crates/sushi-hir/src/types.rs), [type checker](../../compiler/crates/sushi-types/src/checker.rs), [ADR-0010](../../architecture/adr/0010-syntax-patterns-and-closures.md) |
| Capture discovery | First-reference capture discovery excludes local closure parameters and nested inner parameters | Discovery is source-AST based | Typed, stable capture list plus capture modes in an intermediate representation | [ownership checker](../../compiler/crates/sushi-ownership/src/checker.rs), [ownership CFG](../../compiler/crates/sushi-ownership/src/cfg.rs) |
| Ownership | Copy/non-Copy move policy, capture views rejected, capture bindings inserted read-only | AST ownership and CFG event modeling duplicated capture logic | Environment ownership, capture move at construction, escape tracking | [ownership checker](../../compiler/crates/sushi-ownership/src/checker.rs), [CFG](../../compiler/crates/sushi-ownership/src/cfg.rs), [ownership docs](../../architecture/ownership-analysis.md) |
| Escape analysis | Lexical scope and view escape rules exist for ordinary borrows | No closure escape classification | Definite escape classification and closure lifetime proof | [ownership checker](../../compiler/crates/sushi-ownership/src/checker.rs), [memory architecture](../../architecture/memory-architecture.md) |
| Environment layout | None | None | Typed concrete environment type and layout | [sushi-ir](../../compiler/crates/sushi-ir/src/lib.rs), [lowering](../../compiler/crates/sushi-lower/src/lib.rs) |
| SIR | General aggregate, box, call, drop and borrow operations | No closure-specific operations | Closure create/invoke/load/drop environment operations and verifier rules | [SIR](../../compiler/crates/sushi-ir/src/lib.rs), [SIR verifier tests](../../compiler/crates/sushi-ir/tests/verifier.rs) |
| LLVM lowering | Direct and indirect call infrastructure exists only as ordinary SIR calls | Native lower has no closure expression arm and no closure call arm | Closure value emission and indirect invocation | [LLVM lowering](../../compiler/crates/sushi-llvm/src/lib.rs), [lowering](../../compiler/crates/sushi-lower/src/lib.rs) |
| Destruction | Existing recursive cleanup glue, flags and `DropPlace` | Closure environments have no cleanup glue | Environment drop callbacks and exact-once capture cleanup | [lowering cleanup](../../compiler/crates/sushi-lower/src/lib.rs), [SIR](../../compiler/crates/sushi-ir/src/lib.rs) |
| Diagnostics | Stable diagnostic registry includes move, borrow, sendability and region escape codes | Closure-specific diagnostic use is incomplete | Native closure diagnostics and explicit unsupported-feature errors | [diagnostics](../../compiler/crates/sushi-diagnostics/src/lib.rs) |
| Monomorphization | Concrete generic instances and concrete closure parameter/result types are partially validated | Closure AST scanning validates parameter types and bodies | Environment types/scoped closure symbols for each concrete instance | [mono](../../compiler/crates/sushi-mono/src/lib.rs), [monomorphization architecture](../../architecture/monomorphization.md) |

### 2.1 Verified source findings

- The parser accepts `taking` parameters, optional `as Type`, `giving expression`, and
  block bodies ending in `end`: [parser.rs](../../compiler/crates/sushi-syntax/src/parser.rs).
- The closure AST is `ClosureExpression` in [ast.rs](../../compiler/crates/sushi-syntax/src/ast.rs).
- The type checker emits `Type::Function { parameters, result }` and infers closure
  parameter/result types: [checker.rs](../../compiler/crates/sushi-types/src/checker.rs).
- Callable expressions use `ResolvedCall::FunctionValue`: [sushi-types/src/lib.rs](../../compiler/crates/sushi-types/src/lib.rs).
- Ownership capture discovery moves non-`Copy` outer bindings and rejects capturing
  `Borrowed` or `Changing` views: [ownership checker](../../compiler/crates/sushi-ownership/src/checker.rs).
- The CFG emits copy/move capture events and inserts read-only capture bindings:
  [ownership CFG](../../compiler/crates/sushi-ownership/src/cfg.rs).
- Native lowering does not contain a closure expression arm and falls back to
  `expression form Closure ... is not supported`; function-value calls remain
  `ResolvedCall::FunctionValue` and are not lowered:
  [lowering](../../compiler/crates/sushi-lower/src/lib.rs).
- SIR has direct `Call`, `AllocBox`, `FreeBox`, `DropPlace`, `MoveOut`, `Borrow`, and
  existing cleanup glue, but no closure operation:
  [SIR](../../compiler/crates/sushi-ir/src/lib.rs).
- LLVM emits direct calls for named and monomorphized functions and declares
  `sushi_alloc_box`/`sushi_free_box`; it has no closure ABI:
  [LLVM lowering](../../compiler/crates/sushi-llvm/src/lib.rs), [runtime](../../compiler/crates/sushi-runtime/src/lib.rs).

## 3. Closure language semantics

### 3.1 Existing syntax

The existing syntax is retained:

```sushi
remember factor = 10
remember multiply = taking value as whole number
    give back value multiplied by factor
end

remember result = multiply(5)
```

An expression body is also valid:

```sushi
remember multiply = taking value as whole number giving value multiplied by factor
```

No `move ||` or Rust-style `|x|` syntax is introduced.

Typed parameters use `as`. Parameter types may be omitted when a function type supplies
the expected parameter types. The return type is inferred from the expression body or
all `give back` paths in a block.

### 3.2 Source function and closure types

The source type is `function from (A, ...) to R`. This is a structural callable
signature. It does not include the capture set or environment representation.
Consequently, closures with identical signatures are assignable to the same function
type even if their capture sets differ.

The initial closure rules are:

- ordinary named functions and non-capturing closures may serve as function values;
- a non-capturing closure may lower as a zero-environment closure or directly as a
  named function;
- function types and closure values do not expose environment fields;
- function values are not `Copy`; moving or passing them transfers ownership;
- closures can be called repeatedly if the closure itself remains live;
- closure invocation does not consume the closure in Phase 1;
- closure equality, ordering and implicit closure conversion are not supported;
- explicit conversion to a function pointer is not source syntax;
- closure values may be returned and stored only when the escape/lifetime analysis
  proves a safe owned capture layout.

These semantics avoid environment identity in source types while keeping environment
identity explicit in typed SIR.

## 4. Formal capture model

Capture discovery collects free names referenced in the closure body, excluding closure
parameters and names bound inside nested closure bodies as appropriate. Capture order
is the first-reference order from the existing collector, made deterministic.

### 4.1 By-value capture: Phase 1

| Capture property | Rule |
|---|---|
| Copy capture | Copy the value at construction; original remains initialized and usable |
| Non-Copy capture | Move the value at construction; original becomes moved/unavailable |
| Capture mutability | Captured binding is immutable inside the closure |
| Closure mutability | Closure parameters are independent and may be `changing` parameters |
| Repeated invocation | Allowed; captures remain owned and immutable |
| Escape | Allowed only for owned captures; no captured views |
| Destruction | Original is moved, not copied; exactly one environment owner drops the capture |

A non-Copy capture makes the original unavailable:

```sushi
remember data = "owned text"
remember process = taking giving data
show data                 # E0400: data was moved into the closure
```

Copy capture remains usable:

```sushi
remember factor = 10
remember multiply = taking value as whole number giving value multiplied by factor
show factor
```

### 4.2 Borrowed capture: deferred

Shared-reference capture is rejected. The existing ownership engine already rejects
`Borrowed`/`Changing` values with `E0405`. No inferred borrowed closure lifetime is
introduced in M19.1.

### 4.3 Mutable capture: deferred

Mutable capture is rejected because the source closure currently has no mutability
mode and `changing` parameters do not name captured bindings. Allowing mutation would
require a separate environment alias rule and explicit exclusive borrow state. Use
owned mutable state such as `Lock of T` or an existing mutable parameter for Phase 1.

### 4.4 Move capture: deferred

No `move` capture syntax is accepted in M19.1. Non-Copy values are already moved
implicitly, while Copy values are copied. This is the current repository policy and
is not changed.

### 4.5 Invalid capture states

- a moved or uninitialized binding is not captured;
- a moved capture cannot be used afterward;
- a view capture reports `E0405`;
- capturing a scratch-region-owned value across region exit reports `E0407`;
- capturing a value that is not Sendable is rejected for thread closure APIs with
  `E0406`;
- nested closure parameters shadow outer names and are never captured from the outer
  scope.

## 5. Environment representation

### 5.1 Layout

Each closure expression gets a compiler-generated concrete environment structure:

```text
ClosureEnvironment_<closure_instance> {
    field_0: CaptureType_0
    field_1: CaptureType_1
    ...
}
```

The fields are:

1. concrete, resolved `Type::...` values after monomorphization;
2. ordered by first free-name reference;
3. no separate capture name in LLVM layout;
4. aligned and sized by the existing `DataLayout`;
5. owned by the environment for non-`Copy` captures;
6. copies for `Copy` captures.

Zero-capture closures use no allocated environment. A closure body can still receive
an environment pointer that is null.

### 5.2 Identity

The environment type identity is derived from:

- a monomorphized enclosing function symbol when applicable;
- the closure expression's stable AST node ID;
- the concrete capture field types.

No environment uses an untyped byte buffer or `void*` field. M19.2 should add a typed
capture table to the monomorphized closure representation before lowering.

### 5.3 Initialization and destruction

Construction stores captures once:

1. Copy captures are copied.
2. Non-Copy captures are moved out of original places.
3. Fields are initialized in capture order.
4. A partial failure or early control-flow branch must leave no environment leak.
5. Environment destruction visits fields in reverse declaration order.
6. Nested closure fields are destroyed through their closure drop glue.
7. Heap environment storage is freed only after every capture field has been cleaned.
8. Stack environment Allocas are released at block/function exit by the existing
   structured cleanup machinery.

The existing `DropPlace`, cleanup flags and recursive cleanup glue should be extended
rather than introducing a separate runtime destructor system.

## 6. Escape and allocation policy

### 6.1 Escape definition

A closure is escaping if its closure value can be observed after construction scope
exit. This includes:

- being `give back` from a function;
- being stored in a local declared outside the closure expression's lexical scope;
- being stored in a list, map, structure or choice;
- being passed into a function or API that is not bounded by a local call lifetime;
- being sent to a thread/channel;
- being captured by another closure that may escape.

In M19.1, closure storage and thread APIs are the stage-boundary decisions. The
escape analysis should be conservative: unknown ownership transfer is escaping.

### 6.2 Non-escaping closures

When escape analysis proves the closure remains inside the current lexical scope,
prefer:

- stack Alloca for the environment;
- direct environment passing to the generated closure body;
- environment elimination when no captures exist;
- scalar replacement or direct capture parameters as future optimization.

A non-escaping closure may not capture a view; only owned values by Copy/move are
accepted.

### 6.3 Escaping closures

An escaping closure is heap allocated:

```text
ClosureValue = { code_pointer, environment_pointer }
```

The environment contains owned captures, because borrowed captures are prohibited.
The closure value owns the environment exactly once. Existing `sushi_alloc_box` and
`sushi_free_box` provide the runtime primitive, and allocation failure follows the
repository policy: abort with the existing allocation-failure message. There is no
recoverable closure allocation in v0.1.

Heap closure destruction:

1. invoke the closure environment drop callback;
2. destroy captures in reverse field order;
3. free the environment allocation;
4. mark the closure place dropped.

### 6.4 Rejected escaping programs

These examples describe the intended owned-capture architecture, not current M19.5
support. Both remain rejected by LLVM lowering until escape and lifetime analysis
is implemented.

```sushi
define bad with local as whole number giving function from (whole number) to whole number
    give back taking value as whole number giving local plus value
end
```

Architecturally, this is valid if `local` is a Copy capture passed by value.
Returning a closure with an owned text capture is also part of the intended model:

```sushi
define make_prefix with prefix as text giving function from (whole number) to text
    give back taking value as whole number
        give back prefix joined with convert value to text
    end
end
```

In contrast, a closure cannot capture a view such as `borrowed T` or `changing T`,
so no dangling view return is possible.

## 7. Ownership and CFG integration

The implementation should add closure operations to the ownership state machine:

- construction is a copy/move event per capture;
- Copy capture leaves the source place initialized;
- non-Copy capture marks the source place moved;
- environment construction itself declares an owned closure place;
- passing or assigning a closure moves its environment owner;
- invoking a closure reads the closure value but does not consume it;
- scope drop schedules environment drop exactly once;
- moving a closure clears drop state in the source and initializes it in the
  destination;
- `give back`, `stop repeating`, `continue repeating`, conditional construction and
  branch joins all use existing CFG cleanup.

Borrowed parameters remain forbidden capture sources. A closure may not capture a
scratch-region value that escapes region scope. Multiple closure values may copy a
Copy capture. Multiple closures cannot independently move the same non-Copy capture;
the second construction reports `E0400`.

Moving a closure into a collection, parameter or return transfers its environment
ownership to that destination. There must be no retained alias to heap environment
storage outside the closure owner.

## 8. Deterministic destruction

The intended cleanup model uses the existing cleanup machinery:

- scopes schedule drops in reverse declaration order;
- cleanup flags guard conditional/early paths;
- `DropPlace` marks an owned place destroyed;
- recursive cleanup glue handles boxes, lists, maps, structures and choices.

For closures, the required behavior is:

1. a closure place has one drop action;
2. stack closure drop destroys only the captures owned by the stack environment;
3. heap closure drop first runs environment field cleanup then frees the allocation;
4. capture fields are destroyed in reverse declaration order;
5. moved closure places have no drop action;
6. partial environment initialization uses initialized field flags;
7. environment deallocation occurs after field cleanup;
8. nested closure fields invoke nested closure drop glue;
9. early return and loop exits route to the closure scope cleanup.

No reference count decrement is added for closure environments.

**Current implementation limit:** the lowerer emits per-field cleanup helpers for
cleanable captures, and the LLVM emitter invokes them in reverse field order before
heap deallocation. The SIR verifier requires complete initialization before finish
or destruction, tracks field move-out, and rejects destruction/construction/move
after a field is moved. Source lowering rejects owned capture moves that would need
runtime moved-field state, including nested Move captures. There are no runtime
per-field flags or partial-initialization cleanup path; the supported lowering
initializes all fields in order before finishing and has no recoverable failure
point between those steps.

**Native execution is verified.** With the LLVM 18.1.3 toolchain (`llc-18`/
`opt-18` from `llvm-18-tools`/`llvm-18`) present, the driver and `sushi-llvm`
native tests build and run the emitted closure executables with `cc`, confirming
runtime exactly-once, reverse-field-order cleanup for multiple owned captures,
zero-sized capture destructors, nested owned-structure cleanup, and
early-return/branch cleanup paths. The two LLVM-emitter defects found during this
audit — a function-scoped SSA local duplicated when a closure drop is emitted into
multiple exit blocks, and a shared `%v{n}_code` temp between `ClosureConstruct`
and `ClosureInvoke`/`FunctionValueFromPointer` — are fixed by a per-emission-site
counter and distinct temp suffixes, and are covered by the native tests.

## 9. Typed SIR design

M19 should extend `Instruction` with closure-specific operations rather than adding
unstructured pointer arithmetic.

Required operations, subject to naming normalization with existing SIR conventions:

| Operation | Meaning |
|---|---|
| `ClosureEnvironmentCreate` | Allocate a stack or heap concrete environment type |
| `ClosureCaptureStore` | Initialize one typed environment field |
| `ClosureCreate` | Create `{ code_pointer, environment_pointer }` with a resolved body symbol |
| `ClosureInvoke` | Indirect call using closure code and environment pointers |
| `ClosureEnvironmentDrop` | Run capture cleanup and optional environment free |
| `ClosureEnvironmentMove` | Transfer closure/environment ownership |

Typed SIR should contain:

- `ClosureType { signature: FunctionType, environment: Option<ClosureEnvironmentType> }`
- concrete environment named/type layout and field types;
- capture origin/escape metadata for lowering;
- code body symbol and concrete capture field types;
- heap/stack allocation kind.

The source `Type::Function` remains structurally typed, but the SIR type becomes
explicit about environment storage. Ordinary direct function values use an empty
environment.

The verifier must reject:

- environment field count/types mismatched to a closure create;
- capture store to an uninitialized or already initialized field;
- closure invoke argument count or parameter/result mismatch;
- closure create with unresolved generic type;
- closure environment move after source move;
- environment drop after a move or repeated drop;
- heap environment drop through the wrong environment/drop callback;
- borrowed environment field type;
- borrowed capture in a closure environment;
- closure call through a function signature mismatch.

The existing SIR verifier should extend SSA use-before-definition and ownership
analysis rather than add a separate closure checker.

## 10. LLVM ABI

The native closure value is:

```llvm
{ ptr, ptr }  ; code pointer, environment pointer
```

The ABI is an LLVM function-pointer signature:

```text
result (ptr environment, parameter_1, ..., parameter_n)
```

Rules:

- direct named-function calls keep the existing direct `Call` instructions;
- function-pointer/closure calls use an indirect call through the closure code pointer;
- the environment pointer is first, then source parameters;
- zero-parameter closures pass a null or valid environment pointer;
- no-capture closures use a null environment pointer;
- ordinary named functions that meet a function type use a closure struct with a
  named code pointer and null environment;
- stack environments are `alloca` values and are not heap-freed;
- heap environments use `sushi_alloc_box` and a closure drop callback;
- all result types follow existing LLVM lowering;
- generic closure body symbols include the concrete monomorphized enclosing symbol.

This ABI must be checked against existing return and aggregate lowering. LLVM lowering
should distinguish `ResolvedCall::Function`, `ResolvedCall::Method`, and
`ResolvedCall::FunctionValue` rather than routing a function variable through the
named-call path.

## 11. Generic monomorphization

Closures inside generic functions are lowered for each concrete monomorphized instance.
The environment capture types are substituted before environment layout.

Rules:

- no `Type::Parameter`, `Variable`, or `SelfType` reaches closure SIR;
- closure body symbols include the monomorphized enclosing function symbol;
- environment layout includes concrete capture types;
- closure signatures inside generic functions are concrete `Type::Function`;
- generic functions accepting closure values use existing function type signature
  instantiation;
- independent closure type parameters are not added;
- recursive closure/generic interactions use the existing mono demand graph;
- environment types use deterministic collision-free identities;
- distinct concrete closures from the same source expression are separate body/body
  environment types if capture types differ.

Closures do not introduce a second generic instantiation system.

## 12. Diagnostics

M19.1 did not reserve new closure diagnostic codes and implementation reuses the
existing registry except for one explicit M19.3 addition: `E0320`
(`UNSUPPORTED_CLOSURE_ENVIRONMENT`), reported when a concrete capture type has no
native payload layout in `DataLayout`.

| Case | Trigger example | Code | Expected behavior |
|---|---|---|---|
| Dangling return of local borrow | `give back taking giving local_view` | `E0405` | reject: view escape |
| Capturing scratch-region owner | region local captured by closure outside region | `E0407` | reject region escape |
| Moving captured non-Copy used afterward | `remember x=text; c=taking giving x; show x` | `E0400` | reject use after move |
| Mutable or borrowed capture | closure references a `changing`/`borrowed` view | `E0405` | reject unsupported capture in Phase 1 |
| Conflicting mutable parameter capture | not source-supported | `E0403` | reject alias conflict if expressed later |
| Consumed closure call | call after closure moved | `E0400` | reject use after move |
| Wrong call shape | closure invoked with wrong argument count/type | `E0303` or `E0300` | existing call diagnostics |
| Callable not a function type | call expression is not callable | `E0313` | existing not-callable diagnostic |
| Moving closure where owned parameter is required | closure passed after partial move | `E0316` | existing invalid-move diagnostic |
| Thread closure capture | capture is raw pointer or otherwise not Sendable | `E0406` | reject thread boundary |
| Conditional environment initialization | only fields initialized on some paths | `E0409` | reject uninitialized environment |
| Capture type without native layout | closure captures a `function from ... to ...` or other layout-less value | `E0320` | reject before layout generation |

Native lowering failures should be reported as compiler diagnostics rather than
internal panic/debug text; SIR lowering rejection should carry the closure span and
implementation limitation.

## 13. Testing strategy

### 13.1 Parser/type checker

- no-capture closure;
- single and multiple captures;
- nested closure;
- typed parameter;
- inferred parameter from expected function type;
- inferred expression and block return;
- closure type compatibility;
- wrong closure parameter count;
- wrong closure invocation argument count/type;
- closure as function argument;
- closure as local value;
- closure in generic function;
- no independent closure generic syntax.

### 13.2 Capture and ownership

- Copy capture copied and original remains live;
- non-Copy capture moves original;
- use-after-move rejection;
- move of captured non-Copy used afterward;
- view capture rejected;
- mutable capture rejected;
- two closures each copy a Copy capture;
- second closure cannot move one non-Copy capture;
- nested capture discovery;
- closure parameter shadowing.

### 13.3 Escape/lifetime

- local non-escaping closure;
- returned closure with Copy capture;
- returned closure with owned capture;
- returned closure borrowing a local view;
- closure stored beyond defining scope;
- closure passed to a local call;
- closure passed through thread boundary;
- closure capturing a function parameter;
- nested escaping closure;
- scratch-region escape rejection.

### 13.4 Destruction

- Copy-only closure drops no captures;
- text/box/list captures drop exactly once;
- multiple captures reverse-order drop;
- nested closure drop;
- early return;
- early loop exit;
- conditional closure construction;
- moved closure no source drop;
- closure dropped without invocation;
- heap environment free after field destruction;
- partial environment initialization rejected or cleanup guarded.

### 13.5 SIR and backend

- malformed environment field mismatch;
- mismatched closure invocation signature;
- closure environment dropped twice;
- closure environment move after move;
- unresolved generic closure type;
- direct named call and closure indirect call are separate;
- native closure invocation;
- closure passed as argument;
- closure returned from function;
- stack environment native execution;
- heap environment native execution;
- zero-capture closure optimization;
- generic function closure native execution.

Tests remain separated into parser, type, ownership, escape, SIR verifier, LLVM and
native test suites. Documentation text alone is not evidence of implementation.

## 14. Performance and optimization strategy

Initial implementation should favor correctness:

1. correct capture discovery and ownership transfer;
2. stack environments for proven non-escaping closures;
3. heap environments for escaping closures;
4. separate direct and indirect call lowering.

Future optimization opportunities:

- eliminate zero-capture environments;
- inline closure bodies for direct internal calls;
- scalar-replace environment fields for stack closures;
- specialize closure calls through monomorphization;
- avoid heap allocation for closures known to die in a call scope;
- retain existing no-allocation direct function call path.

Benchmarks should compare direct Sushi function calls, non-capturing closures,
capturing stack closures, heap closures, closure arguments, returned closures,
nested closures and loop invocation against ordinary Sushi and Rust. Metrics are
execution time, compilation time, executable size and environment allocation count
where instrumented.

No zero-cost or Rust-level performance is claimed before measured evidence.

## 15. Deferred features

- shared-reference capture;
- mutable capture;
- explicit `move` syntax;
- callable closure traits (`Fn`/`FnMut`/`FnOnce`);
- lifetime parameters;
- function subtyping/coercion;
- closure equality;
- independent closure generic parameters;
- region-allocated closure environments;
- recoverable closure allocation failure;
- collection support until closure values and destruction are lowered;
- full last-use escape optimization.

## 16. M19.2 implementation representation

M19.2 adds typed metadata to `sushi-types::TypedProgram` while preserving the source
`Type::Function` representation:

- `ClosureId` wraps the closure expression's stable AST `NodeId`.
- `VariableId` wraps the stable AST declaration `NodeId` for the captured binding.
- `CaptureMode::ByValue` is the only supported mode.
- `CaptureOwnership::Copy` or `CaptureOwnership::Owned` mirrors the existing
  structural Copy and ownership rules.
- `ClosureCapture` stores variable identity, name, resolved type, source span,
  mode, ownership and field index.
- `EnvironmentField` stores the typed environment field.
- `ClosureEnvironmentDescriptor` stores closure identity, fields, field order and
  generic substitutions.
- `ClosureTypeInfo` separates the structural callable signature from environment
  metadata.

Capture order is the first-reference order produced by the closure capture walker.
Equivalent source compilations therefore receive equivalent fields and field indices;
`BTreeMap` storage does not affect capture order. Nested closures receive separate
closure IDs and descriptors. A nested closure only captures free variables referenced
from its own body, subject to nested parameter shadowing.

M19.2 does not emit SIR instructions, allocate environments, invoke closures or add
LLVM lowering. `sushi-mono::MonoProgram` stores concrete closure environment descriptors
keyed by `(enclosing concrete function symbol, ClosureId)`. Existing monomorphized
substitutions replace capture field types; unresolved field types are rejected for
concrete descriptors.

Descriptor validation checks closure/environment identity, field indices, duplicate
variables, capture/environment count consistency and unresolved inference variables.
The source-level generic template may contain `Type::Parameter` and is expected to be
concretized before backend lowering.

## 17. M19.3 concrete environment generation

### 17.1 Prerequisite audit

M19.2 metadata was audited before adding M19.3 environment generation:

| Prerequisite | Status | Evidence | M19.3 use |
|---|---|---|---|
| Stable closure identity | VERIFIED | `ClosureId(NodeId)`, `ClosureInstanceId { enclosing_symbol, closure_id }`, monomorphized descriptor keys | `ClosureEnvironment.closure_id`, `EnvironmentId`, instance index and nested links |
| Typed capture metadata | VERIFIED | `TypedProgram.closure_captures`, `ClosureCapture`, `EnvironmentField`, monomorphized `ClosureEnvironmentDescriptor` | Ordered field construction; `ClosureCaptureFact` supplies ownership-analysis spans/types |
| Copy/move classification | VERIFIED | Canonical `sushi_types::is_copy_type`, shared by type checker, ownership checker/CFG, mono concretization and closure generation | Copy ownership produces `InitializationOperation::Copy`; owned ownership produces `Move` |
| Deterministic ordering | VERIFIED | First-reference capture discovery, `field_index`, `BTreeMap` environment/instance maps | Ordered fields, ordered plan steps, sorted child links, stable IDs |
| Environment descriptors | VERIFIED | `ClosureEnvironmentDescriptor`; mono concretization now covers functions, implementation methods and constant initializers | Generator consumes only concrete descriptor fields, never source templates |
| Generic substitution | VERIFIED | Mono substitutes captures and recomputes ownership per instance; required-type guards reject unresolved types | Concrete fields/layout; `GenericInstanceIdentity` records canonical, symbol, arguments and substitutions |
| Nested closure support | VERIFIED | Nested captures have independent `ClosureId`s and descriptors; ownership facts are recorded per closure | Lexical parent/child environment links and enclosing-field initialization sources |
| Descriptor validation | VERIFIED | `TypedProgram::validate_closure_metadata`, `MonoProgram::validate_concrete_closure_environments`, generator checks | Full program validator catches malformed generated representations and invariant violations |

Method implementations are keyed by the shared
`sushi_mono::implementation_method_symbol` helper. Constant initializer closures are
scanned for forward compatibility, although the current type checker rejects
closure-valued constants as non-constant expressions.

### 17.2 Generated representation

The new `compiler/crates/sushi-closures` crate inserts one stage between ownership
analysis and lowering:

```text
parse -> resolve -> types -> mono -> ownership + per-instance ownership
      -> closure environment generation -> lowering/SIR -> opt -> LLVM
```

For every concrete descriptor the generator produces a `ClosureEnvironment`:

- `environment_id`: deterministic `__sushi_env__` identity derived from the
  concrete enclosing symbol, closure node ID and ordered concrete field types;
- `closure_id` and `enclosing_symbol`, plus optional `GenericInstanceIdentity` for
  monomorphized generic instances;
- ordered `ClosureEnvironmentField` entries carrying field index, source variable ID,
  source capture name, concrete `Type`, `CaptureOwnership`, capture-use span, byte
  offset, size, alignment and initialization requirement;
- `EnvironmentLayout { target, size, align }` computed by the shared `DataLayout`
  (`x86_64-linux-gnu (System V)`) with per-field offsets from
  `DataLayout::struct_field_offsets` and overall size/alignment from
  `DataLayout::struct_size_align`;
- `StoragePolicy::NoStorage` for empty environments (size 0, alignment 1) and
  `StoragePolicy::Deferred` for non-empty environments until escape analysis exists;
- `parent_closure`/`parent_environment` and sorted `nested_environments` links for
  lexical nesting inside the same concrete enclosing symbol;
- `ClosureEnvironmentProgram` maps deterministic `EnvironmentId` values to
  environments and `ClosureInstanceId` values to environment IDs, with lookup helpers
  for later stages.

`field_for_variable` and `field_index_for_variable` provide the capture-to-field
mapping. Concrete fields never contain cancelled views, borrowed/changing views or
unresolved generic types. Types without a native payload layout in `DataLayout`
(such as structural function values in the current subset) report source diagnostic
`E0320` instead of reaching layout or backend stages.

### 17.3 Deterministic initialization plans

Each environment has an `InitializationPlan` with steps in capture/field order. A
step records its order, destination field index/name/type, operation (`Copy` or
`Move`), source identity, source state transition, destination field state transition
and capture span. Sources are either:

- `Binding { variable, name, span }` for an enclosing scope binding, including a local
  binding inside a nested enclosing closure body; or
- `EnclosingField { environment_id, closure_id, field_index }` when a nested closure
  captures an outer variable already stored in an enclosing environment.

Ownership transitions are explicit:

- `Copy`: source `Initialized -> Initialized`, field `Uninitialized -> Initialized`;
- `Move`: source `Initialized -> Moved`, field `Uninitialized -> Initialized`.

The partial-initialization policy is `PrefixOnly`: steps are ordered, an interrupted
plan initializes only its completed prefix, and later fields remain uninitialized.
`initialized_fields_after(completed_steps)` and `field_states_after(completed_steps)`
expose safe partial-state queries. M19.3 records this metadata only; cleanup flags,
environment drop glue and runtime allocation remain later milestones.

### 17.4 Integration, diagnostics and validation

`ClosureOwnershipFacts::from_outputs` aggregates capture facts from the module-level
ownership output and concrete per-instance ownership outputs keyed by monomorphized
symbol. The driver runs module and per-instance ownership checks, then generates and
validates closure environments before lowering, and retains the generated
`ClosureEnvironmentProgram` in the frontend for later stages.

Generation separates two failure classes in `ClosureEnvironmentErrors`:

- source `DiagnosticBag` failures (`E0306` unresolved concrete capture, `E0405`
  borrowed/changing capture view, `E0320` unsupported capture layout) rendered with
  source context; and
- `internal_errors: Vec<String>` for broken compiler invariants (descriptor/identity
  mismatch, missing capture facts, inconsistent ownership classification, malformed
  layout/link/plan state).

`validate_closure_environments` independently rejects malformed generated programs:
identity/map-key/instance-index mismatches, field index/duplicate/alignment/overlap
errors, unresolved or borrowed field types, empty-environment layout or storage policy
errors, invalid parent/child links and cycles, unresolved generic instance types,
missing/duplicate/reordered initialization steps, wrong Copy/Move operations, invalid
source/destination ownership transitions, missing source fields/types/variables and
final-state mismatches.

### 17.5 M19.3 boundary

M19.3 added metadata and initialization planning only. It did **not** add executable
closure SIR instructions, runtime environment allocation/free, closure value ABI
lowering, indirect closure invocation or environment drop glue. M19.4 builds directly
on `ClosureEnvironmentProgram` and its initialization plans.

## 18. M19.4 typed SIR closure operations, lowering and verification

**Status: COMPLETE** (SIR representation, source-to-SIR lowering and verification;
no LLVM closure lowering or runtime allocation).

### 18.1 Implemented SIR types and operations (`sushi-ir`)

`compiler/crates/sushi-ir/src/closure.rs` and `lib.rs` define self-contained closure
SIR types and metadata copied into `sushi_ir::Module`:

- `SirType`: distinguishes `Value(Type)`, `FunctionValue(FunctionSignature)`,
  `FunctionPointer(FunctionSignature)`, `Closure { definition, signature }`,
  `Environment(String)` and `ClosurePointer(String)`.
- Module metadata: `closure_environments` (`ClosureEnvironment`, fields,
  `ClosureEnvironmentLayout`, `ClosureStoragePolicy`, `ClosureInitializationPlan`,
  parent/child links) and `closure_definitions` (`ClosureDefinition` linking
  `definition_id`, `environment_id`, `source_closure_id`, `enclosing_symbol`,
  `signature`, `body_symbol`, and optional `ClosureGenericInstance`).
- Function metadata: `ClosureFunctionMetadata` records `definition_id`,
  `environment_id`, and the hidden `environment_parameter` SSA value.
- Environment operations: `ClosureEnvironmentCreate`,
  `ClosureEnvironmentInitializeField` (`Copy`/`Move`, `ClosureCaptureSource::Value`
  or `ClosureCaptureSource::EnclosingField`), `ClosureEnvironmentFinish`,
  `ClosureEnvironmentReadField`, `ClosureEnvironmentMove`, `ClosureEnvironmentDrop`.
- Concrete closure operations: `ClosureConstruct`, `ClosureInvoke` (non-consuming),
  `ClosureMove`, `ClosureDrop`.
- Closure stack-slot operations: `ClosureAlloca`, `ClosureLoad` (produces borrowed
  `OWN_INIT | CLOSURE_BORROWED` closure value), `ClosureStore`, `ClosureMoveOut`,
  `ClosureDropPlace`.
- Structural function-value operations: `FunctionPointer`,
  `FunctionValueFromPointer`, `FunctionValueFromClosure` (consuming erase to
  `Type::Function`), `FunctionValueInvoke` (non-consuming), `FunctionValueDrop`.

### 18.2 Implemented source-to-SIR lowering (`sushi-lower`, `sushi-driver`)

`sushi-driver` passes `&frontend.closures` to `sushi_lower::lower_module_with_closures`.
The lowerer maintains exact `VariableId -> (ValueId, Type)` bindings per scope alongside
`closure_slots`, `function_slots`, `captures`, `closure_environment`, and a
`pending_closures` worklist:

- **Closure expression lowering (`lower_closure_value`):** looks up the concrete
  `ClosureEnvironment` by `(enclosing_symbol, ClosureId)`, validates the concrete
  `FunctionSignature`, derives deterministic `closure::{env_id}` and
  `__sushi_closure_body__{env_id}` identities, queues the closure body, emits
  `ClosureEnvironmentCreate`, initializes each field in plan order (`Load` for `Copy`,
  `MoveOut` + drop-flag clearing + dead marking for `Move`, or
  `ClosureCaptureSource::EnclosingField` for nested closures), emits
  `ClosureEnvironmentFinish`, and emits `ClosureConstruct`.
- **Closure storage and erasure:** `remember cb = taking ...` binds `cb` to a
  concrete `ClosureAlloca`/`ClosureStore` slot (cleaned up with `ClosureDropPlace`).
  Moving a closure out of a slot (`give back`, call argument, assignment to a
  structural variable) emits `ClosureMoveOut` + `FunctionValueFromClosure`. Bare
  closure expressions in value position emit `FunctionValueFromClosure`. Non-closure
  `Type::Function` slots are tracked in `function_slots` and released with `MoveOut`
  + `FunctionValueDrop`.
- **Closure body lowering (`lower_closure_body`):** creates each body with its hidden
  `environment_parameter`, maps source captures to `CaptureBinding { field_index, ty }`,
  handles expression and block bodies (including `Type::Nothing` returns and trapping
  fallthrough), and queues nested closures using the enclosing concrete symbol and
  generic substitutions.
- **Capture reads:** `ExpressionKind::Identifier` checks locals first (preserving
  shadowing), then `self.captures` to emit `ClosureEnvironmentReadField`, and then
  constants.
- **Closure invocation (`ResolvedCall::FunctionValue`):** direct closure-slot calls
  emit non-consuming `ClosureLoad` + `ClosureInvoke` (preserving definition and
  environment identity); immediate closure calls emit `ClosureInvoke` + `ClosureDrop`;
  structural callable calls emit `FunctionValueInvoke` (dropping owned temporaries
  with `FunctionValueDrop`).
- **Unsupported captures:** concrete closure-slot captures and missing/mismatched
  enclosing environment descriptors fail with explicit lowering diagnostics instead
  of silently resolving to unrelated locals.

### 18.3 Verifier guarantees (`sushi-ir`)

`verify_module` validates closure metadata, initialization plans, instructions and
ownership CFG states:

- map-key/embedded identity agreement, non-empty enclosing symbols, concrete generic
  instances, layout alignment/overlap/extent/storage invariants, and canonical empty
  environments (`size = 0`, `align = 1`, `NoStorage`);
- nested parent/child symmetry, same enclosing symbol, no self-parent/self-child;
- initialization plan completeness, capture order, duplicate/missing fields, field
  name/type agreement, `Copy`/`Move` agreement with `CaptureOwnership`, valid
  source/destination transitions, prefix-only cleanup, and enclosing-field checks;
- instruction-level checks for unknown definitions/environments, out-of-range field
  indices, source/field type agreement, enclosing-field vs value source plan
  agreement, `ClosureConstruct` definition/environment matching, invocation arity,
  argument types, result type, and non-`Nothing` destination requirements;
- CFG ownership tracking across `ENV_OPEN`, `ENV_FINISHED`, `ENV_MOVED`, `ENV_DROPPED`,
  `ENV_UNAVAILABLE`, `CLOSURE_BORROWED`, closure slots, and `FunctionValue` tracking
  through `Alloca`, `Reinitialize`/`Store`, `Load`, `MoveOut`, `Call`,
  `ClosureInvoke`, `FunctionValueInvoke`, `ClosureEnvironmentReadField`, and
  `VariantField`.

### 18.4 Explicit LLVM boundary and M19.5 contract

`sushi-llvm` does **not** implement closure lowering. `unsupported_closure_feature`
rejects any module containing closure environments, closure definitions, closure body
functions, or closure/function-value SIR instructions with:

```text
unsupported closure lowering: LLVM emission does not implement ... (M19.4 stops at verified SIR)
```

M19.5 must implement the SIR-to-LLVM contract:

1. Lower `ClosureEnvironment` descriptors to concrete LLVM struct types matching
   `DataLayout`.
2. Lower `ClosureEnvironmentCreate`, `ClosureEnvironmentInitializeField`,
   `ClosureEnvironmentFinish`, `ClosureEnvironmentReadField`,
   `ClosureEnvironmentMove`, and `ClosureEnvironmentDrop` using stack or heap storage
   (per storage policy) without untyped buffers.
3. Lower `ClosureConstruct` / `ClosureAlloca` / `ClosureLoad` / `ClosureStore` /
   `ClosureMoveOut` / `ClosureDropPlace` / `ClosureMove` / `ClosureDrop` to
   `{ ptr code, ptr environment }` values and deterministic cleanup.
4. Lower `ClosureFunctionMetadata` bodies with the hidden environment pointer parameter
   and preserve ordinary direct named-function calls.
5. Lower `ClosureInvoke`, `FunctionPointer`, `FunctionValueFromPointer`,
   `FunctionValueFromClosure`, `FunctionValueInvoke`, and `FunctionValueDrop` with
   the unified closure ABI and indirect calls.

## M19.5 audit result

**Status: supported scope COMPLETE and natively verified.** The supported
M19.5 subset — non-escaping closures with by-value `Copy`/`Move` captures,
stack/heap environments, deterministic reverse-order exactly-once capture
cleanup, indirect invocation, and function-value conversion — is implemented,
covered by SIR/verifier/LLVM-IR/driver tests, and confirmed by native execution
under the LLVM 18.1.3 toolchain. Explicitly-unsupported cases are safely
rejected at compile time, and escape/lifetime analysis plus optimization remain
deferred to M19.6/M19.7.

Implemented and covered by verifier/IR/driver tests:

- concrete environment layouts, stack storage for `Deferred`/`Stack`, and heap
  allocation for explicit `Heap` metadata;
- hidden environment parameters, closure values, indirect invocation, and
  function-pointer/function-value conversion;
- generated cleanup glue for cleanable fields, reverse field cleanup from direct
  environment drops, closure drops, closure-slot drops, and closure-backed
  function-value drops; heap deallocation follows the cleanup calls;
- complete-field initialization before finish, source/field ownership transitions,
  rejection of partial or duplicate drops, and rejection of use/drop/transfer after
  a capture field is moved;
- lowerer cleanup on normal and early-return/branch exits in the tested local
  closure cases, plus zero-sized field reads and cleanup glue. `nothing` fields are
  evaluated during source structure construction without materializing LLVM storage,
  and a zero-sized owned-capture regression verifies cleanup remains active.

**Defects found and fixed in this audit (`sushi-llvm`):**

- A closure drop is emitted once per CFG exit path. The function-scoped SSA
  locals it generates (`%v{n}_place`, `%v{n}_place_env`, per-field
  `%closure_drop_*` temps, and the matching `_drop_env`/`_function_value_env`
  temps) were named only by value id, so two exit blocks defining the same drop
  produced `multiple definition of local value` under `llc`. Fixed with a
  per-emission-site monotonic counter (`Emitter::next_drop_site`) folded into
  every drop-site temp name.
- `ClosureConstruct`, `ClosureInvoke`, and `FunctionValueFromPointer` all
  derived the code-pointer temp as `%v{n}_code`; invoking a just-constructed
  closure redefined `%v{n}_code` and collided. Fixed with distinct suffixes
  (`_cc_code`, `_ci_code`/`_ci_env`, `_fvp_code`).
- Zero-sized capture handling (pre-existing in-tree fix, re-verified): zero-sized
  struct fields are filtered from the LLVM type, `ClosureEnvironmentReadField`
  emits `freeze <ty> zeroinitializer` for a zero-sized named field, and a
  zero-sized `nothing` field cannot be read or given cleanup glue. Nested owned
  `Move` captures are rejected before the zero-size early return.

**Native execution (verified).** The environment now has the LLVM 18.1.3
standalone tools (`llc-18`, `opt-18`) in addition to the pre-existing
`libLLVM.so.18.1` and the `libsushi_runtime.a` archive. The driver
`build_file` path and `sushi-llvm` native helpers locate `llc` at
`/usr/lib/llvm-18/bin/llc`, link with `cc`, and run the executables. The
native closure tests assert real runtime output:

- `owned_capture_cleanup_runs_natively_in_reverse_order_exactly_once` → `19 10 9`
  (reverse field order, each cleanup once, then the heap free);
- `early_return_and_normal_closure_cleanup_run_natively_once_per_path` →
  `closure / clean closure / closure / after / clean closure`;
- `nested_owned_structure_capture_cleanup_runs_natively` → `3 / clean nested`;
- `copy_closure_runs_natively_when_llc18_is_available` → `7 9`;
- `sushi-llvm` synthetic `synthetic_multiple_owned_cleanup_runs_natively_in_reverse_order`
  → `3 2 1` and `synthetic_zero_sized_capture_destructor_runs_natively_once`
  → destructor runs exactly once.

Explicitly unsupported (rejected, not defects):

- escaping function-typed returns/parameters, structural function captures
  (`E0320`), and closure-slot captures;
- moves out of non-Copy captures that require cleanup, and nested owned Move
  captures, because no runtime field-moved state exists;
- recoverable partial-environment cleanup and general escape/lifetime analysis.

Deferred to M19.6 / M19.7: general escape/lifetime analysis and inference for
escaping closures (M19.6), and optimization/benchmark hardening (M19.7). A
conditional/branch *moved* closure currently surfaces an internal SIR verifier
error (`invalid or duplicate drop of closure slot`) rather than a clean source
diagnostic; it is not in the supported set and is deferred with M19.6 CFG data-flow
work.

**Out-of-scope tree failure (not M19.5).** `cargo test --workspace --no-fail-fast`
reports 2 failures, both in `sushi-driver/tests/native.rs` map tests
(`moving_map_iteration_transfers_entries_and_cleans_remainder_on_break`,
`map_resize_replacement_removal_and_drop_preserve_owned_values`). They fail at
SIR verification with `duplicate or invalid TextDrop of value %vN`, an effect of
the uncommitted M20 text-runtime work (a new `TextDrop` instruction + verifier +
lowerer path) already in the working tree — unrelated to closures, the LLVM
toolchain, or this audit. No LLVM/env failures.

Audit commands from `compiler/`: `cargo fmt --all -- --check` and
`cargo clippy -p sushi-ir -p sushi-llvm -p sushi-driver --all-targets -- -D warnings`
pass. The focused environment, SIR verifier, driver/lowerer integration, and LLVM IR
test suites pass, and the native closure tests pass under `--ignored` now that
`llc-18` is available.

## 19. Fundamental compatibility result

The repository's existing by-value capture policy is compatible with the hybrid
memory model. It avoids dangling references and permits a stack or heap environment
to own concrete captures.

M19.3 provides the concrete typed environment and initialization-plan metadata, and
M19.4 provides the verified typed SIR closure representation and source-to-SIR
lowering. M19.5 adds LLVM-text lowering for a supported subset and verifies it by
native execution under the LLVM 18.1.3 toolchain: deterministic, reverse-order,
exactly-once capture cleanup is confirmed at runtime, and unsupported cases are
rejected at compile time. Escape/lifetime destruction hardening is M19.6, and
optimization/benchmarking is M19.7.
