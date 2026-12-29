# M19 Closure Implementation Roadmap

**Architecture gate:** M19.1–M19.4 complete; M19.5 partial. LLVM closure lowering
and cleanup emission exist for a subset, but native execution and exact-once
destruction are not yet verified. M19.6 has not started.

## M19.1 — Closure Semantics and Environment Architecture

**Status: COMPLETE**

- audit parser, type checker, ownership, monomorphization, SIR, LLVM and runtime;
- define by-value capture semantics;
- define structural function types and concrete environment layout;
- define stack/heap escape policy;
- define destruction, SIR, LLVM and generic integration;
- create M19.1 architecture and decision documents.

Exit criteria: architecture and status documents exist and repository findings are
verified against source.

## M19.2 — Capture Analysis and Closure Type Representation

**Status: COMPLETE**

- typed capture metadata is recorded in `sushi-types::TypedProgram`;
- closure and variable identities reuse AST `NodeId` values through typed wrappers;
- capture ordering follows deterministic first-reference discovery;
- `CaptureMode::ByValue`, copy/move ownership and typed environment fields are explicit;
- source `Type::Function` remains unchanged;
- environment descriptors are keyed by closure identity and concretized per mono instance;
- descriptor validation covers identity, fields, duplicates and unresolved inference types;
- no SIR, LLVM, runtime allocation or invocation behavior was added.

No LLVM lowering in this milestone.

## M19.3 — Closure Environment Generation

**Status: COMPLETE**

**Scope boundary:** generate concrete typed environment metadata and deterministic
initialization plans after monomorphization and ownership analysis. Executable SIR
closure construction, runtime allocation, environment drop glue and LLVM lowering are
explicitly deferred to later milestones.

- audit and document M19.2 prerequisites (identity, metadata, Copy/Move, ordering,
  descriptors, generic substitution, nesting and descriptor validation);
- add the `sushi-closures` stage between ownership analysis and lowering;
- generate per-closure environment identities, ordered concrete fields, capture
  mapping, ownership, generic instance identity, nested parent/child links, canonical
  `DataLayout` offsets/sizes/alignment and empty/non-empty storage policy metadata;
- generate deterministic Copy/Move initialization plans with source identity,
  ordering, source/destination ownership transitions and prefix-only partial
  initialization queries;
- aggregate module and per-instance ownership capture facts without adding a second
  ownership engine;
- validate generated representations and reject malformed IDs, fields, layouts,
  links, steps, states and sources; separate source diagnostics (`E0320` for
  unsupported capture layouts) from internal invariant violations;
- test empty, Copy/Move, deterministic, nested, generic, method, canonical-Cleanup,
  malformed-representation, partial-initialization and driver integration behavior;
- update architecture, roadmap and master status documents.

No closure SIR operations, runtime environment allocation/free, closure ABI lowering
or environment drop glue are added in M19.3.

## M19.4 — Typed SIR Closure Operations and Verification

**Status: COMPLETE**

- `SirType` distinguishes `Value`, `FunctionValue`, `FunctionPointer`, `Closure`,
  `Environment`, and `ClosurePointer`;
- concrete closure definitions, environment metadata, and `ClosureFunctionMetadata`
  are stored directly on `sushi_ir::Module` and `Function`;
- environment create/init/finish/read/move/drop, closure construct/invoke/move/drop,
  closure-slot, and function-value SIR operations are defined and verified;
- `sushi-lower` schedules and lowers closure bodies (including nested closures and
  monomorphized generic instances), capture reads (`ClosureEnvironmentReadField`),
  closure expression construction (`ClosureEnvironmentCreate`..`ClosureConstruct`),
  concrete closure slots, structural `FunctionValue` erasure, and `ResolvedCall::FunctionValue`
  invocation (`ClosureLoad`+`ClosureInvoke`, immediate `ClosureInvoke`+`ClosureDrop`,
  and `FunctionValueInvoke`+temporary `FunctionValueDrop`);
- `sushi-driver` routes `frontend.closures` into `lower_module_with_closures`;
- `sushi-ir` verifies metadata identity, layout, nesting links, initialization plans,
  Copy/Move agreement, plan source agreement, invocation signatures, and CFG ownership
  states (including `FunctionValue` tracking across slots, calls, invokes, captures,
  and variant fields);
- `sushi-llvm` preserves the explicit unsupported-closure diagnostic stopping at M19.4;
- verifier negative tests and source-to-SIR driver/unit tests cover both valid and
  malformed closure SIR.

No LLVM closure lowering or runtime environment allocation is part of this gate.

## M19.5 — Native LLVM Closure Lowering

**Status: PARTIAL (LLVM emission only; native execution and destruction guarantees unverified)**

**Scope:**

- emit `{ ptr code, ptr environment }` closure values;
- preserve direct named-function calls;
- emit indirect closure calls;
- emit stack and heap environment storage;
- emit closure drop calls and free callbacks;
- run native invocation, argument, return and generic closure tests.

**Implemented:**

- concrete LLVM environment struct definitions and canonical layout validation;
- stack Allocas for non-empty Deferred/Stack environments and heap allocation for
  explicit Heap environments using existing `sushi_alloc_box`;
- hidden environment pointer parameters for closure body functions;
- `{ ptr, ptr }` closure values and indirect calls;
- closure/function-value conversion and invocation lowering;
- ordinary named function pointers and direct named calls remain separate.

**Explicitly unsupported:** escaping function-typed closure returns/parameters,
structural function captures (`E0320`) and concrete closure-slot capture.

**Verification and destruction limits:**

- LLVM 18 `llc` is unavailable in the current environment. The native execution
  test is ignored, not passed; emitted LLVM has not been assembled or executed.
- Cleanup glue is emitted per cleanable environment field in reverse field order.
  The SIR environment has no per-field moved/initialized state, so exact-once
  destruction for partial initialization is not proven. Direct owned-value moves
  of non-Copy captures requiring cleanup and nested Move captures are rejected
  because no runtime moved-field state is represented.

## M19.6 — Ownership, Escaping Lifetimes and Deterministic Destruction

**Scope:**

- complete escape analysis;
- integrate closure moves and construction with CFG data flow;
- reject closure capture/return escape violations;
- add early-return and loop-exit environment cleanup;
- test moved closure, nested closure, conditional construction and collection handoff;
- harden heap environment destruction.

## M19.7 — Optimization, Benchmarks and Hardening

**Scope:**

- implement zero-capture and stack environment optimizations;
- investigate scalar replacement/inlining;
- add allocation-count instrumentation if practical;
- benchmark closure workloads against direct Sushi and Rust;
- run fuzz, malformed-SIR and native regression suites;
- update specification if implementation behavior becomes normative.

## Recommended next action

Complete M19.5 verification and destruction guarantees: run the ignored native test
with LLVM 18, establish exact-once destruction for partial-initialization paths,
and test cleanup ordering before starting M19.6.
