# Master Implementation Status — Milestones 15–20

**Status date:** updated continuously. Every milestone entry records concrete
evidence, tests, design decisions and honest limitations. A milestone is marked
COMPLETE only when its acceptance criteria are met; otherwise it is IN PROGRESS
or BLOCKED with the specific technical blocker stated.

Legend: `NOT STARTED` · `IN PROGRESS` · `BLOCKED` · `COMPLETE`

---

## Sushi 1.0 readiness snapshot — 2027-01-01

**Verdict: NOT READY for 1.0.** The compiler implements substantial frontend,
ownership, SIR, native core, collection, and partial closure functionality. The
readiness audit identified release-blocking Text representation/ownership risks;
M20 is now addressing those risks but has not passed its completion gates.
Standard-library sources, CI, supported-platform evidence, and release/tooling
workflows are also incomplete. M19.5's supported non-escaping, by-value capture
subset is now **complete and natively verified**: the LLVM 18.1.3 toolchain
(`llc-18`/`opt-18`) is installed and the native closure invocation/cleanup tests
pass, confirming deterministic reverse-order, exactly-once capture cleanup at
runtime. Two `sushi-llvm` closure drop temp-naming defects found in the M19.5 audit
are fixed and covered. The evidence, risk classification, test results, and phased
recommendations are in the
[Sushi language readiness audit](../docs/audit/sushi-language-readiness-audit.md).
This snapshot does not change historical milestone records or start M19.6.

---

## Milestone 15 — Heap provenance soundness hardening

**Status: COMPLETE (with one documented, ownership-dependent assumption).**

### What was implemented

- **Path-sensitive memory-slot model.** The box-liveness data flow now carries a
  per-function `Frame` with (a) identity states, (b) box-slot may-sets, and (c)
  per-value provenance. `Reinitialize`/`Store` replace a slot's contents on the
  current path; `Load`/`MoveOut` from a slot read the current may-set; branch/loop
  joins merge slot may-sets. This makes reinitialization/reallocation-after-free
  accepted while a stale alias of an earlier instance stays rejected.
- **Distinct identities on reinitialization.** A slot reinitialized with a second
  allocation holds exactly the second allocation; freeing it leaves the first
  allocation untouched (new positive test).
- **Branch-merged slots.** When a slot may hold either of two allocations on
  different branches, freeing a load invalidates every possible identity, and
  using either allocation afterwards is rejected (new negative test).
- **Borrowed-parameter rule.** A function whose parameter is a `borrowed`/`changing`
  view of a box must never free it; the callee body is verified and such a free is
  rejected (new negative test). Owned box parameters may be freed/consumed (new
  positive test).
- **External trust boundary.** Calls to functions without a verified summary
  conservatively mark box arguments maybe-freed; returned boxes from unverified
  calls get fresh identities and use-after-free of them is rejected.
- **Adversarial SIR tests added** (4 new): branch-merged slot contents, borrowed
  param freed, owned param freed, multiple allocation sites stored/reinitialized.

### Files changed

- `compiler/crates/sushi-ir/src/box_liveness.rs` — Frame-based data flow,
  dynamic slot may-sets, borrowed-parameter check, call summaries.
- `compiler/crates/sushi-ir/tests/variants.rs` — new positive/negative tests.

### Tests

Workspace suite: **206 tests** (was 202). `cargo test --workspace`,
`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`
all pass.

### Performance effects

Compile-time only; emitted runtime code is unchanged. No benchmark regression
(see `benchmarks/README.md`).

### Documentation

- `architecture/ownership-analysis.md`, `architecture/algebraic-types.md`,
  `specification/ownership.md` updated; changelog and this file updated.

### Known limitations

- **Loop re-execution of an allocation site** reuses the site's abstract identity
  (reset to Live on re-allocation). This is sound **given the ownership layer**,
  which guarantees a box has exactly one owner and cannot be retained across loop
  iterations as a second owner; stale register aliases across iterations cannot
  exist in well-formed Sushi lowering. The box verifier does not independently
  prove this property.
- Unknown-provenance **cross-value** aliasing is still under-reported (unknowns
  are tracked per-value with copies sharing a tag). A "points-to top" domain would
  over-reject valid programs, so it is not used.
- Interprocedural summaries are signature-derived with a body check for borrowed
  parameters; callee-internal preservation/consumption beyond that is not modeled.

---

## Milestone 16 — Choice representation: typed shared-payload storage

**Status: COMPLETE (typed shared-payload storage; pointer-addressed values not
adopted because the typed-storage change achieved the performance objective).**

### What was implemented

- The shared payload storage field changed from a byte array (`[N x i8]`) to the
  **typed payload struct of the largest variant** (`{ i64, { i64 } }` for
  `option of whole number`, `{ i64, { i64, ptr, ptr } }` for the recursive tree).
  `MakeVariant`/`VariantField` store/extract through a `bitcast` to the active
  variant's payload struct; the scratch slot is **zero-initialized** before
  construction, so smaller variants have defined trailing bytes (no uninitialized
  payload reads).
- `DataLayout::largest_payload_fields` is the canonical source of the shared
  storage type choice; sizes/alignments unchanged (tag + max payload size).
- **Measured performance:** SROA now scalarizes per typed field instead of per
  byte. Full benchmark run: `option` ~120→66 ms, `variant` ~153→51 ms, `nested`
  ~290→98 ms, `large_choice` ~136→26 ms, `recursive` ~3414→1703 ms; `errors` now
  faster than Rust (ratio 2.13). `box_alloc` remains slow (allocator + drop glue).
- All 206 tests pass, including every ownership/cleanup and algebraic native test.

### Files changed

- `compiler/crates/sushi-ir/src/data_layout.rs` — `payload_fields`,
  `largest_payload_fields`.
- `compiler/crates/sushi-llvm/src/lib.rs` — typed shared storage in
  `enum_storage_type`, `MakeVariant` (zero-init), `VariantField`.
- Tests updated: `data_layout` unit test and `boxes_native` IR assertions.

### Known limitations

- Values remain SSA aggregate `{ tag, largest-payload }`; true pointer-addressed
  enums (choices as addresses, in-place initialization) were not adopted because
  the typed-storage representation already met the performance objective without
  an invasive SIR/emitter rewrite. Byte-array note removed from docs; benchmarks
  expose remaining `box_alloc` overhead.

---

## Milestone 17 — Full generic monomorphization

**Status: COMPLETE.**

### What was implemented

- **Dedicated monomorphization crate/phase — `compiler/crates/sushi-mono`.** A new
  library crate sits between type checking and SIR lowering. It scans non-generic
  roots (functions, implementation methods, constants), collects concrete
  instances of generic functions through typed `ResolvedCall::Function` entries,
  substitutes enclosing instance environments, deduplicates by symbol, validates
  every concrete type, and returns a deterministic sorted `MonoProgram`.
- **Concrete-type and contract-bound validation.** No `Type::Parameter`,
  `SelfType`, inference `Variable` or `Error` may reach SIR/LLVM. Generic
  function signatures, structure/choice arity, method receivers and all type
  arguments are checked; user and built-in bounds are verified with
  `implemented_contract`. Wrong arity, missing local generic bodies and imported
  generics report `E0318`; unresolved parameters/expected-type ambiguity report
  `E0306`; missing bounds report `E0305`; non-converging instantiation reports
  `E0319` with a bounded chain and explicit depth/instance caps
  (`MAX_INSTANCE_DEPTH = 64`, `MAX_INSTANCES = 4096`).
- **Deterministic collision-free symbols.** `monomorphized_symbol` uses a
  length/tag-prefixed hexadecimal structural encoding (`__sushi_mono__...`);
  `sushi-llvm::mangle_symbol` now emits an injective `__s`-prefixed byte-level
  encoding (`_` → `__`, other non-alphanumerics → `_hh`). No `$` or lossy
  punctuation/underscore names remain.
- **Lowering consumes `MonoProgram`.** `sushi-lower::lower_module` no longer
  discovers demands during lowering. It emits all concrete instances in sorted
  order with substituted signatures/bodies, resolves generic calls through
  `MonoProgram::symbol_for`, and generates recursive drop glue only for concrete
  recursive types reachable from lowered functions plus non-generic recursive
  declarations. Generic templates never leak `Type::Parameter` into SIR.
- **Per-instance ownership checking.** `sushi-ownership` skips generic templates
  in the normal walk and exposes `check_ownership_instance`, which substitutes a
  synthetic single-declaration module/interface/typed tables for each concrete
  instance. Call-argument parameter substitution uses resolved `type_arguments`.
  This catches move/borrow errors for non-Copy or borrowed concrete arguments
  while permitting Copy concrete instances.
- **Hardened SIR verifier.** `sushi-ir` rejects unresolved types in concrete
  function signatures, parameters, instructions and defined values; validates
  named structure/choice arity; and allows `Type::Parameter` only inside layout
  templates for their declared generic parameter lists.
- **Expected-type inference for payload-free generic choices.** A value such as
  `Tree.leaf` under an expected `Tree of Tracked` now instantiates concrete type
  arguments and validates bounds (without context it reports `E0306`).
- **Native generic support.** Generic functions, structures, choices, nested
  type arguments, contract bounds, recursion, cleanup of boxed generic payloads,
  concrete recursive generic choices (`Tree of Tracked`) and deterministic LLVM
  output work through the normal native pipeline. `examples/generics` runs
  natively with exact expected output.

### Files changed

- Added `compiler/crates/sushi-mono/` (`Cargo.toml`, `src/lib.rs`,
  `tests/monomorphize.rs`) and workspace membership/dependencies.
- `compiler/crates/sushi-diagnostics/src/lib.rs`: `E0318`
  `INVALID_INSTANTIATION`, `E0319` `EXPANDING_INSTANTIATION`.
- `compiler/crates/sushi-lower/src/lib.rs`, `Cargo.toml`: consume `MonoProgram`,
  lower sorted instances, resolve call symbols, concrete recursive glue
  collection; removed old demand worklist and lossy `type_mangle`/legacy symbols.
- `compiler/crates/sushi-driver/src/lib.rs`, `Cargo.toml`: run monomorphization
  after typing, render mono diagnostics, check each concrete instance's
  ownership, pass `MonoProgram` to lowering.
- `compiler/crates/sushi-ownership/src/{lib.rs,cfg.rs,checker.rs}`: template
  filtering, `check_ownership_instance`, call substitution.
- `compiler/crates/sushi-hir/src/types.rs`: `Type::contains_unresolved`.
- `compiler/crates/sushi-ir/src/lib.rs`: concrete-type/arity/template
  verification.
- `compiler/crates/sushi-llvm/src/lib.rs`: injective symbol mangling.
- `compiler/crates/sushi-types/src/{checker.rs,lib.rs}`: generic bound helpers,
  expected-type inference for payload-free generic choice values, unused helper
  cleanup.
- Tests added/updated: `sushi-mono/tests/monomorphize.rs` (7),
  `sushi-driver/tests/generics_native.rs` (9),
  `sushi-ownership/tests/generic_instances.rs` (2),
  `sushi-ir/tests/concrete_types.rs` (2), `sushi-llvm/tests/mangling.rs` (1).
- Documentation/new architecture note:
  `architecture/monomorphization.md`, plus spec/status/README/changelog/
  benchmark docs.

### Tests and verification

- `cargo test --workspace`: **227 tests passed** (up from 206; +21 M17 tests),
  including all prior source/diagnostics/syntax/HIR/type/ownership/SIR/opt/LLVM/
  driver regression suites.
- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`: clean.
- Native manual/e2e evidence: `examples/generics`, contract bounds (built-in and
  user), generic cleanup/box drop order (`made h / consume / clean local / clean
  hbox / made w / full / clean wbox`), recursive generic tree cleanup
  (`built / root / clean root / clean branch / clean b1 / clean b2 / clean
  empty`), payload-free generic choice expected-type inference, deterministic
  repeated LLVM IR emission.

### Benchmarks

New generic suite (`benchmarks/run_generic_benchmarks.py`) compares generic Sushi,
handwritten concrete Sushi and generic Rust on two workloads (`generic_ops`,
`generic_tree`) with exact-output checks, min/median over 5 runs, executable
bytes, RSS, allocation-call checks and IR observations in
`benchmarks/results/generic_*`. Recorded results (local x86-64, LLVM 18.1.3,
`opt -O3`/`llc -O3`, Rust 1.101.0 `-C opt-level=3`; shared-host timing noise is
real):

| Workload | Generic Sushi min ms | Concrete Sushi min ms | Rust min ms | concrete/generic | rust/generic |
| --- | ---: | ---: | ---: | ---: | ---: |
| generic_ops | 6.420 | 6.368 | 1.680 | 0.99 | 0.26 |
| generic_tree | 944.756 | 763.203 | 644.475 | 0.81 | 0.68 |

Executable sizes (unstripped): generic/concrete Sushi ~5.51 MB, Rust ~4.61 MB;
RSS ~12 MB for all variants. `generic_ops` has no allocation-like calls in any
variant; `generic_tree` uses `sushi_alloc_box`/`sushi_free_box` (Sushi) and
`__rust_alloc`/`__rust_dealloc` (Rust). IR observations confirm 4 concrete
monomorphized definitions for `generic_ops` and 1 for `generic_tree`, with
concrete recursive drop glue for `Tree of whole number`; optimized `generic_ops`
inlines the instances down to the output call. No broad zero-cost claim: generic
code is within noise of concrete Sushi on `generic_ops`, slower on
`generic_tree` in this run, and Rust is faster on both.

### Known limitations (honest)

- No explicit call-site generic argument syntax; instantiation is inferred from
  arguments/expected type. Payload-free generic choices require an expected type
  (`E0306` otherwise).
- Imported generic function bodies are not available natively; calls are rejected
  with `E0318` instead of miscompiled. Generic methods/generic user impls and
  trait objects remain v0.1 limits.
- Generic templates are ownership-checked per concrete instance; errors only
  present for specific concrete ownership types appear when those instances are
  demanded.
- Code size grows with distinct instances (capped at 4096); no shared generic
  representation or cross-module instantiation yet.
- Collections (`list`/`map`) were outside M17; M18's partial source lowering is
  documented below. Closures now have M19.1–M19.4 metadata, environment planning,
  and typed SIR lowering, and M19.5's supported non-escaping, by-value capture
  subset lowers to native LLVM and is natively verified under LLVM 18.1.3
  (`llc-18`); escaping closures and shared/mutable captures remain deferred to
  M19.6/M19.7.

---

## Milestone 18 — Native collections

**Status: COMPLETE (native collections; borrow retention is conservatively scoped and allocation failure follows the documented abort policy).**

### Implemented in this session

- The existing typed SIR collection operations, collection verifier, LLVM
  lowering and allocator-backed runtime are connected to source lowering for
  `new_list`, list literals, `length`, `is_empty`, `push`, `get`, `pop`,
  `insert_at`, `remove_at`, indexed reads/replacement, `clear`, and borrowed,
  changing and moving list iteration.
- `new_map`, map literals, `length`, `is_empty`, `insert`, `get`, `contains`,
  `remove` and `clear` lower to native operations. Primitive and user `Hashable`/
  `Equal` implementations get concrete native callbacks.
- List and map scope drops lower through concrete callback functions to runtime
  destruction; callbacks recurse through owned collection contents and invoke
  existing user cleanup glue.
- Native integration coverage builds and runs a list program that pushes values,
  reads/replaces/removes elements, iterates borrowed and moved lists, exercises map
  replacement/lookup/removal/literals/nesting, and checks exact output. The existing
  `examples/maps` program also compiles and runs with exact output.
- Immutable and `changing value` map iteration lower through typed map-capacity,
  slot-state and slot-pointer SIR operations. Iteration order is runtime slot
  order and documented as unspecified; structural mutation is blocked for the
  full loop borrow. Moving map iteration uses typed key/value take operations,
  tombstones each yielded entry, and drops unvisited occupied entries on exit.
- `new_list()` and `new_list(initial_capacity)` plus `List.capacity()` are
  implemented. Zero capacity allocates no element buffer; positive capacity uses
  the runtime growth policy. Capacity is preserved by remove/clear.
- A compiler regression test verifies that storing `list.get`'s
  `option of borrowed T` retains the receiver borrow and rejects structural
  mutation while that result local remains in scope.
- Native tests cover moving map iteration over empty maps, tombstoned maps,
  cleanup-bearing values, boxed values, and nested lists, including early break
  and early return. Runtime tests cover repeated colliding-key deletion,
  reinsertion, resize, replacement, and moving entries out of a collision chain.
- A native cleanup test covers moving List iteration with empty input, early
  break, early return, and cleanup-bearing yielded and unvisited elements. A
  runtime callback-counter test confirms that a taken Map entry and the remaining
  occupied entries each receive exactly one key and value drop callback.
- A compiler regression rejects any use of a Map after moving iteration consumes it.
- Map rehash coverage includes non-Copy text keys and cleanup-bearing values;
  insertions past the resize threshold, replacement, removal and final destruction
  produce each expected cleanup observation exactly once.
- A forced-collision runtime test verifies tombstone-triggered rehash clears deleted
  slots without losing or changing any live key/value pair.
- Collection borrow-return analysis traces method receivers and borrowed helper
  arguments. Returning a borrow through an owned collection parameter is rejected;
  a helper with a borrowed List parameter works, and its result keeps the caller's
  collection borrow live. Branch, loop, nested-Option and moving-collection
  conflict regressions cover conservative borrow retention.

### Verification and limits

- `cargo fmt --all -- --check` passes.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` passes.
- `cargo test --workspace` passes: 240 tests, including native collection and SIR
  verification tests.
- The native collection test builds and executes the source program with exact
  output assertions spanning list/map operations, list/map iteration, changing
  map values, map replacement, and destruction of replaced and remaining owned
  map values.
- Map key types are currently limited at native lowering to primitive built-in
  keys and local concrete `Hashable`/`Equal` implementations. User implementations
  must satisfy the documented law `a == b => hash(a) == hash(b)`; the compiler
  checks contracts but cannot prove arbitrary implementation laws. Stored borrow
  results remain live through local scope exit, so mutations after their last use
  may be rejected. Allocation failure aborts under the existing runtime policy.
  Benchmarks are representative single-host workloads and do not measure runtime
  allocation counts.

### M18 acceptance audit

| Acceptance criterion | Status | Evidence |
|---|---|---|
| Native List | COMPLETE | Runtime List ABI and native List operation test |
| Native Map | COMPLETE | Runtime Map ABI and native Map integration tests |
| Generic collections | COMPLETE | M17 concrete callback generation and generic native tests |
| Nested collections | COMPLETE | Nested List/Map native cleanup and benchmark workloads |
| List API completeness | COMPLETE | Native coverage for append, access, update, remove, clear, iteration, length and capacity |
| Initial capacity | COMPLETE | `new_list(0)` and positive reserve assertions |
| Capacity query | COMPLETE | Typed `ListCapacity` SIR and growth/removal/clear assertions |
| Immutable iteration | COMPLETE | Native List and Map iteration tests |
| Changing-value iteration | COMPLETE | Native changing Map iteration; conflict rejected with live immutable borrow |
| Moving iteration | COMPLETE | List/Map break and return tests, consumed-Map rejection and Map callback-counter runtime test |
| Hash/equality correctness | COMPLETE | `Hashable` extends `Equal`; primitive and custom constant-hash callbacks tested |
| Collision handling | COMPLETE | Collision deletion, tombstone-triggered rehash, reinsertion, resize and lookup benchmark |
| Borrowing correctness | COMPLETE | Saved Option, branch/loop, helper-return and consume-conflict regressions |
| Ownership transfer | COMPLETE | Moving loops, removal/replacement and callback-counted Map take |
| Deterministic destruction | COMPLETE | Recursive cleanup callbacks and exact destruction observations |
| Early-exit cleanup | COMPLETE | List/Map early break and early return native tests |
| Zero-sized types | COMPLETE | Runtime ZST List test |
| Over-aligned types | COMPLETE | Runtime 64-byte-aligned List element test |
| Allocation correctness | COMPLETE | Checked capacity/stride arithmetic, allocator layout checks, documented abort policy |
| SIR verification | COMPLETE | Typed operand verification and malformed List/Map verifier regression |
| LLVM native execution | COMPLETE | Standalone native integration suite and generated IR inspection |
| Benchmark evidence | COMPLETE | Equivalent optimized Rust workloads, warmup, five runs and recorded results |
| Regression tests | COMPLETE | `cargo test --workspace`: 240 tests pass |

### Known limitations

CFG last-use borrow release remains a precision improvement; the existing
scope-retained policy is sound and tested. Recoverable allocation failures and
runtime allocation counters remain unsupported by the current ABI.

---

## Milestone 19 — Closures and capture analysis

**Status: M19.1 COMPLETE; M19.2 COMPLETE; M19.3 COMPLETE; M19.4 COMPLETE; M19.5 supported scope COMPLETE and natively verified; M19.6–M19.7 NOT STARTED**

### Evidence

`function from (…) to R` types and closures parse/type-check. Ownership analysis
models by-value captures; M19.3 generates concrete typed environments; M19.4
provides executable closure SIR; and M19.5 emits LLVM for a supported subset,
including allocation, invocation, and per-field cleanup glue. The SIR verifier
tracks field initialization/move state and rejects incomplete or repeated
destruction; the backend has no runtime per-field flags. With the LLVM 18.1.3
toolchain (`llc-18`/`opt-18`) now installed, the native closure tests build and run
the emitted executables, so deterministic reverse-order, exactly-once capture
cleanup is verified at runtime. Two `sushi-llvm` closure drop temp-naming defects
found in the M19.5 audit (a drop duplicated across CFG exit blocks, and a shared
code-pointer temp between construct and invoke) are fixed and covered. Direct
owned-value moves of non-Copy captures requiring cleanup and nested Move captures
remain explicitly rejected. M19.6 has not started.

### M19.1 architecture completion

- Existing implementation audited and the remaining closure pipeline gaps recorded.
- Source semantics retain the accepted by-value capture policy:
  Copy captures are copied, non-Copy captures are moved, captures are read-only,
  borrowed/changing captures are rejected, and no `move` syntax is added.
- Closure source types remain structural `function from (...) to R`; concrete
  environment identity is compiler metadata only.
- Generated environments use concrete typed layouts; stack storage is intended for
  proven non-escaping closures and heap storage for escaping closures in later
  milestones.
- Escaping closures own all captures. Borrowed captures and lifetime-parameter closure
  types are deferred.
- The architecture uses existing allocator, ownership CFG, SIR verifier, drop flags,
  recursive cleanup glue and monomorphization mechanisms rather than GC or RC.
- Architecture, decision record and implementation roadmap:
  `docs/design/m19-closures-architecture.md`,
  `docs/design/decisions/m19-closure-decisions.md`, and
  `docs/roadmap/m19-closures.md`.

### M19.2 implementation completion

- Added typed capture metadata to `sushi-types::TypedProgram`.
- Added `ClosureId`, `VariableId`, `CaptureMode::ByValue`,
  `CaptureOwnership::Copy/Owned`, `ClosureCapture`, `ClosureEnvironmentDescriptor`,
  `ClosureTypeInfo` and concrete monomorphized descriptor lookup.
- Capture ordering is deterministic first-reference order; nested closure IDs and
  descriptors remain independent.
- Copy/non-Copy ownership is derived from canonical structural classification.
- Captured view rejection remains a type/ownership diagnostic.
- `sushi-mono::MonoProgram` stores concrete environment descriptors keyed by the
  monomorphized enclosing symbol and source closure ID.
- No SIR closure operations, runtime environment allocation or LLVM closure lowering
  was added.

### M19.3 implementation completion

- Audited and documented prerequisites in `docs/design/m19-closures-architecture.md`:
  stable closure identity, typed capture metadata, canonical Copy/move
  classification, deterministic capture ordering, environment descriptors, generic
  substitution, nested closure support and descriptor validation.
- Added workspace crate `compiler/crates/sushi-closures` between ownership and
  lowering. `generate_closure_environments` produces a deterministic
  `ClosureEnvironmentProgram` keyed by `EnvironmentId` and indexed by concrete
  `ClosureInstanceId`.
- Each `ClosureEnvironment` records concrete closure/enclosing identity, ordered
  typed fields with source `VariableId`/name/ownership/span, capture-to-field mapping,
  generic instance identity where applicable, parent/child nested links, canonical
  `DataLayout` target/size/alignment and per-field offset/size/alignment, and storage
  policy (`NoStorage` for empty environments, `Deferred` for non-empty).
- Empty closures generate zero-size/one-alignment environments with no steps.
  Non-empty environment identity hashes the concrete enclosing symbol, closure node
  ID and ordered concrete field types into a collision-free encoded ID.
- Canonical `sushi_types::is_copy_type` now supplies Copy classification across the
  type checker, ownership checker, ownership CFG, monomorphization and closure
  generation. It includes Cleanup implementation awareness, structural choices and
  conservative recursion rejection.
- Initialization plans record ordered steps with source identity
  (`Binding`/`EnclosingField`), field index/name/type, `Copy`/`Move` operation, source
  `Initialized -> Initialized/Moved` transitions, destination
  `Uninitialized -> Initialized` transitions and capture span. `PrefixOnly` partial
  initialization is exposed by `initialized_fields_after` and `field_states_after`.
- `ClosureOwnershipFacts::from_outputs` aggregates module ownership output and
  per-instance ownership outputs from `sushi-ownership`; ownership capture facts are
  recorded with the existing checker/CFG rather than a second ownership engine.
- `sushi-mono` concretizes and validates closure descriptors for functions,
  implementation methods (shared `implementation_method_symbol`) and constant
  initializers, with public deterministic accessors.
- `sushi-driver` runs module and per-instance ownership checks, builds ownership
  facts, generates and validates closure environments before lowering, renders
  source-facing failures with source context, and reports internal invariant errors
  separately. The frontend retains the generated program for M19.4.
- Added `E0320` (`UNSUPPORTED_CLOSURE_ENVIRONMENT`) for concrete capture types with no
  native layout in `DataLayout` (for example structural function captures).
- `validate_closure_environments` rejects malformed generated programs: identity,
  instance, field, overlap/alignment/layout, storage, unresolved types, parent/child
  link and cycle, generic-instance, duplicate/missing/reordered step, operation,
  source and ownership-state violations. Unit tests also distinguish source
  diagnostics from internal descriptor invariant violations.
- Focused tests: 10 `sushi-closures` tests (2 unit + 8 integration) covering empty,
  Copy/Move, deterministic ID/layout, partial initialization, nested parent links and
  sources, generic concrete substitution, implementation-method symbols, Cleanup-aware
  Copy classification and malformed representation validation; 3 driver integration
  tests for frontend acceptance, rendered `E0320`, and closure lowering still being
  unavailable.
- No executable closure SIR operations, runtime environment allocation/free, closure
  ABI lowering, indirect invocation or environment drop glue were added. M19.4+ stays
  unimplemented.

### Verification and limits

- `cargo fmt --all -- --check` and
  `cargo clippy --workspace --all-targets --all-features -- -D warnings` pass.
- Non-driver workspace tests, M19 closure focused tests and driver closure tests pass.
  Native execution suites could not be rerun in this environment because LLVM 18
  `llc` is absent (`LLVM 18 llc was not found`); no native behavior was changed by
  M19.3, and native closure invocation remains intentionally unimplemented.
- Capture types with no `DataLayout` support are rejected with `E0320`. Escape-based
  stack/heap decisions, closure cleanup/drop glue, SIR closure operations and LLVM
  ABI lowering remain future work. Constant initializer closure scanning exists for
  forward compatibility, but the current type checker rejects closure-valued
  constants as non-constant expressions.

### Remaining implementation blockers

M19.4 must add typed SIR closure create/capture/move/invoke/drop operations and
malformed-SIR verification consuming the M19.3 environment representation. M19.5
needs LLVM closure ABI/value/indirect-call lowering plus stack/heap environment
storage and drop glue; M19.6 needs escape/lifetime analysis and partial/early-exit
destruction; M19.7 covers optimization and hardening. M19.3 does not mark closure
implementation complete.

### Next scope

Stop after M19.3. M19.4 should consume `ClosureEnvironmentProgram` and initialization
plans in typed SIR without native closure invocation or LLVM lowering.

---

## Milestone 19.4 — Typed SIR Closure Operations and Verification

**Status: COMPLETE (verified typed SIR and source-to-SIR lowering; native LLVM closure lowering deferred to M19.5).**

### What was implemented

- **Typed SIR closure representation (`sushi-ir/src/closure.rs`, `sushi-ir/src/lib.rs`).**
  `SirType` distinguishes `Value`, `FunctionValue`, `FunctionPointer`, `Closure`,
  `Environment`, and `ClosurePointer`. `Module` stores `closure_environments` and
  `closure_definitions`; `Function` stores `ClosureFunctionMetadata` with the hidden
  `environment_parameter`. Operations cover environment
  create/initialize/finish/read/move/drop, concrete closure
  construct/invoke/move/drop, closure stack-slot alloca/load/store/move-out/drop-place,
  and structural function-pointer/function-value conversion, invocation and drop.
- **Source-to-SIR closure lowering (`sushi-lower`, `sushi-driver`).**
  `sushi-driver` now calls `lower_module_with_closures` with `&frontend.closures`.
  `Lowerer` tracks per-scope `VariableId -> (ValueId, Type)` mappings (preventing
  shadowing collisions), `closure_slots`, `function_slots`, `captures`,
  `closure_environment`, and `pending_closures`:
  - closure expressions construct concrete environments in plan order (`Load` for
    `Copy`, `MoveOut` + drop-flag clearing + dead marking for `Move`, and
    `ClosureCaptureSource::EnclosingField` for nested closures), finish and construct
    concrete closures, and schedule closure body functions deterministically;
  - `remember` binds closure expressions to concrete `ClosureAlloca`/`ClosureStore`
    slots (dropped via `ClosureDropPlace`), and non-closure `Type::Function` locals to
    `function_slots` (dropped via `MoveOut` + `FunctionValueDrop`);
  - moving a closure out of a slot or using a bare closure expression in value
    position emits `FunctionValueFromClosure`;
  - closure bodies bind their hidden environment parameter, resolve captures via
    `ClosureEnvironmentReadField` (after checking shadowing locals), handle
    expression/block bodies including `Type::Nothing` and trapping fallthrough, and
    preserve enclosing symbols and generic substitutions for nested closures;
  - `ResolvedCall::FunctionValue` emits non-consuming `ClosureLoad` + `ClosureInvoke`
    for closure slots, `ClosureInvoke` + `ClosureDrop` for immediate closures, and
    `FunctionValueInvoke` (+ `FunctionValueDrop` for owned temporaries) for
    structural function values.
- **SIR verifier and ownership hardening (`sushi-ir/src/lib.rs`).**
  Verified metadata identity, layout/alignment/overlap/storage, nesting symmetry,
  initialization plan order/completeness/transitions, `Copy`/`Move` agreement, plan
  source agreement (rejecting `Value` source when the plan specifies
  `EnclosingField`), closure definition/environment matching, invocation
  arity/arguments/result (including extra arguments past signature arity), and CFG
  ownership transitions across `ENV_OPEN`/`ENV_FINISHED`/`ENV_MOVED`/`ENV_DROPPED`,
  `CLOSURE_BORROWED`, closure slots, and `FunctionValue` propagation through
  `Alloca`, `Reinitialize`/`Store`, `Load`, `MoveOut`, `Call`, `ClosureInvoke`,
  `FunctionValueInvoke`, `ClosureEnvironmentReadField`, and `VariantField`.
- **LLVM boundary preserved (`sushi-llvm/src/lib.rs`).**
  No LLVM closure struct/ABI/runtime lowering was added. Any module containing closure
  metadata or closure/function-value SIR is rejected with an explicit diagnostic:
  `unsupported closure lowering: LLVM emission does not implement ... (M19.4 stops at verified SIR)`.
- **Tests.**
  - `sushi-ir --test verifier`: **21 passed** (16 closure-focused tests covering
    valid simple/nested/owned-move modules plus malformed identity, environment,
    descriptor, layout, field index, field type, duplicate init, missing init,
    incomplete environment, Copy/Move mismatch, ownership transitions, double env
    move, wrong env construction, invocation arity/args/result, closure state, and
    nested closure reference violations).
  - `sushi-driver --test closures`: **5 passed** (frontend acceptance, rendered
    `E0320`, and source-to-SIR verification stopping at the LLVM boundary for simple,
    complex/nested/generic, move-capture, and immediate closures).
  - `sushi-driver --lib closure_sir_tests`: **3 passed** (direct inspection of real
    lowered Copy/Move/invoke/nested/generic SIR and mutation-based negative verifier
    tests on real lowered SIR).

### Verification and limits

- `cargo fmt --all -- --check`: passed.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed with
  no broad `allow` attributes (all previously unused closure scaffolding integrated).
- `cargo test --workspace --no-fail-fast`: **247 passed, 29 failed, 0 ignored**
  across 43 test binaries. All **29 failures** are environmental because LLVM 18 `llc`
  is not installed in this environment (`LLVM 18 \`llc\` was not found`); 0 non-`llc`
  test failures occurred.
- At the M19.4 checkpoint, native closure execution, LLVM closure struct/ABI
  lowering, runtime environment allocation/free, indirect native invocation, and
  environment drop glue remained unimplemented. M19.5 has since added partial
  LLVM emission; see the current M19 status above for its verification limits.

### Next scope

The next work is to complete M19.5 verification and destruction guarantees before
starting M19.6, as detailed in `docs/roadmap/m19-closures.md`.

---

## Milestone 19.5 — Native LLVM Closure Lowering

**Status: supported scope COMPLETE and natively verified.** LLVM-text emission,
static cleanup validation, and native execution under the LLVM 18.1.3 toolchain all
pass for the supported local/non-escaping, by-value capture subset.

### Defects found and fixed in the M19.5 audit (`sushi-llvm`)

- A closure drop is emitted once per CFG exit path; its function-scoped SSA temps
  were named only by value id, so two exit blocks defining the same drop produced
  `multiple definition of local value` under `llc`. Fixed with a per-emission-site
  monotonic counter (`Emitter::next_drop_site`) folded into every drop-site temp.
- `ClosureConstruct`, `ClosureInvoke`, and `FunctionValueFromPointer` all derived
  the code-pointer temp as `%v{n}_code`; invoking a just-constructed closure
  redefined it and collided. Fixed with distinct suffixes (`_cc_code`,
  `_ci_code`/`_ci_env`, `_fvp_code`).
- Both are covered by the driver early-return/branch native test and the
  `sushi-llvm` native synthetic tests.

### Implemented and natively tested

- Concrete typed environment structs and canonical x86-64 System V layout checks;
  stack storage for `Deferred`/`Stack` and heap allocation for explicit `Heap`.
- Hidden environment parameters, `{ ptr, ptr }` closure values, indirect invocation,
  function-pointer/function-value conversion, and preservation of direct named calls.
- Per-cleanable-field cleanup glue. Direct environment drops, closure-value drops,
  closure-slot drops, and closure-backed function-value drops call fields in reverse
  order; heap storage is freed after field cleanup.
- SIR verifier rejection of incomplete initialization, duplicate field init/drop,
  and operations after a capture field is moved. Source lowering clears source drop
  state on Move and cleanup is emitted on tested normal, branch, and early-return
  exits.
- Zero-sized capture SSA/storage handling and destructor emission are covered by
  SIR/LLVM IR tests; `zeroinitializer` is only a storage representation and does not
  suppress field initialization state or drop glue. Source construction evaluates
  `nothing`-typed fields without inventing storage, and a driver regression verifies
  owned zero-sized capture cleanup.
- LLVM 18 detection now checks the tool's reported major version rather than trusting
  its path/name.

### Explicit limitations and native evidence

- Captured-field Move-out requiring cleanup, nested owned Move captures, closure-slot
  captures, and escaping function-typed returns/parameters remain explicitly
  rejected (compile-time diagnostics), not defects.
- The verifier disallows finishing/dropping incomplete environments; no runtime
  partial-init flags or recoverable partial cleanup path are implemented. Allocation
  failure aborts, and current source lowering finishes all fields before closure
  construction.
- Environment/lifetime escape proof is deferred to M19.6; optimization and hardening
  are deferred to M19.7. A conditional/branch *moved* closure currently surfaces an
  internal SIR verifier error rather than a clean source diagnostic; it is outside
  the supported set and deferred with M19.6 CFG data-flow work.
- **Native execution is verified.** The environment now has the LLVM 18.1.3
  standalone tools (`llc-18`, `opt-18`) in addition to `libLLVM-18.so`, the Sushi
  runtime archive, and GCC 13.3 `cc`. The native closure tests build and run the
  emitted executables and assert runtime output:
  - driver `owned_capture_cleanup_runs_natively_in_reverse_order_exactly_once` → `19 10 9`;
  - driver `early_return_and_normal_closure_cleanup_run_natively_once_per_path` → `closure / clean closure / closure / after / clean closure`;
  - driver `nested_owned_structure_capture_cleanup_runs_natively` → `3 / clean nested`;
  - driver `copy_closure_runs_natively_when_llc18_is_available` → `7 9`;
  - `sushi-llvm` `synthetic_multiple_owned_cleanup_runs_natively_in_reverse_order` → `3 2 1` and `synthetic_zero_sized_capture_destructor_runs_natively_once` → destructor once.
- Verification: `cargo fmt --all -- --check` and affected-crate Clippy with
  `-D warnings` pass. Focused environment, SIR-verifier, driver/lowerer-integration,
  and LLVM IR tests pass, and the native closure tests pass under `--ignored`.
  `cargo test --workspace --no-fail-fast` now fails only 2 map tests in
  `sushi-driver/tests/native.rs` with `duplicate or invalid TextDrop of value %vN`
  at SIR verification — an effect of the uncommitted M20 text-runtime work already in
  the tree, not a closure, LLVM, or environment issue, and outside the M19.5 scope.

### Verdict

M19.5's supported non-escaping, by-value capture subset is **COMPLETE and natively
verified**: LLVM emission, static cleanup ordering, and runtime exactly-once,
reverse-order destructor execution are all confirmed under the LLVM 18.1.3
toolchain. Unsupported cases are safely rejected and deferred items belong to
M19.6/M19.7. M19.6 has not started.

---

## Cross-milestone requirements

- Memory model: no tracing GC; boxes are unique heap owners; deterministic
  destruction maintained.
- Diagnostics, docs and changelog updated for implemented work.
- Benchmarks: see `benchmarks/README.md` and `benchmarks/results/`; Milestone 17
  added `benchmarks/run_generic_benchmarks.py` with recorded generic/concrete/
  Rust timings, executable sizes, allocation and IR evidence.

---

## Milestone 20 — Length-Aware Native Text

**Status: PARTIAL.** The representation and ownership path is implemented and
focused runtime/SIR/driver LLVM-text tests pass. Native execution with LLVM 18 and
full workspace validation are not yet verified.

### Implemented

- Runtime Text now uses an 8-byte tagged-length header and exact UTF-8 payload,
  with immortal literal tagging, embedded-NUL support, validation, deep clone/drop,
  length-aware comparison/hash/display, and checked concatenation lengths.
- SIR has explicit `TextClone`/`TextDrop`, rejects generic Text `Copy` and
  Text-to-Text `Convert`, and verifies duplicate drops and cloning from a moved or
  destroyed SSA Text value.
- Lowering tracks Text expression temporaries, routes cleanup through concrete
  Text drop glue, and deep-clones Text in List/Map callbacks and the built-in
  `Problem` clone. Prelude `Problem` layout is now available to native lowering.
- Unsafe C-ABI pointer/callback entry points carry safety contracts. Focused tests
  cover embedded NUL IR, clone/drop, collection callbacks, Problem clone, closure
  capture cleanup, temporary cleanup, and early-return/branch cleanup. An ignored
  native executable test is present but is not evidence of a successful run.

### Limitations and validation

- Native `llc`, `opt`, `llvm-config`, and `clang` are unavailable. Only
  LLVM 18.1.3 shared libraries are installed, so no LLVM 18 executable has been
  built or run.
- The SIR verifier's Text-specific use-after-destruction checking is limited to
  `TextClone` sources and repeated `TextDrop`; it is not general validation of all
  arbitrary SIR Text operands.
- Unsupported non-Copy deep collection clones and broader foreign Text interop
  remain rejected/out of scope. No M21 or M19.6 work is included.
- `cargo fmt --all -- --check`: passed.
- Strict affected-crate Clippy (`cargo clippy -p sushi-runtime -p sushi-ir -p
  sushi-opt -p sushi-lower -p sushi-llvm -p sushi-driver --all-targets -- -D
  warnings`): passed.
- Focused tests: runtime **10 passed**; SIR ownership/verifier **30 passed**;
  lowerer compiled with **0 unit tests**; LLVM **11 passed, 2 ignored**; driver
  closure/Text **17 passed, 5 ignored**; driver closure-SIR unit tests **4 passed**.
- `cargo test --workspace --no-fail-fast`: **279 passed, 29 failed, 7 ignored**.
  All 29 failures are in five native-execution test targets and fail because
  LLVM 18 `llc` is absent; no other workspace test failed.
- LLVM 18.1.3 is installed as a shared library; `cc` is GCC 13.3.0. `llc`,
  `opt`, `llvm-config`, and `clang` are unavailable. The ignored Text native
  test was not run; no native Text executable result is claimed.

### Verdict

M20 remains **PARTIAL** until all required tests pass and a generated LLVM 18
executable demonstrates the Text behavior. LLVM IR assertions alone do not prove
native correctness.
