# M19 Closure Implementation Roadmap

**Architecture gate:** M19.1 complete. Native implementation is not started.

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

**Scope:**

- generate concrete environment types after monomorphization;
- emit capture copy/move initialization;
- add stack-environment Alloca support;
- add heap-environment allocation for escaping closures;
- add environment move and drop metadata;
- generate environment drop glue using existing cleanup infrastructure;
- test partial/conditional initialization and destruction.

No full native invocation is required until M19.4/5, but environment construction
must be represented in SIR and verified.

## M19.4 — Typed SIR Closure Operations and Verification

**Scope:**

- add closure create/capture/invoke/drop/move operations;
- define and verify concrete closure/environment types;
- verify argument/result signature and environment field types;
- reject repeated drop, move-after-move and capture mismatch;
- integrate closure ownership with existing SIR ownership verification;
- add malformed-SIR tests.

No LLVM lowering is part of this gate.

## M19.5 — Native LLVM Closure Lowering

**Scope:**

- emit `{ ptr code, ptr environment }` closure values;
- preserve direct named-function calls;
- emit indirect closure calls;
- emit stack and heap environment storage;
- emit closure drop calls and free callbacks;
- run native invocation, argument, return and generic closure tests.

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

Stop after M19.2 and wait for approval. M19.3 should implement concrete environment
generation and initialization without native closure invocation or LLVM lowering.
