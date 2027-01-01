# M19 Closure Implementation Roadmap

**Architecture gate:** M19.1–M19.4 complete; M19.5 supported scope complete and
natively verified. LLVM text lowering and IR-level cleanup ordering are
implemented for a supported subset. SIR verification rejects incomplete/moved-field
destruction states, and native LLVM 18 execution (`llc-18`) now verifies
deterministic, reverse-order, exactly-once capture cleanup at runtime. M19.6 has not
started.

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

**Status: COMPLETE for the supported non-escaping, by-value capture subset — LLVM
emission, static cleanup validation, and native execution all verified under LLVM
18.1.3. Unsupported cases are rejected; escape/lifetime analysis and optimization
remain M19.6/M19.7.**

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

- Cleanup glue is generated for cleanable fields and called in reverse order by
  direct environment, closure-value, closure-slot, and closure-backed function-value
  drops. Heap environment deallocation follows field cleanup.
- Zero-sized `nothing` fields are initialized as language-level expressions while
  omitting nonexistent LLVM storage; a source-level owned-capture test verifies the
  capture retains its destructor and is dropped once.
- The SIR verifier requires all fields initialized before finish/drop and rejects
  duplicate drops or use after a field move. Lowering initializes captures in order;
  partial initialization has no recoverable failure path and there are no runtime
  field flags. Owned capture moves requiring moved-field cleanup and nested Move
  captures remain explicitly rejected.
- Verifier, lowerer/driver and LLVM IR tests pass for the covered static paths.
  The LLVM 18.1.3 toolchain (`llc-18`, `opt-18`) and the Sushi runtime archive are
  present, and `cc` is GCC 13.3. The native closure tests now build and run the
  emitted executables, so deterministic reverse-order, exactly-once capture cleanup
  is verified at runtime, not only in IR text.

**Defects fixed in this audit (`sushi-llvm`):** a per-emission-site counter so a
closure drop duplicated across CFG exit blocks no longer defines the same function
SSA local twice; and distinct code-temp suffixes so `ClosureConstruct` /
`ClosureInvoke` / `FunctionValueFromPointer` no longer collide on `%v{n}_code`.

**Native execution results (verified, `llc-18` present):**

- driver `owned_capture_cleanup_runs_natively_in_reverse_order_exactly_once` →
  `19 10 9`;
- driver `early_return_and_normal_closure_cleanup_run_natively_once_per_path` →
  `closure / clean closure / closure / after / clean closure`;
- driver `nested_owned_structure_capture_cleanup_runs_natively` → `3 / clean nested`;
- driver `copy_closure_runs_natively_when_llc18_is_available` → `7 9`;
- `sushi-llvm` `synthetic_multiple_owned_cleanup_runs_natively_in_reverse_order` →
  `3 2 1`; `synthetic_zero_sized_capture_destructor_runs_natively_once` → destructor
  once.

**Audit verification results** (run from `compiler/`):

- `cargo fmt --all -- --check`: passed.
- `cargo clippy -p sushi-ir -p sushi-lower -p sushi-llvm -p sushi-driver --all-targets -- -D warnings`:
  passed.
- `cargo test -p sushi-closures --test environments`: 8 passed.
- `cargo test -p sushi-ir --test verifier`: 24 passed.
- `cargo test -p sushi-lower closure`: 0 tests matched; actual source-to-SIR lowerer
  coverage is in `cargo test -p sushi-driver --lib closure_sir_tests`.
- `cargo test -p sushi-llvm --test closures`: 10 passed + 2 native tests pass under
  `--ignored` now that `llc-18` is available.
- `cargo test -p sushi-driver --test closures`: all pass, including the native
  closure tests under `--ignored` (`--include-ignored` → 15 passed, 0 failed).
- `cargo test --workspace --no-fail-fast`: all closure/native-closure targets pass.
  The only 2 failures are in `sushi-driver/tests/native.rs` map tests
  (`moving_map_iteration_transfers_entries_and_cleans_remainder_on_break`,
  `map_resize_replacement_removal_and_drop_preserve_owned_values`), which fail at
  SIR verification with `duplicate or invalid TextDrop of value %vN` due to the
  uncommitted M20 text-runtime work already in the tree — not a closure, LLVM, or
  environment issue, and outside the M19.5 scope.

## M19.6 — Ownership, Escaping Lifetimes and Deterministic Destruction

**Scope:**

- complete escape analysis;
- integrate closure moves and construction with CFG data flow;
- reject closure capture/return escape violations;
- extend cleanup across loop exits, conditional construction, and escape/lifetime
  paths beyond the tested local early-return cases;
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

M19.5's supported non-escaping, by-value capture subset is complete: LLVM 18
native closure invocation and cleanup tests run successfully, and two `sushi-llvm`
temp-naming defects found in this audit are fixed and covered. Do not start M19.6
until its own gate is met; partial-environment cleanup with recoverable failure and
general escape/lifetime analysis remain M19.6 work rather than being claimed as
verified here. Separately, the 2 out-of-scope M20 text-runtime map failures
(`duplicate or invalid TextDrop`) in `sushi-driver/tests/native.rs` should be
tracked under M20, not M19.5.
