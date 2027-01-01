# Changelog

All notable changes to the Sushi language project are recorded here. The project
follows a milestone-based pre-1.0 process; the language version is `0.1-draft` until the
Phase 1 specification is ratified.

## [Unreleased] — Length-aware native Text (Milestone 20, partial)

### Added

- Replaced C-string Text handling with an opaque pointer to an 8-byte tagged-length
  header and UTF-8 payload. Static LLVM literals are immortal; dynamic Text is
  uniquely owned and has no NUL terminator.
- Added length-aware runtime construction, validation, clone/drop, byte length,
  comparison, hashing, concatenation and display; added SIR `TextClone`/`TextDrop`
  with Text-aware lowerer cleanup and collection clone/drop callbacks.
- Added deep cloning for the built-in `Problem` value, whose message is Text, and
  focused runtime, verifier and driver LLVM-text tests for embedded NUL, clone/drop,
  collections, temporaries, closure captures and early-return cleanup.
- Documented the Text ABI and ownership contract in the specification and compiler
  architecture.

### Limitations

- No native Text executable has been verified and M20 remains partial until its
  required native test and complete validation gates pass.
- Formatting and strict affected-crate Clippy pass. Focused runtime, SIR, LLVM IR,
  lowerer compilation and driver tests pass. The LLVM 18.1.3 standalone tools
  (`llc-18`/`opt-18`) were subsequently installed, so the earlier
  environment-blocked native failures no longer apply. The workspace now reports
  only **2** failures, both in `sushi-driver/tests/native.rs` map tests failing at
  SIR verification with `duplicate or invalid TextDrop of value %vN` — an M20
  text-runtime defect (not a missing-`llc` or closure issue).
- Deep clones of unsupported non-Copy collection element/key/value types and
  explicit foreign C-string interop remain outside this implementation.

## [Unreleased] — Native LLVM closure lowering, natively verified (Milestone 19.5)

### Added

- **LLVM closure environments and ABI (`sushi-llvm`).**
  Emits concrete typed environment structures, canonical `DataLayout`/offset
  validation, stack or heap allocation, hidden environment parameters for closure
  bodies, `{ ptr code, ptr environment }` closure values, indirect closure calls,
  closure/function-value payload lowering, ordinary function-pointer payloads,
  and environment/closure slot LLVM lowering.
- **Native-supported subset.**
  Basic no-capture, Copy-capture, Move-capture, immediate, local, nested and
  generic closure SIR can lower to LLVM. Escaping function-typed returns,
  function-typed parameters, structural captures and unsupported lifetime cases
  produce explicit compiler diagnostics instead of dangling stack environments.
- **Tests.**
  Closure driver tests assert native LLVM emission for Copy/Move captures and
  explicit rejection of escaping function-typed closure lifetimes. Focused SIR and
  LLVM tests cover complete initialization, invalid/double drops, zero-sized capture
  initialization/effects and cleanup, reverse field order, all four environment
  destruction paths, and deallocation after field cleanup. Native execution tests
  now build and run the emitted executables under `llc-18` and assert runtime
  output (reverse-order `19 10 9`, branch/early-return cleanup, nested `3 / clean
  nested`, copy `7 9`, zero-sized destructor once).

### Fixed (found in the M19.5 audit)

- **Closure drop temp-naming (`sushi-llvm`).** A closure drop is emitted once per
  CFG exit path; its function-scoped SSA temps were named only by value id, so two
  exit blocks defining the same drop produced `multiple definition of local
  value` under `llc`. Fixed with a per-emission-site monotonic counter
  (`Emitter::next_drop_site`) folded into every drop-site temp.
- **Code-pointer temp collision (`sushi-llvm`).** `ClosureConstruct`,
  `ClosureInvoke`, and `FunctionValueFromPointer` all derived the code temp as
  `%v{n}_code`; invoking a just-constructed closure redefined it and collided.
  Fixed with distinct suffixes (`_cc_code`, `_ci_code`/`_ci_env`, `_fvp_code`).

### Native execution (verified)

- The environment now has the LLVM 18.1.3 standalone tools (`llc-18`, `opt-18`)
  in addition to the shared library, the Sushi runtime archive, and `cc`. The
  driver `build_file` path and `sushi-llvm` native helpers locate `llc` at
  `/usr/lib/llvm-18/bin/llc`, link with `cc`, and run the executables.

### Known limits

- Heap/stack lifetime safety for returned and stored closures is deferred; M19.6
  must add definite escape analysis.
- Structural function captures remain rejected by `E0320`; concrete closure slots
  cannot currently be captured into another environment.
- Per-cleanable-field helpers emit cleanup in reverse environment-field order.
  The SIR verifier requires all fields initialized before finish/drop and rejects
  duplicate drops and operations on moved fields. There are no runtime per-field
  flags or recoverable partial-initialization cleanup; unsupported owned-value
  moves requiring cleanup and nested Move captures remain rejected.
- A conditional/branch *moved* closure surfaces an internal SIR verifier error
  rather than a clean source diagnostic; it is outside the supported set and
  deferred with M19.6 CFG data-flow work.
- `llvm-config`/`clang` remain unavailable and are not required by the test
  pipeline (which invokes `llc`/`opt` directly and links with `cc`).

## [Unreleased] — Typed SIR closure operations, lowering and verification (Milestone 19.4)

### Added

- **Typed SIR closure representation and metadata (`sushi-ir`).**
  Added `SirType` distinctions (`Value`, `FunctionValue`, `FunctionPointer`,
  `Closure`, `Environment`, `ClosurePointer`), module-level `closure_environments`
  and `closure_definitions`, `ClosureFunctionMetadata` for closure bodies, and
  typed SIR instructions for environment create/initialize/finish/read/move/drop,
  closure construct/invoke/move/drop, closure stack slots, and structural
  function-pointer/function-value operations.
- **Source-to-SIR closure lowering (`sushi-lower`, `sushi-driver`).**
  Wired `sushi-driver` to `lower_module_with_closures(&frontend.closures)` and
  completed closure lowering using M19.2/M19.3 metadata: exact `VariableId` tracking
  for captures, deterministic closure body scheduling, `Copy`/`Move` environment
  initialization (including `ClosureCaptureSource::EnclosingField` for nested
  closures), `ClosureEnvironmentReadField` capture reads respecting local shadowing,
  concrete `ClosureAlloca`/`ClosureStore`/`ClosureDropPlace` slots,
  `FunctionValueFromClosure` erasure, `function_slots` cleanup via `MoveOut` +
  `FunctionValueDrop`, and `ResolvedCall::FunctionValue` invocation across closure
  slots, immediate closures, and structural function values.
- **Verifier and ownership hardening (`sushi-ir`).**
  Verified closure metadata identity, layout, storage, nesting symmetry,
  initialization plans, `Copy`/`Move` agreement, plan source agreement (including
  rejecting `Value` sources when plans require `EnclosingField`), invocation
  signatures (including extra arguments), and CFG ownership states including
  `FunctionValue` tracking across slots, calls, invokes, capture reads, and variant
  extractions.
- **Explicit M19.5 LLVM boundary (`sushi-llvm`).**
  Preserved the explicit unsupported-closure diagnostic rejecting closure metadata
  and closure/function-value SIR during LLVM emission.
- **Tests.**
  Added 16 closure verifier tests in `sushi-ir/tests/verifier.rs` (21 total),
  updated and expanded `sushi-driver/tests/closures.rs` (5 tests), and added 3
  `closure_sir_tests` unit tests in `sushi-driver/src/lib.rs` inspecting real
  lowered SIR and testing mutated real lowered SIR against the verifier.
- **Docs.**
  Synchronized `docs/design/m19-closures-architecture.md`,
  `docs/roadmap/m19-closures.md`, `architecture/compiler-architecture.md`,
  `architecture/repository-architecture.md`, and
  `architecture/master-implementation-status.md`.

### Known limits

- M19.4 stops at verified typed SIR; native LLVM closure struct/ABI lowering,
  runtime environment allocation/deallocation, indirect closure invocation, and
  environment drop glue are deferred to M19.5+.
- Concrete closure slots cannot be captured into another closure environment or
  reassigned to a different closure definition (explicit lowering diagnostics).
- In this environment LLVM 18 `llc` is unavailable, so 29 native execution tests in
  `sushi-driver` fail with `LLVM 18 \`llc\` was not found` (247 passed, 0 non-`llc`
  failures).

## [Unreleased] — Closure environment generation (Milestone 19.3)

### Added

- **Closure environment metadata and initialization plans (`sushi-closures`).**
  New crate between ownership analysis and lowering generates deterministic,
  concrete, typed closure environment representations and initialization plans
  from M19.2 capture metadata and monomorphized descriptors. Each
  `ClosureEnvironment` records closure/enclosing identity, ordered concrete
  fields with ownership and capture spans, capture-to-field mapping, generic
  instance identity, nested parent/child links, canonical `DataLayout`
  size/alignment/field offsets and deferred storage policy. Empty environments
  produce zero-size/no-storage descriptors; non-empty environments are deferred
  to later storage selection.
- **Deterministic initialization planning.** Plans order `Copy`/`Move` capture
  transfers with explicit source identities (`Binding` or enclosing field),
  source/destination ownership transitions and `PrefixOnly` partial
  initialization queries. Source diagnostics (including unresolved capture
  types and M19.2 view captures) are separated from internal compiler invariant
  errors.
- **Shared canonical Copy classification.** `sushi_types::is_copy_type` now
  provides structural Copy/move classification for the type checker, ownership
  checker/CFG, monomorphization and closure generation, including Cleanup-aware
  classification and conservative recursive rejection.
- **Pipeline integration and validation.** `sushi-mono` concretizes closure
  descriptors for functions, implementation methods and constant initializers;
  `sushi-ownership` records capture facts using the existing CFG/checker (no
  second ownership engine); `sushi-driver` generates and validates closure
  environments after ownership checking and before lowering, retains the
  program for M19.4, and renders source diagnostics separately from internal
  invariant failures. Malformed programs (identity, layout/overlap, storage,
  nesting/cycles, generic instances, duplicate/missing/reordered steps,
  operations, sources and ownership states) are rejected.
- **New diagnostic `E0320` (`UNSUPPORTED_CLOSURE_ENVIRONMENT`)** for concrete
  capture types with no native `DataLayout` representation.
- **Tests.** 10 `sushi-closures` tests and 3 `sushi-driver` closure tests cover
  empty/copy/move environments, deterministic IDs/layouts, partial
  initialization, nested links and local bindings, generic substitution,
  implementation-method symbols, Cleanup-aware Copy, malformed descriptors and
  programs, source-versus-internal error separation, rendered `E0320`, and the
  unchanged closure lowering boundary.
- **Docs.** Updated `docs/design/m19-closures-architecture.md` with the M19.3
  prerequisite audit, representation, initialization, integration and
  validation contract; updated `docs/roadmap/m19-closures.md`,
  `architecture/master-implementation-status.md`,
  `architecture/compiler-architecture.md` and
  `architecture/repository-architecture.md`.

### Known limits

- No executable closure SIR operations, runtime environment allocation/free,
  closure LLVM ABI lowering, indirect invocation, escape analysis or
  environment drop glue were added. Native closure lowering remains
  unimplemented until M19.4+.
- Constant initializer closure scanning exists for forward compatibility, but
  the current type checker rejects closure-valued constants as non-constant.
- Native execution suites could not be rerun where LLVM 18 `llc` is unavailable;
  M19.3 adds metadata only and does not change native code generation.

## [Unreleased] — Native collections completion (Milestone 18.7)

### Added

- Added List initial-capacity construction (`new_list()` and `new_list(n)`) and
  `capacity()`, backed by typed SIR operations, verifier checks, LLVM calls and the
  shared aligned runtime allocator. Clear/removal retain allocated capacity.
- Added moving Map iteration through existing typed slot-take operations. Yielded
  entries are tombstoned before continuing; normal and early exits deterministically
  drop yielded bindings and remaining occupied entries.
- Fixed collection borrow retention for stored `option of borrowed T` results and
  added List/Map structural-mutation rejection tests.
- Added Map collision-chain delete/reinsert/resize/replacement/take tests and native
  Map break/return cleanup tests covering tombstones, Box values and nested Lists.
- Added List moving-iteration cleanup tests, runtime Map drop-callback counters,
  non-Copy Map rehash/replacement/removal cleanup coverage, malformed SIR collection
  verifier tests, and borrowed collection helper-return checks.
- Added optimized List, Map, nested-collection and constant-hash collision benchmark
  workloads including collision-heavy lookups, with exact-output checks, separate
  compilation/execution timings, five
  samples after warmup, executable size, peak RSS and environment/IR observations.
  Allocation counts are not measured.

### Known limits

- Borrowed collection results remain live through local scope exit; safe mutation
  after last use can be conservatively rejected. No CFG liveness-based borrow release
  was added.
- Allocation failure follows the existing runtime abort policy. Collection benchmark
  coverage is representative rather than exhaustive.
- M18 is complete for the documented native subset. Last-use borrow release remains
  a precision improvement, and allocation failure keeps the existing abort policy.

## [Unreleased] — Generic monomorphization (Milestone 17)

### Added

- **Dedicated monomorphization phase (`sushi-mono`).** New crate between type
  checking and SIR lowering. `monomorphize(module, interface, catalog, typed)`
  discovers concrete instances of generic functions from non-generic roots,
  substitutes enclosing instance environments, caches/deduplicates by symbol, and
  returns a deterministically sorted `MonoProgram`. Generic structures/choices keep
  parameterised layout templates while every concrete `Type::Named` instantiation is
  validated. `sushi-lower::lower_module` now consumes `MonoProgram`; the old
  demand worklist and lossy symbol helpers were removed.
- **Concrete-only SIR/LLVM path.** `sushi-mono` rejects unresolved `Type::Parameter`,
  `SelfType`, inference `Variable` and `Error` in concrete arguments/signatures and
  validates contract bounds/arity with `implemented_contract`. Wrong arity,
  malformed types or missing local generic bodies report `E0318`
  (`INVALID_INSTANTIATION`); expanding generic recursion beyond depth 64 or 4096
  distinct instances reports `E0319` (`EXPANDING_INSTANTIATION`) with a bounded
  instantiation chain. `sushi-ir::verify_module` rejects unresolved types in
  functions/instructions/values while allowing declared template parameters only in
  layout templates. No LLVM workaround or placeholder substitution exists.
- **Collision-free deterministic symbols.** Generic instances use
  `__sushi_mono__` length/tag-prefixed hexadecimal structural symbols; LLVM
  `mangle_symbol` now emits injective `__s`-prefixed byte encodings (`_` → `__`,
  other bytes → `_hh`). Repeated compilation produces identical LLVM IR.
- **Per-instance ownership checking.** `sushi-ownership` skips generic templates in
  the normal walk and checks each concrete instance through
  `check_ownership_instance`, substituting concrete types into a synthetic module,
  interface and typed tables. Call handling substitutes resolved `type_arguments`;
  concrete Copy vs non-Copy move/borrow behavior is enforced.
- **Native generic support and expected-type inference.** Generic functions,
  structures, choices, nested/multiple type arguments, recursive generic functions,
  user/built-in contract bounds, boxed generic payloads, cleanup and concrete
  recursive generic choices (`Tree of T`) compile and run natively. Payload-free
  generic choice values such as `Tree.leaf` infer type arguments from the expected
  type and otherwise report `E0306`. Imported generic bodies are rejected with
  `E0318` instead of emitting unresolved calls.
- **Tests and verification.** 21 new tests: 7 `sushi-mono` monomorphization tests,
  9 `sushi-driver` generic native/diagnostic tests, 2 generic ownership-instance
  tests, 2 SIR concrete-type verifier tests and 1 LLVM mangling test, bringing the
  workspace suite to **227 tests**. `cargo fmt --all -- --check`, clippy with
  `-D warnings` and `cargo test --workspace` pass.
- **Generic benchmarks.** New `benchmarks/run_generic_benchmarks.py` compares generic
  Sushi, handwritten concrete Sushi and generic Rust on `generic_ops` and
  `generic_tree` with exact-output checks, min/median over 5 runs, executable sizes,
  RSS, allocation-like call checks and IR observations under
  `benchmarks/results/generic_*`. Recorded mins: `generic_ops` 6.420 / 6.368 /
  1.680 ms and `generic_tree` 944.756 / 763.203 / 644.475 ms (generic / concrete /
  Rust); no zero-cost claim is made.
- **Docs.** New `architecture/monomorphization.md`; updated
  `architecture/master-implementation-status.md`, `architecture/roadmap.md`,
  `architecture/algebraic-types.md`, `architecture/compiler-architecture.md`,
  `architecture/repository-architecture.md`, `specification/type-system.md`,
  READMEs, `benchmarks/README.md` and this changelog.

### Known limits

- No explicit call-site generic argument syntax; instantiation is inferred and
  payload-free generic choices need an expected type.
- Imported generic bodies require cross-module instance generation (rejected
  natively with `E0318`); generic methods/user impls and trait objects remain out of
  v0.1 scope.
- Generic templates are ownership-checked per demanded concrete instance; code size
  grows with instances up to the bounded cap.
- Native collections (`list`/`map`) and closures remain Milestones 18–19.

## [Unreleased] — Typed shared-payload choice representation (Milestone 16)

### Added

- **Typed shared payload storage.** The enum's shared storage field is now the
  largest variant's payload struct type instead of a byte array; active variants
  store/extract through a `bitcast` to their own payload struct. Scratch slots are
  zero-initialized before construction, eliminating uninitialized payload reads.
- **Canonical storage choice.** `DataLayout::largest_payload_fields` is the single
  source of the storage-type choice; sizes/offsets/alignment are unchanged.
- **Measured improvement.** SROA scalarizes per typed field, restoring most of the
  shared-layout regression: `option` 120→66 ms, `variant` 153→51 ms, `nested`
  290→98 ms, `large_choice` 136→26 ms, `recursive` 3414→1703 ms; `errors` is now
  faster than Rust in the recorded run. `box_alloc` remains allocator/glue-bound.
- **Tests/docs.** 206 tests pass; benchmarks/results, README, algebraic-types.md,
  master implementation status updated.

## [Unreleased] — Heap provenance soundness hardening (Milestone 15)

### Added

- **Path-sensitive memory-slot model in `sushi_ir::box_liveness`.** The data flow
  now carries slot may-sets and per-value provenance in a `Frame`; slot writes
  replace contents on the current path, slot reads consume the current may-set,
  and branch/loop joins merge slot contents. Reinitialization/reallocation after a
  free is accepted while stale aliases of earlier instances stay rejected; a
  branch-merged slot (may hold A or B) invalidates both on free.
- **Borrowed-parameter body check.** A callee that frees a `borrowed`/`changing`
  box-view parameter is rejected; owned box parameters may be consumed. External
  functions remain conservative.
- **Tests.** 4 new SIR tests (distinct reinit identities, branch-merged slot
  invalidation, borrowed param freed rejected, owned param freed valid) bring the
  workspace suite to **206 tests**. Full master status in
  `architecture/master-implementation-status.md`.
- **Docs.** ownership-analysis/algebraic-types/spec/README/roadmap/changelog
  updated. Performance unchanged (compile-time-only analysis).

## [Unreleased] — Heap provenance, alias tracking and interprocedural ownership contracts

### Added — milestone 14

- **Stable allocation identities.** `sushi_ir::box_liveness` now keys box states by
  explicit allocation identities (fresh per `AllocBox`, distinct from SSA
  `ValueId`s), stable across copies/slot loads/derivations, transferred on moves,
  invalidated by `FreeBox`, and recreated on slot reinitialization.
- **Provenance domain and memory-slot analysis.** Each box value carries a set of
  allocation identities; box slots record a may-set so branch/loop joins merge slot
  contents conservatively. Unknown provenance is an explicit fresh per-value tag.
  Aliases through `Copy`, slot `Load`/`Store`/`MoveOut`, `MakeVariant`,
  `VariantField` and nested box derefs are connected when provable.
- **Interprocedural ownership contracts.** Function summaries derived from
  signatures classify owned box parameters (consumed), borrowed box views (caller
  keeps ownership) and box results (returned-owned). Calls to functions without a
  verified summary are conservative: the allocation may be freed or retained, so
  later uses are rejected as possibly invalid.
- **Verifier rules.** Rejects use-after-free through any tracked alias, double-free
  through different aliases, returning/passing freed allocations, invalid
  ownership transfer at call boundaries, and unsafe branch joins with allocation
  states. Preserves valid compiler-generated conditional drop glue.
- **Tests.** Six new SIR provenance/contract tests (memory-slot alias,
  reinitialization identities, owned call consumption valid+invalid, conservative
  external calls, returned owned boxes) bring the workspace suite to **202 tests**;
  fmt/clippy clean.
- **Docs.** `architecture/ownership-analysis.md`, `architecture/algebraic-types.md`
  and `specification/ownership.md` document allocation identity, the provenance
  set domain, memory-slot joins, ownership summaries and remaining conservative
  limitations; roadmap/changelog/READMEs updated.

## [Unreleased] — Target-aware data layout and path-sensitive box verification

### Added — milestone 13

- **Canonical `DataLayout`.** `sushi_ir::DataLayout` is now the single source of
  type sizes, alignments, struct field offsets, shared-payload enum storage and
  zero-sized types (x86-64 SysV). `sushi-llvm` size/enum helpers are thin wrappers
  over it; unit tests pin primitive/struct/enum/zero-size layouts. The emitted LLVM
  module pins the target `datalayout`/`triple`, and the driver rejects unsupported
  targets (`SUSHI_TARGET`) instead of silently using x86-64 rules.
- **Path-sensitive box liveness.** The old sequential freed-value check is replaced
  by a forward CFG data-flow fixpoint in `sushi_ir::box_liveness`. It tracks
  per-origin states (Uninit/Live/Freed/Moved/MaybeFreed), transfer functions for
  AllocBox/FreeBox/MoveOut/Load/Call/Store/Return/VariantField/Copy, pointer
  provenance through copies, and conservative joins over branches and loops that
  converge without an iteration limit. Diagnostics identify the invalid operation,
  the originating allocation, and definite vs potentially-invalid lifetimes.
- **Verifier tests.** New SIR tests cover free-on-both-branches followed by use,
  free-on-one-branch followed by use (potentially invalid), loops that reach a free
  again, copy aliases used after the original is freed, nested boxes, and early
  returns after allocation. An optimizer regression test confirms `AllocBox`/
  `FreeBox` survive DCE with valid before/after verification.
- **Docs.** `architecture/algebraic-types.md` and `architecture/ownership-analysis.md`
  document the canonical layout, the box-liveness lattice/transfer functions, the
  provenance model and remaining conservative limitations; spec, roadmap, READMEs
  and this changelog updated. Workspace suite is **196 tests**; fmt/clippy clean.

## [Unreleased] — Shared-payload layout, boxes and recursive choices

### Added — milestones 11–12

- **Shared-payload algebraic layout.** Algebraic values lower to
  `{ i64, [N x i8] }` (or `{ i32, [N x i8] }` when no payload needs >4-byte
  alignment, and `{ i64 }`/`{ i32 }` when every variant is zero-sized). The
  discriminant is `i32`, widened to `i64` to keep shared storage 8-byte aligned;
  payload storage is the maximum over variants of the (padded) payload size;
  `nothing` payload fields are zero-sized and omitted from payload structs, field
  lists and extraction indices. Construction/extraction use entry-block scratch
  slots (hoisted allocas), so loop stack stays constant.
- **Zero-sized values.** `option of nothing`, `result of nothing or E`/`result of
  T or nothing`, empty choice variants and `nothing` returns are native. `MakeVariant`
  skips `nothing` fields; pattern bindings and attempt bindings of `nothing` type are
  zero-sized placeholders; `give back nothing` lowers to a void return.
- **Boxes.** `box(e)`/`unbox(b)` with unique heap ownership, moving boxes, `unbox`
  transfer, auto-deref box→`borrowed T` call arguments, nested boxes, boxes of
  structures/choices, exactly-once recursive destruction, and early-return/error
  propagation cleanup. SIR adds `AllocBox`/`FreeBox`; the verifier rejects
  double-frees, loads/calls through freed boxes, `FreeBox` of non-boxes and boxes of
  views. Allocation uses `sushi_alloc_box` (aligned, header-tagged layout) and
  `sushi_free_box`; allocation failure prints
  `runtime error: allocation failure (out of memory)` and aborts — it never returns
  null and never fabricates success.
- **Recursive choice types.** Recursion through `box of T` is accepted and native;
  direct value recursion is rejected with `E0315`. Recursive types are destroyed by
  generated drop-glue functions (finite code generation; runtime destruction depth =
  value depth), and recursive borrowing (`total(low)` through a box) auto-derefs.
- **Native tests and verifier tests.** `boxes_native.rs` (6 tests: box ownership,
  recursive tree destruction/borrow, early-return/error cleanup, zero-sized
  payloads, shared-layout IR, invalid recursive layout rejection) and 4 SIR
  box-verifier tests bring the workspace suite to **185 tests**; fmt/clippy/workspace
  green.
- **Benchmarks.** 4 new benchmarks (`large_choice`, `small_choice`, `box_alloc`,
  `recursive`) plus the previous 7, with RSS measurement, allocation-call checks and
  generated IR/assembly. Shared layout reduces footprint (inline, no per-variant sum)
  but measurably slows tight construction/match loops (~2–7× vs the previous layout
  on this host); results and the regression are recorded in `benchmarks/README.md`
  with no zero-cost claim.
- **Docs.** `architecture/algebraic-types.md` documents the shared-payload layout,
  alignment, zero-size rules, drop glue, box/allocation contract and verifier rules;
  `architecture/ownership-analysis.md` adds box ownership; benchmark/spec/roadmap/
  risk docs updated.

## [Unreleased] — Algebraic types, pattern matching and error handling

### Added — algebraic-types milestone (Phases 1–10)

- **Types and construction:** user-defined `choice` types (multiple variants, payloads,
  zero-field cases, nesting, generic type-argument substitution), built-in
  `option of T` (`some`/`none`) and `result of T or E` (`success`/`failure`), and
  prelude `option_or`/`result_or` with ownership-correct fallback destruction. No null
  sentinel and no heap/GC representation for ordinary algebraic values.
- **Pattern matching:** nested `some`/`none`/`success`/`failure`/choice/literal
  patterns, binding patterns, wildcard/catch-all `otherwise`, usefulness-based
  exhaustiveness (`E0307`) and unreachable diagnostics (`E0308`), including recursive
  choice termination. Adds read-only `guarded by` case guards with fallthrough and
  correct moving-scrutinee preservation; `guarded` is reserved and spec/lexer keyword
  sync, parser tests, golden AST snapshots and round-trip printer were updated.
- **Error propagation:** `attempt` lowered to explicit tag branches/payload extraction,
  owned failure handlers, success binding ownership/definite-initialization flow
  (`E0401`), early `give back failure(...)` cleanup, and explicit-only error
  conversion.
- **Ownership and destruction:** ownership-aware pattern bindings (borrowed views in
  non-moving inspect, owned bindings in moving inspect), hidden owning temporary for
  moving/temporary inspect so `otherwise` and early exits clean active payloads,
  delayed drop-flag activation for failed guards, dynamic active-variant destruction
  for nested choices/options/results/structs, exactly-once cleanup on early returns,
  and CFG scope-borrow tracking so early returns end inspect borrows before dropping
  the borrowed source.
- **SIR and verifier:** `Module.enums`/`EnumLayout`, `variants_for_type`,
  `MakeVariant`, `VariantTag`, `VariantField` with structural tag/index/type/count
  verifier rules; driver verifies SIR before and after optimization; DCE preserves
  variant instructions.
- **LLVM lowering:** tagged literal structs `{ i32, {payload0}, {payload1}, ... }`,
  payload structs/`{}` for empty variants, natural LLVM alignment, `insertvalue`/
  `extractvalue` construction/discrimination/extraction, no allocator calls for
  ordinary Option/Result/choice operations. Hoisted all local `alloca` slots to the
  function entry block, fixing stack growth/segfaults for locals declared inside
  long-running loops (found by benchmarks and covered by a native regression test).
- **Tests and docs:** `architecture/algebraic-types.md` formal semantics/layout/guard/
  ownership/SIR rules; updated ownership/spec docs; 8 new algebraic native/diagnostic
  driver tests (exact stdout + E0302/E0303/E0307/E0308/E0311/E0400/E0404 coverage), 4
  SIR variant-verifier tests and 1 guarded-exhaustiveness type test bring the
  workspace suite to **175 tests**; `cargo fmt --check`, clippy `-D warnings` and all
  workspace tests pass. All 36 example files still pass syntax/type/ownership checks.
- **Benchmarks:** reproducible Sushi-vs-Rust suite under `benchmarks/` (option, result,
  variant, pattern, errors, destructors, nested) with `run_benchmarks.py`, environment
  record, raw timings, allocation-call checks and generated IR/assembly. Exact outputs
  match Rust; optimized IR has no allocation-like calls; measured performance is mixed
  (Sushi slower on option/pattern/nested, comparable on variant/errors/destructors), so
  no zero-cost claim is made.
- **Known limits:** native lowering still reports clear errors for `nothing` payload
  values, `box`/`unbox` patterns and recursive-choice values, collections, closures,
  and imported/standard-library functions/choices; guards are read-only and excluded
  from exhaustiveness coverage; temporary cleanup is implemented for algebraic inspect
  scrutinees/fallbacks, not arbitrary heap expressions; LLVM layout stores variant
  payloads side-by-side instead of a maximized union/niche layout.

## [Unreleased] — Phase 2: Compiler frontend

### Added — ownership and borrowing engine v1

- CFG-based ownership/borrow analysis in `sushi-ownership` (`src/cfg.rs`):
  leaf-place partial-move states (`Init`/`Moved`/`Dropped`/`Uninit` bit lattices),
  branch/loop fixpoint data-flow, borrow-token overlap checks (immutable/mutable,
  nested/reborrow, disjoint fields), parameter view rules, returned-borrow
  elision/lifetime validation, and drop scheduling for normal and early exits.
- SIR gains explicit ownership operations `MoveOut`, `Reinitialize`, `Borrow`,
  `EndBorrow`, `DropPlace`; the verifier now runs ownership data-flow and rejects
  double moves, moves/drops while borrowed, conflicting borrows, inactive
  end-borrows, duplicate drops, moves of partially moved aggregates, and use after
  destruction. Optimizer and LLVM emitter preserve the new operations.
- Lowering instruments cleanup-capable locals and nested fields with runtime drop
  flags (`alive` + per-cleanup-action flags), emits explicit ownership operations,
  drops locals on early `give back`, loop `stop`/`continue`, overwrite and normal
  scope exit in reverse declaration order, tracks moved fields/partial destruction,
  and skips borrowed/moved/uninitialized values.
- Formal rules and algorithm documented in `architecture/ownership-analysis.md`.
- 18 new regression tests: 7 CFG ownership/borrow/lifetime tests, 6 native
  early-return/reassignment/partial-move/nested-cleanup/borrowed-parameter tests
  with exact stdout, 5 SIR ownership-verifier tests. Workspace suite is 162 tests.
- Known limits: returned-borrow lifetimes are lexical/conservative (not full NLL
  last-use); closure block bodies remain AST-validated; choices/collections/
  closures/attempt/inspect native lowering still pending.

### Added — milestone 4.3 core (structures, methods, operator dispatch and cleanup drops)

- SIR gains structure layouts (`Module.structs`) and `FieldPtr` GEP instructions with
  verifier layout/index/type checks; LLVM emits aggregate struct values, field
  pointers, loads/stores and by-value calls/passes.
- Lowering supports concrete structure construction with named fields, field
  reads/writes, implementation methods with `this`, contract method dispatch,
  operator overloading through `Addable`/`Equal`/`Ordered` implementations,
  `Displayable` used by `show`, `clone` value copy, move tracking for owned call
  arguments, and `Cleanup.clean_up` drops for overwritten locals and scope exit in
  reverse declaration order (borrowed/changing receivers and parameters are not
  dropped).
- Native tests now compile and execute **10** example programs: the previous 7 plus
  `structures`, `operator-overloading` and `destructors`, with exact stdout assertions
  (including cleanup order and replacement drops).

### Added — milestone 4.6 core (SIR optimization passes)

- New `sushi-opt` crate with Type-aware constant folding (integer wrapping by
  width/signedness, defined shift out-of-range results, boolean ops, decimal ops and
  comparisons) and fixed-point dead-code elimination that preserves side-effecting
  calls, stores, allocas and drops. The driver verifies SIR before and after
  optimization; 3 optimizer tests cover folding, wrapping/shift semantics, side-effect
  preservation and post-pass verification. Workspace suite is 144 tests.

### Added — milestones 4.1–4.2 (native core lowering, LLVM backend, runtime, driver)

- `sushi-lower` lowers a checked core subset of Sushi (free functions, parameters,
  local `remember`/`set`, integer/decimal/text/truth literals, unary/binary operators,
  comparisons, conversions, calls, `show`, `give back`, `when`, `repeat while`,
  `repeat for each ... from ... to`, loop control and unsafe regions) to SIR using
  stack slots (`Alloca`/`Load`/`Store`), with explicit unsupported-feature errors
  instead of fake lowering.
- `sushi-llvm` emits textual LLVM 18 IR for SIR: typed scalar ops, decimal IEEE
  operations, checked-width shifts with defined out-of-range results, control flow,
  runtime calls and a native C `main` wrapper. Lacks LLVM 18 on the host were solved
  by fetching LLVM 18.1.3 tool files locally (`llc`) and using the system linker.
- New `sushi-runtime` static library crate providing native `show`, text join and
  numeric/text conversion helpers for the current native subset.
- New `sushi-driver` crate and `sushi` CLI (`check`, `build`, `emit-ir`, `run`)
  implementing module loading, parser/type/ownership diagnostics, SIR verification,
  LLVM emission, `llc` object generation and `cc` linking.
- 3 native integration tests compile and execute **hello-world, variables, arithmetic,
  constants, conditions, loops and functions** natively with exact stdout assertions
  (including wrapping shifts and decimal formatting), plus diagnostic and
  unsupported-lowering tests. Workspace suite is 141 tests; clippy/fmt clean.
- Remaining milestones 4.3–4.8 and Phases 5–8 (aggregates/lists/maps/choices,
  ownership lowering/runtime drops, generics/contracts/closures native lowering,
  optimization passes, full runtime/memory system, standard-library implementation,
  tools and benchmarks) are not implemented yet; the driver reports clear errors for
  source constructs outside the native subset.

### Added — milestone 4.0 (SIR definition, builder and verifier)

- New `sushi-ir` crate with typed SSA IR (`Module`, `Function`, `BasicBlock`,
  `Instruction`, `Terminator`, `ValueId`, `BlockId`), primitive constants/operators,
  calls, drops, branches and traps.
- `FunctionBuilder` for emitting SSA functions/blocks and `verify_module` checking
  duplicate definitions, use-before-definition, operand/return/branch types, unknown
  block targets and call destination rules.
- 4 verifier integration tests, bringing the workspace suite to 138 tests. Lowering,
  optimization passes, LLVM backend, runtime, standard-library implementation and
  tooling remain to be implemented.

### Added — Phase 3 semantic engine (milestones 3.0–3.7 core)

- `sushi-hir`: resolved `Type` representation, module interfaces for structures,
  choices, contracts, functions, constants, externals, implementations and imports,
  canonical-name type lowering, prelude contracts + `Problem`, standard-library module
  interfaces, duplicate/unknown-type/private-access/implementation-conformance
  checks (`E0200`–`E0205`, `E0315`).
- `sushi-types`: bidirectional expression checking, integer literal context typing,
  generic instantiation with unification and occurs check, contract bounds
  (`E0305`), structure/choice constructors, named arguments, method resolution for
  built-ins, contract implementations and generic bounds, operator overloading,
  conversions (`E0310`), Displayable checks, pattern typing, exhaustiveness and
  reachability (`E0307`/`E0308`), recursive-type cycle detection, constant-expression
  validation (`E0317`) and return-path checking (`E0312`). Typed side tables cover
  expressions, places, patterns, bindings, resolutions and resolved calls.
- `sushi-ownership`: flow-sensitive initialized/moved/partial-field states, moves and
  use-after-move (`E0400`), uninitialized/attempt-fallthrough uses (`E0401`), mutation
  of immutable/borrowed places (`E0402`), temporary and persistent borrow conflicts
  (`E0403`), moves out of borrowed/immutable/indexed places (`E0404`), closure capture
  moves and forbidden borrow captures (`E0405`), scratch-region escape checks
  (`E0407`), loop-control placement (`E0408`) and Sendable checks at thread/channel
  boundaries (`E0406`).
- New semantic diagnostic registry entries `E0200`–`E0205`, `E0300`–`E0317` and
  `E0400`–`E0409` in `sushi-diagnostics`.
- 15 new integration tests (4 HIR interface tests, 6 type-checker tests, 5 ownership
  tests), bringing the workspace suite to 134 tests. All 35 complete example programs
  (36 source files, including the imported geometry module) type-check and pass
  ownership/borrow checking with zero diagnostics.
- Known limits: borrow analysis is statement/expression-scoped (no full CFG NLL
  dataflow for returned borrows), region-escape analysis is conservative but
  heuristic, and Sendable closure-capture checking covers direct closure arguments at
  thread/channel boundaries. Code generation, runtime, stdlib implementation, tools
  and benchmarks are still future phases.

### Added — milestone 2.5 (parser recovery and conformance harness)

- Manifest-driven syntax conformance harness (`sushi-syntax/tests/conformance.rs`)
  reading `tests/conformance/manifest.tsv` with 18 cases covering a full-syntax
  positive sample, every lexical code `E0001`–`E0007`, every parser code
  `E0100`–`E0108`, and a multi-error file that verifies recovery to later
  declarations. The runner checks exact diagnostic code sequences in source order,
  rejects duplicate IDs/references and fails if any case file is unreferenced.
- Explicit multi-diagnostic recovery regression test: malformed `remember`, missing
  expression in a statement, missing return type, and missing constant initialiser
  are all reported in one file while the enclosing declarations and a final valid
  function are recovered.
- Workspace suite is now 119 integration tests. Phase 2 exit gate met: the full
  untyped frontend is covered by positive/negative/edge/recovery/fuzz/round-trip/
  conformance tests and all 36 example files parse with zero diagnostics.

### Added — milestone 2.4 (expression, place and pattern parser)

- Complete expression AST in `sushi-syntax`: integer/decimal/text/truth/nothing/none
  literals (with an `Eq`-compatible `DecimalValue` wrapper), `this`, identifiers,
  parenthesized expressions, list/map collection literals, closures with optional
  parameters and expression or block bodies, `some`/`success`/`failure`/`box`/`unbox`,
  `address of` places, `load ... as Type`, `null pointer to Type`, `convert ... to
  Type`, calls with positional and named arguments, field/path chains, indexing,
  unary operators (`not`, `minus`, `bitwise not`) and all binary operators and
  comparisons.
- Explicit precedence and associativity per `specification/grammar.ebnf` §7 via
  precedence climbing: `or` < `and` < prefix `not` < single non-associative comparison
  < `bitwise or` < `bitwise exclusive or` < `bitwise and` < shifts < `joined with` <
  additive < multiplicative < unary < postfix. `not` binds looser than comparison and
  tighter than `and`; a comparison cannot be chained or take `not` as its right
  operand. Named call arguments use LL(2) detection (`identifier =`).
- Places (`this`/identifier bases with `.field` and `[expression]` chains) are parsed
  structurally for `set` targets and `address of`. The full pattern grammar parses
  optional-payload qualified constructors (`Shape.circle(radius)`, `Shape.point`),
  `box`/`some`/`success`/`failure`, `none`, optionally negative integer/decimal
  literals, text/truth literals and bare-identifier bindings.
- New `E0108` `EXPECTED_PLACE` diagnostic. Expression and pattern nesting are bounded
  at 64 levels with `E0106`; delimiter-consuming constructs recover over-deep
  subexpressions to their matching closer, over-deep patterns are skipped iteratively,
  and `Missing` placeholder nodes appear only in parses with diagnostics (enforced by
  the fuzz-smoke invariant checker). Array-length stop rules at `or` and
  parameter-like `and` are preserved, while nested delimited subexpressions reset the
  context flags.
- `debug_print(module, source)` now prints expressions, places and patterns from the
  AST instead of copying source slices: parentheses retained in the AST are printed,
  decimal literals always include a decimal point with shortest round-trip digits, and
  comments (including comments inside expressions) are dropped. The printer remains
  parse-idempotent and canonical.
- 12 new integration tests (11 parser tests covering precedence/associativity, all
  comparison phrases, unary/pointer/conversion/collection/postfix forms, closures,
  all pattern forms, malformed expression and pattern diagnostics, non-associative
  comparisons, `not` placement, unqualified pattern splitting, and expression/pattern
  `E0106` recovery; 1 round-trip test for expressions, closures, patterns and literal
  formatting), bringing the workspace suite to 117 tests. All 36 example files now
  parse the full expression and pattern grammar with zero diagnostics and round-trip
  through the debug printer; golden AST snapshots were regenerated for the new nodes.
- Known grammar/whitespace boundaries recorded in risk R-11: `foo(x)` in a pattern
  position parses as binding `foo` followed by expression statement `(x)`; a
  parameterless `taking` block closure whose first statement starts with an identifier
  is ambiguous with a closure parameter; expression statements can still absorb a
  following `(`/`[`/operator starter without newlines.

### Added — milestone 2.3 (statement parser and debug printer)

- Statement AST and parser in `sushi-syntax` for every statement form: `remember`
  (with optional `as Type`), `set`, `show`, `give back` (with or without a value),
  `when`/`otherwise when`/`otherwise`, `repeat` (range, `for each` with optional
  `changing`, `moving` collections and `repeat while`), `inspect` (with optional
  `moving`, `case` patterns and `otherwise`), `attempt` (with optional `as` binding
  and `otherwise` handler), `within scratch region`, `unsafe`, `stop repeating`,
  `continue repeating`, `store` and expression statements.
- Blocks are structured as `Block { id, span, statements, end_span }`; blocks end at
  `end`, clause keywords (`otherwise`, `case`) or top-level declaration starters
  without requiring newlines or semicolons. Terminated constructs own their `end`;
  clause blocks leave `end_span` empty.
- Deferred expression and pattern scanning handles balanced calls/containers/indexes,
  `taking ... end` closure bodies, contextual `as` (`load ... as Type`,
  `attempt ... as name`, `store ... as Type`), and nested `when` inside an
  `inspect`/`attempt` `otherwise` clause. Expressions, patterns, constant
  initialisers and `array ... with` lengths remain deferred source spans, not parsed.
- New `E0107` `EXPECTED_PATTERN` diagnostic. Statement nesting and pattern depth are
  bounded at 64 levels (`E0106`); over-deep patterns are skipped iteratively so
  recovery does not cascade stray diagnostics. Malformed headers (`repeat`, `attempt`,
  `remember`, `set`, `within`, `store`) recover without swallowing the next
  statement or losing the enclosing `end`.
- `debug_print(module, source)` canonical debug printer emits parseable Sushi from the
  AST: declarations, types and statement structure are re-printed with canonical
  indentation, documentation comments and escaped text are preserved, and deferred
  expression/pattern spans are copied verbatim from the source. Non-documentation
  comments outside deferred spans are not in the AST and are dropped. The printer is
  print-idempotent on parsed source.
- 18 new integration tests (12 parser tests covering all 17 statement forms,
  no-newline boundaries, contextual `as`, closure bodies, `E0107`, missing clauses,
  missing `end`, statement/pattern `E0106`, recovery and statement fuzz smoke; 6
  round-trip tests covering all 36 example files, all declaration/statement forms,
  empty modules, escaped text/docs, deferred comments and canonical whitespace; plus
  a third golden AST fixture for statements), bringing the workspace suite to 105
  tests. All 36 example files lex and parse through statements with zero diagnostics
  and round-trip through the debug printer; deferred expressions and patterns are not
  grammar-validated or type-checked.
- Known grammar boundaries recorded in risk R-11: whitespace-insensitive expression
  statements can absorb a following statement that starts with `(`, `[` or an
  operator such as `minus`/`bitwise`; `as` is contextual.

### Added — milestone 2.2 (AST + declaration/type parser)

- Untyped AST in `sushi-syntax` for modules, all eight top-level declaration kinds,
  visibility, documentation comments, generic parameters and bounds, parameters and
  method receivers, and every type form. Every node carries a stable per-parse
  `NodeId` and an exact byte `Span`.
- Recursive-descent parser (`parse`/`parse_file`) for functions, structures, choices,
  contracts, implementations, constants, imports, externals, generics/bounds,
  receivers and types. `##` doc comments attach to the next top-level declaration.
- Milestone boundary: function/method bodies, constant initialisers and
  `array ... with <expression>` lengths are captured as raw spans, not parsed or
  validated; statement and expression parsing arrive in milestones 2.3 and 2.4.
- Syntax diagnostics in `sushi_diagnostics::codes`: `E0100` expected token, `E0101`
  expected identifier, `E0102` expected type, `E0103` unexpected token, `E0104`
  missing `end`, `E0105` expected expression and `E0106` type nesting too deep
  (bounded at 64 levels to prevent stack exhaustion). Diagnostics are sorted by
  source position and recover at declaration/member boundaries.
- 26 new integration tests (21 parser positive/negative/edge/recovery/diagnostic-
  rendering tests, 1 golden AST suite with exact snapshots for declarations and type
  forms, and 4 deterministic parser fuzz-smoke tests), bringing the workspace suite to
  87 tests. All 36 example files parse declarations and types with zero diagnostics
  (bodies and deferred expressions remain unparsed).
- Known specification ambiguity recorded for resolution (risk R-11): in a generic
  contract, `following` can parse either as a type-parameter bound or as a
  supercontract list. The parser greedily attaches it to the type parameter and a
  regression test pins that behaviour until the spec is clarified.

### Added — milestone 2.1 (lexer)

- New `sushi-syntax` crate providing the lexer for validated UTF-8 source text:
  identifiers, all 102 reserved words including `Self`, punctuation, integer and
  decimal literals, decoded text literals with Unicode escapes, line/block/doc
  comments, exact byte spans and an always-final EOF token.
- Total, non-panicking error recovery: malformed lexemes produce `Error` tokens and
  every lexical error has a diagnostic with a stable code in
  `sushi_diagnostics::codes`: `E0001` invalid character with keyword hints, `E0002`
  invalid identifier, `E0003` unterminated block comment, `E0004` unterminated text
  literal, `E0005` invalid escape, `E0006` malformed number, `E0007` number out of
  range. A literal with multiple invalid escapes is one `Error` token with one
  diagnostic per bad escape.
- `##` documentation comments are collected per line with their text and spans;
  they produce no tokens. Multi-word Sushi phrases remain parser concerns, not
  lexer tokens.
- 37 new integration tests (33 lexer behavior/golden/recovery tests and 4
  deterministic fuzz-smoke tests). The lexer test suite includes a synchronization
  check against the specification's reserved-word list and lexes all 36 `.sushi`
  example files with zero lexical errors.
- Specification correction: `choice` and `from` were grammar terminals missing
  from the reserved-word list; both are now reserved, making the exhaustive list
  101 words plus `Self` (102 keywords). A test now keeps the spec list and
  `Keyword::ALL` in sync.

### Added — milestone 2.0 (workspace, source manager, diagnostics)

- Rust workspace under `compiler/` with `sushi-source` and `sushi-diagnostics` crates;
  Rust 1.101.0 is pinned in `rust-toolchain.toml`.
- Source manager: UTF-8 validation, BOM stripping, `FileId`, byte spans, CRLF-aware line
  tables, Unicode-scalar columns and line/column lookup.
- Diagnostics skeleton: stable codes, severities, primary and secondary labels, notes,
  replacement suggestions with applicability, diagnostic bags, and plain-text rendering
  with source snippets, gutter alignment, tabs, multi-line spans and multiple files.
- 24 integration tests covering positive, negative and edge cases, including an exact
  golden rendering of a hand-written Sushi source sample.

### Not yet implemented

- Extended parser recovery and the rule-by-rule conformance harness (milestone 2.5).
- Semantic engine, ownership/borrow checking, SIR, LLVM backend, runtime, standard
  library, tooling and benchmarks.

## [Unreleased] — Phase 1: Research, architecture and formal specification

### Added

- Research comparison of C, C++, Rust, Go, Python, Java, Swift, Vale and Koka.
- Analysis of six memory-management strategies and a weighted decision matrix.
- Proposed hybrid memory architecture: ownership/moves, inferred borrows, scoped
  regions, immutable shared reference counting, and generational arena handles.
- Proposed type system, controlled-English grammar and preliminary EBNF.
- Normative specification chapters: overview, lexical rules, grammar, types, ownership,
  memory model, concurrency, error handling, standard library, compatibility and
  undefined-behaviour policy.
- 35 complete example programs with an index (hand-checked, not yet compiled).
- Placeholder READMEs for future compiler, runtime, standard-library, tools, tests,
  benchmarks and documentation areas.
- Compiler architecture, repository architecture, roadmap and risk register.
- Twelve architecture decision records (ADR-0001 through ADR-0012).

### Clarified

- Added `unbox(e)` as a reserved built-in expression form, matching its existing use
  in the ownership, memory-model and arena specifications.
- Clarified mutability of `attempt` success bindings, pattern bindings, loop variables
  and owned versus borrowed parameters.
- Clarified the `arenas.with_value` signature: the action returns `nothing` and
  `with_value` returns `truth`.

### Not implemented at the end of Phase 1

- Compiler frontend (Phase 2), semantic engine (Phase 3), LLVM backend (Phase 4),
  memory-system implementation (Phase 5), standard library (Phase 6), ecosystem
  (Phase 7), production hardening (Phase 8).
- No benchmarks have been run and no performance claims are made.
