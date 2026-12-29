# M19.1 Closure Semantics and Environment Architecture

**Status:** M19.1 architecture complete; native closure implementation not started.

## 1. Executive summary

Sushi closures are existing source expressions with the syntax `taking ... giving ...`
or `taking ...` followed by a block ending in `end`. The repository currently supports
parsing, function-value typing, capture discovery, and ownership analysis that moves or
copies captures. It does not support native lowering, environment construction,
closure invocation, escaping-closure lowering, or closure destruction.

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

The following remains rejected:

```sushi
define bad with local as whole number giving function from (whole number) to whole number
    give back taking value as whole number giving local plus value
end
```

This is valid in the owned-capture model if `local` is a Copy capture and passed by
value. Returning closure from a function with an owned text capture is also valid:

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

The existing cleanup model supplies the base mechanism:

- scopes schedule drops in reverse declaration order;
- cleanup flags guard conditional/early paths;
- `DropPlace` marks an owned place destroyed;
- recursive cleanup glue handles boxes, lists, maps, structures and choices.

For closures:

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

M19.1 does not reserve new closure diagnostic codes. Implementation should reuse the
existing registry.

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

## 17. Fundamental compatibility result

The repository's existing by-value capture policy is compatible with the hybrid
memory model. It avoids dangling references and permits a stack or heap environment
to own concrete captures.

The main implementation blocker is not syntax or typing. It is the missing typed
closure/environment representation across monomorphization, ownership CFG, SIR,
lowering and LLVM. M19.2 should start by adding capture metadata and closure type
identity without changing LLVM lowering yet.
