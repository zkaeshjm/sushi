# ADR M19: Closure Semantics and Environment Decisions

**Status:** Accepted for M19.1 architecture.

## D1. Preserve by-value capture only

**Decision:** Sushi closures capture Copy values by copy and non-Copy values by move.
Captured bindings are read-only. Borrowed and changing captures are rejected.

**Reason:** This is already documented in ADR-0010 and implemented partially in
the type/ownership phases. It avoids lifetime parameters and inferred mutable aliases.

**Alternatives rejected:**

- inferred shared borrows: powerful but requires lifetimes and escape proofs absent
  from the v0.1 ownership model;
- mutable borrows: require exclusive capture alias state and `FnMut`-style closure
  traits;
- implicit reference capture: unsafe because captures could outlive stack bindings;
- implicit clone for non-Copy values: violates ownership transfer and hides cost.

## D2. Keep capture environment out of source function types

**Decision:** `function from (A...) to R` remains the source/structural callable type.
Environment layout is represented only after capture analysis and in typed SIR.

**Reason:** Existing parser and type checker already use `Type::Function`; changing
source identity would require major type-system work for no current safety benefit.

**Alternatives rejected:**

- environment-typed function types: more precise but introduces nominal/inferred
  closure types and incompatibility with existing function argument types;
- nominal closure types: would require separate declaration syntax and prevent ordinary
  closures from matching functions with the same signature.

## D3. Generated environments use concrete typed layouts

**Decision:** Generate a named concrete environment type or equivalent typed aggregate
for each closure instance. No untyped byte buffers or `void*` fields are allowed.

**Reason:** SIR verification and LLVM layout require field types, alignment and sizes.
Typed layouts integrate with existing aggregate, move and cleanup operations.

**Alternatives rejected:**

- closure object only, environment opaque: weak verification and unsafe ABI;
- byte buffer: bypasses typed storage and cleanup;
- heap allocation for every closure: unnecessary cost and not required for safety.

## D4. Escaping closures require owned captures

**Decision:** Escaping closures capture by copy/move only. Heap environment allocations
contain owned copies or moved captures; borrowed views are rejected.

**Reason:** This is the smallest safe escape model. It prevents stack lifetimes and
borrowed references from surviving the defining scope.

**Alternatives rejected:**

- region retention of borrowed captures: not compatible with ordinary lexical
  lifetimes and would require region escape metadata;
- hidden reference counting: conflicts with the unique-owned model;
- trace GC: conflicts with deterministic destruction.

## D5. Use stack environments for proven non-escaping closures

**Decision:** A closure whose value is proven not to outlive its lexical scope should
use an Alloca/stack environment or environment elimination.

**Reason:** It avoids heap allocation for the dominant local callback case.

**Alternatives rejected:**

- always heap allocate: safe but avoids existing stack/cleanup optimizations;
- always stack allocate and reject escaping: too restrictive for returned closures;
- runtime escape decision: escape must be statically owned and verified.

## D6. Heap environments use the existing allocator

**Decision:** Heap closure environments use `sushi_alloc_box` and `sushi_free_box`,
following the existing allocation-failure contract.

**Reason:** The repository already uses this allocator for boxes and collection
headers and has an explicit abort policy. Reusing it avoids a second allocator.

**Alternatives rejected:**

- runtime `malloc` directly: bypasses layout and allocator consistency;
- recoverable allocation result: allocation failure is intentionally process-trapping
  in the current native subset;
- RC environment wrapper: hidden ownership and deferred destruction.

## D7. Closure invocation uses an environment ABI

**Decision:** Closure values use `{ code_pointer, environment_pointer }`. The code
pointer receives the environment pointer followed by source parameters.

**Reason:** This is a compact typed native ABI and is compatible with non-capturing
closures using a null environment pointer.

**Alternatives rejected:**

- closure object as an implicit argument plus an existing function ABI: less explicit
  and harder to verify;
- function pointer only: cannot represent captures;
- context object passed at the end: less consistent with direct call lowering.

## D8. Preserve direct calls

**Decision:** Ordinary named functions remain direct SIR calls. Only closure/function
values use indirect calls. Named functions may be wrapped as function values with a
null environment pointer.

**Reason:** This preserves existing direct-call performance and lowering behavior.

## D9. Extend existing ownership and cleanup

**Decision:** Add closure construction/move/drop events to the ownership CFG and SIR
verifier. Use existing cleanup flags and recursive cleanup glue for environment
destruction.

**Reason:** Closure destruction is a resource ownership problem, not a new runtime
garbage-collection mechanism.

**Alternatives rejected:**

- closure-specific runtime GC/RC: conflicts with deterministic ownership;
- no environment drop for non-Copy captures: leaks owned resources;
- manual source drop syntax: ordinary safe code should not manage memory manually.

## D10. Monomorphize closure bodies as instances

**Decision:** Generate closure body/environment identities from each concrete
monomorphized enclosing function instance. Do not add independent closure generics.

**Reason:** M17 already performs deterministic concrete instantiation and names
instances. Closure bodies should consume that mechanism rather than create another.

**Alternatives rejected:**

- generic closure environment templates in LLVM: unresolved generic types can reach
  LLVM;
- one generic closure ABI erased to an untyped pointer: unsafe and unverifiable;
- independent closure type parameter inference: not required by Phase 1.
