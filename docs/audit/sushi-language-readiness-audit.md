# Sushi language readiness audit

**Audit date:** 2027-01-01

**Scope:** current repository state, implementation and test evidence, runtime,
platform/toolchain requirements, standard library, tooling, documentation, and
benchmark records. This is a repository readiness assessment, not an implementation
plan for any one missing feature.

## Verdict

**NOT READY for Sushi 1.0.** There is a substantial Rust compiler and a working
native subset, but the current evidence does not support the language-wide safety,
correctness, portability, standard-library, or release guarantees in the normative
specification. The highest-priority blockers are concrete: the runtime's C-string
representation loses valid U+0000 text, dynamically allocated owned text is not
reclaimed, `clone(text)` is lowered as a shallow copy, and public runtime pointer
functions are safe Rust APIs that can dereference caller-controlled pointers. The
closure milestone also remains partial: LLVM text emission and static cleanup tests
pass, but no native closure executable was run in the audited environment.

No language feature was implemented as part of this audit. The detailed gap inventory
and dependency-ordered recommendations are in the [missing-features
inventory](./sushi-missing-features.md) and the [1.0 roadmap](../roadmap/sushi-1.0-roadmap.md).

## Evidence and repository state

The repository has 14 compiler crates. Tests are primarily colocated under
`compiler/crates/*`; top-level `tests/` contains a syntax conformance corpus and
reserved suite placeholders. The audit inspected the current worktree, compiler and
runtime implementation, M19.1–M19.5 documents, the master status, architecture and
roadmap documents, specification, standard-library/tool placeholders, examples,
benchmarks, and release/CI layout. Existing worktree changes, including the M19.5
changes and untracked `.codegraph/`, were preserved.

Primary evidence:

- Compiler and crate layout: [`compiler/README.md`](../../compiler/README.md),
  [`architecture/compiler-architecture.md`](../../architecture/compiler-architecture.md).
- Current implemented milestones: [`architecture/master-implementation-status.md`](../../architecture/master-implementation-status.md),
  [`architecture/native-collections.md`](../../architecture/native-collections.md),
  [`docs/design/m19-closures-architecture.md`](../design/m19-closures-architecture.md).
- Language guarantees: [`specification/overview.md`](../../specification/overview.md),
  [`specification/ownership.md`](../../specification/ownership.md),
  [`specification/memory-model.md`](../../specification/memory-model.md),
  [`specification/lexical-rules.md`](../../specification/lexical-rules.md).
- Runtime and source interfaces: [`compiler/crates/sushi-runtime/src/lib.rs`](../../compiler/crates/sushi-runtime/src/lib.rs),
  [`compiler/crates/sushi-lower/src/lib.rs`](../../compiler/crates/sushi-lower/src/lib.rs),
  [`compiler/crates/sushi-hir/src/interface.rs`](../../compiler/crates/sushi-hir/src/interface.rs).
- Build, tool and library status: [`standard-library/README.md`](../../standard-library/README.md),
  [`tools/README.md`](../../tools/README.md), [`runtime/README.md`](../../runtime/README.md).
- Benchmark records: [`benchmarks/README.md`](../../benchmarks/README.md) and
  [`benchmarks/results/`](../../benchmarks/results/).

### Worktree at audit start

The branch was `main` and the worktree was already dirty. It contained M19.5 edits
to the compiler, architecture and changelog, plus untracked `.codegraph/` and the
LLVM closure test file. Those files were not reverted or rewritten. The only changes
made for this repository-wide readiness audit are these seven new audit/roadmap
documents and the short readiness snapshot in the master status.

## Readiness summary

| Area | Evidence-based status | 1.0 assessment |
| --- | --- | --- |
| Lexer, parser, diagnostics | Implemented; parser/fuzz-smoke/conformance tests exist. | Strong foundation; spec-rule semantic conformance is incomplete. |
| HIR, type checking, generics | Implemented for a substantial subset; concrete monomorphization and ownership-instance checks exist. | Not proof of full v0.1 conformance; imports and unsupported language areas remain. |
| Ownership and SIR | CFG ownership, drop flags, typed SIR verification and box provenance checks exist. | Soundness assumptions still need adversarial testing and independent review. |
| Native compiler | Textual LLVM 18 backend and driver compile a documented subset. Default driver uses `llc -O0`. | Single primary target; no cross-platform CI or release configurations. |
| Collections | List/Map runtime and source lowering cover the documented M18 subset, with native tests recorded. | Subset is substantially implemented; runtime text key correctness is affected by NUL truncation. |
| Closures | M19.1–M19.5 implementation exists; M19.5 is explicitly PARTIAL. | Native execution is not verified; M19.6/M19.7 remain not started. |
| Text and ownership | Runtime C-string representation; no length metadata in the text ABI; no text deallocator in compiler cleanup. | Release blocker: observable semantic loss, leaks, and invalid clone ownership. |
| Standard library | HIR synthesizes interfaces; source/binding directories are placeholders. | Not implemented as a distributable library. |
| Tools and release | CLI has core compile/check commands; formatter, LSP, debugger and package manager are placeholders. No `.github` workflows were found. | No user-ready install, package, or CI release path. |
| Platform support | Data layout and driver assumptions target x86-64 System V/Linux; no target matrix evidence. | Do not claim Windows, macOS, or aarch64 support. |
| Performance evidence | Stored single-host optimized benchmark artifacts exist. Algebraic README tables disagree with the timing TSV. | Correct artifacts and method before making release claims. |

## Verified blockers and risks

Here, **P0** means a release-blocking correctness or soundness defect; **P1** means
important readiness work that must be closed or explicitly excluded from the supported
1.0 subset.

### P0 — text semantics and ownership

The language accepts `\0` and `\u{0}` as U+0000 in text literals
([`lexical-rules.md`](../../specification/lexical-rules.md)). The native runtime
instead represents text as a null-terminated C string
([`sushi-runtime/src/lib.rs`](../../compiler/crates/sushi-runtime/src/lib.rs)).
`into_c_string` converts any value rejected by `CString::new`—including any value
containing an interior NUL—to an empty string. Reading text uses `CStr::from_ptr`,
which stops at the first NUL. Consequently, display, concatenation, comparison,
ordering, and text hashing can discard a valid suffix; for example, distinct text
values `"a"` and `"a\0b"` can compare and hash as the same string. This also breaks
text map-key semantics.

The compiler classifies `text` as non-Copy, but the `clone` builtin in
[`sushi-lower/src/lib.rs`](../../compiler/crates/sushi-lower/src/lib.rs) emits a
generic SIR `Copy`. The runtime exports `sushi_text_clone`, but the backend does not
use it. Cleanup classification in the lowerer treats boxes, lists, maps, explicit
`Cleanup` implementations, and recursively owned aggregate fields as cleanup-bearing;
it does not classify `text` as needing runtime cleanup. Runtime conversion and
concatenation allocate `CString`s with `into_raw`, and no matching text-free operation
is wired into compiler cleanup. Thus text allocations leak; the shallow clone also
does not meet the specified deep-clone contract. Adding a deallocator without first
correcting clone ownership would introduce double-free risk.

These are verified implementation/specification mismatches, not merely missing tests.
They block a memory and text correctness claim. The audit did not alter the runtime;
the representation and ownership design must be fixed together and covered by native
tests before release.

### P0 — Rust runtime API soundness

`sushi-runtime` is built as both `rlib` and `staticlib`. Its exported C ABI routines
are public, safe Rust functions while many dereference or reconstruct references from
raw pointers. The crate suppresses
`clippy::not_unsafe_ptr_arg_deref`. A safe Rust caller can supply an invalid non-null
pointer to such a function and trigger undefined behavior in Rust. This is a verified
Rust API soundness issue; it is distinct from generated Sushi call-site correctness.
Either the Rust API must express the unsafe precondition or a safe wrapper must
validate and own the pointer contract. Do not expose these routines as safe Rust
functions until that is resolved.

### P1 — compiler soundness and closure maturity

The SIR box/provenance verifier documents assumptions about unknown cross-value
aliasing and allocation-site identity across loop re-execution. These are proof and
test obligations; the audit found no concrete safe-source exploit from them, but they
prevent treating the verifier as a complete memory-safety proof.

M19.5's own status is **PARTIAL**. Closure tests verify SIR states, emitted cleanup
order, selected branch/return paths, and LLVM text. Four native driver closure tests
and two standalone native LLVM closure tests are ignored pending `llc`. No ignored
test is native execution evidence. See the [M19 closure design](../design/m19-closures-architecture.md)
and [M19 closure roadmap](../roadmap/m19-closures.md).

### P1 — missing implementations and support evidence

- `standard-library/` contains only a README; HIR synthesizes a broad standard-module
  interface list. Interface availability is not an implementation or executable
  library.
- `tools/` contains placeholder documentation for a formatter, language server,
  debugger, and package manager. No `.github` workflow directory exists.
- The native data layout is x86-64 System V oriented; the driver uses LLVM `llc` and
  `cc` with POSIX-oriented runtime/link options. There is no tested target matrix.
- The CLI does not establish a package workflow, a distribution/install process, or a
  documented versioned toolchain contract. Current source files use `.sushi`; no
  `.su` source files were found.
- Repository documentation is inconsistent. For example, the root README still says
  native collections are partial and map iteration unsupported, while M18 documents
  native map iteration. The compiler README, examples README, runtime README,
  specification overview, contribution guide, and architecture roadmap also contain
  pre-M18/M19 status statements.

## Closure lifecycle and cleanup evidence

For the supported non-escaping closure subset, the source frontend produces capture
metadata and a typed environment initialization plan; lowering emits typed SIR
environment creation, capture initialization/move, invocation, and drop operations.
SIR verification tracks initialized and moved-out fields and rejects invalid state
transitions and requires a complete environment before the verified drop operation;
there are no runtime per-field initialization flags. LLVM emission lowers heap
environments to a typed environment allocation, generates per-field drop functions,
and emits drop calls in reverse metadata order before heap deallocation. Direct
closure drops and closure-slot cleanup have separate lowering paths; LLVM tests assert
cleanup calls precede `sushi_free_box`.

This is good static evidence for the paths represented in SIR and the generated LLVM
text. It does **not** establish native exactly-once destruction: normal, early-return,
branch, nested-environment, zero-sized destructor and double-drop behavior still
require execution on LLVM 18. Partially initialized environments are rejected by
verified SIR; recovery cleanup for an interrupted construction is not implemented or
claimed and remains M19.6 work. `ClosureDropPlace` and slot cleanup must be included
in the native matrix. M19.6 is explicitly deferred and no general escape analysis or
escaping closure support is claimed. Details and test results are in the M19.5
section of the [closure design](../design/m19-closures-architecture.md).

## Toolchain and native evidence

At audit time:

| Tool | Observed |
| --- | --- |
| `llc` | unavailable |
| `opt` | unavailable |
| `llvm-config` | unavailable |
| `clang` | unavailable |
| `cc` | GCC 13.3.0 |
| LLVM shared libraries | 18.1.3, 19.1, and 20.1 present |

The presence of `libLLVM.so.18.1.3` does not provide the missing LLVM 18 command-line
backend. No native closure executable was produced or run in this environment. The
stored benchmark environment file records a separate LLVM 18.1.3 machine and prior
executions; that is historical benchmark evidence, not current closure execution.

## Performance evidence

The checked-in timing TSVs yield the following geometric means from recorded minimum
times (ratios recomputed from the files, not copied from the prose tables):

| Suite | Workloads | Geometric mean Sushi/Rust |
| --- | ---: | ---: |
| Algebraic | 11 | 2.054x |
| Collections | 4 | 1.824x |
| Generic | 2 | 1.838x |

The algebraic result broadly supports an approximately 2.05x slowdown for those
recorded workloads, but `benchmarks/README.md`'s algebraic table does not match
`results/timings.tsv`. The runs are one host, one warm-up plus five samples, without
CPU pinning or allocation-count instrumentation. The Sushi benchmark pipeline applies
`opt -O3` and `llc -O3`; the normal driver invokes `llc -O0`. These are useful
diagnostic measurements, not a general performance guarantee. Reconcile the table
with raw artifacts, record source revision, and benchmark the same release pipeline
before publishing claims.

## Verification run and exact results

Recent closure and readiness validation:

| Command | Result |
| --- | --- |
| `cd compiler && cargo fmt --all -- --check` | Passed. |
| `cd compiler && cargo clippy --workspace --all-targets -- -D warnings` | Passed. |
| `cd compiler && cargo test -p sushi-runtime` | 5 passed; 0 failed. |
| `cd compiler && cargo test -p sushi-closures` | 10 integration tests and 2 unit tests passed. |
| `cd compiler && cargo test -p sushi-ir --test verifier` | 24 passed; 0 failed. |
| `cd compiler && cargo test -p sushi-lower` | Passed, but the crate has 0 unit/integration tests; source-lowering coverage is in driver tests. |
| `cd compiler && cargo test -p sushi-llvm --test closures` | 10 passed; 2 native tests ignored because `llc` is unavailable. |
| `cd compiler && cargo test -p sushi-driver --test closures` | 11 passed; 4 native tests ignored because `llc` is unavailable. |
| `cd compiler && cargo test --workspace --no-fail-fast` | Last full run: 267 passed, 29 failed, 6 ignored across 58 test binaries. All 29 failures were native tests blocked by missing LLVM 18 `llc`; no compiler regression was identified in that run. |

The full workspace result is not a pass. The ignored tests are not counted as native
execution. A successful SIR/LLVM-text test does not substitute for a native executable.

## Go/no-go criteria

Do not call Sushi 1.0 ready until all of the following are evidenced:

1. Text has a length-aware representation preserving embedded NUL, correct clone/drop
   ownership, and native tests for literals, joins, equality, ordering, hashing,
   collections, and destruction.
2. Rust runtime APIs no longer expose unsound safe raw-pointer entry points; safe
   Sushi/runtime boundaries are documented and reviewed.
3. SIR ownership/provenance assumptions have explicit invariants, adversarial tests,
   and a security/soundness review.
4. M19.5 native closure tests execute on the required LLVM 18 toolchain for all
   supported control-flow cleanup paths. M19.6's partial-initialization and lifetime
   requirements and M19.7's hardening are completed according to their existing gates.
5. Standard-library APIs used by supported programs have real source/runtime
   implementations and conformance tests.
6. Supported targets, LLVM/toolchain versions, installation and linking are declared
   and covered by CI.
7. The spec is reviewed against conformance tests; stale repository status claims are
   reconciled; release and compatibility procedures are exercised.
8. Performance tables match raw data and are reproducible on a declared release
   pipeline.

See the [release plan](../roadmap/sushi-release-plan.md) for staged exit criteria.
