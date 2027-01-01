# Sushi missing-features inventory

**Status date:** 2027-01-01

**Purpose:** distinguish implemented subsets from design-only interfaces, explicit
unsupported cases, and deferred work. “Implemented” below means supported for the
stated subset; it does not imply full v0.1 conformance.

## Compiler and language

| Area | Current evidence | Missing or limited |
| --- | --- | --- |
| Lexing and parsing | Lexer, AST, parser, diagnostics, round-trip and fuzz-smoke tests in `sushi-syntax`; syntax conformance manifest under `tests/conformance/`. | Rule-by-rule semantic/runtime conformance corpus is incomplete; examples and syntax acceptance do not prove execution. |
| Semantic analysis | HIR interfaces, type checker, contracts, exhaustiveness, generics and ownership analysis exist. | Imported executable bodies and full standard-module linking are not implemented; conservative borrow scope may reject valid programs. |
| Generics | Deterministic concrete monomorphization, bounds/arity validation and per-instance ownership checks exist. | Generic implementations and dynamic dispatch are outside the documented subset; imported generic bodies are rejected. |
| SIR and optimization | Typed SSA SIR with structural, ownership, variant and box-provenance verification; optimizer has constant folding and DCE. | Verifier alias/provenance assumptions need soundness review; no local liveness/NLL release; no inlining or release optimization pipeline in the normal driver. |
| Native core | LLVM 18 text emission, runtime and driver support documented scalar, structure, choice, option/result, box and generic subsets. | One primary x86-64 System V target; no demonstrated portable ABI or target matrix. |
| Arrays and function values | Syntax/type representation exists. | Do not assume all parsed function values/arrays are storable or executable. Closure support is restricted to the M19.5 non-escaping subset. |
| Imports | HIR/module interfaces and relative import syntax exist. | Native imported-function/choice linking is not part of the current native subset. |
| Unsafe and FFI | Syntax and static unsafe boundary exist; specification requires external calls in `unsafe`. | Native FFI conformance and C ABI tests are not established as a supported release matrix; runtime Rust pointer API soundness is unresolved. |

Relevant implementation records: [`compiler/README.md`](../../compiler/README.md),
[`architecture/master-implementation-status.md`](../../architecture/master-implementation-status.md),
[`architecture/roadmap.md`](../../architecture/roadmap.md).

## Ownership, memory and closures

| Area | Current evidence | Missing or limited |
| --- | --- | --- |
| Moves, cleanup and drop flags | Ownership CFG, SIR ownership checks, concrete aggregate cleanup and tests. | Full memory-safety suite, sanitizers, allocation-failure tests and independent soundness review. |
| Boxes and recursive values | Native allocator and box/recursive-choice lowering exist; generated glue covers supported aggregates. | Box verifier documents limits around unknown aliases and allocation identities in loops; adversarial/fuzz validation remains. |
| Text ownership | Text is non-Copy in the type system; a `sushi_text_clone` runtime symbol exists. | Runtime uses NUL-terminated strings; valid U+0000 content is lost. Text cloning lowers to shallow SIR `Copy`, and text allocations have no compiler-wired cleanup. **Release blocker.** |
| Collections | Native List/Map operations, callbacks, iteration modes and nested cleanup are documented and tested. | Standard-library adapters are absent; text keys inherit NUL truncation; release-target and robustness matrix are incomplete. |
| Closures | M19.1–M19.4 complete and M19.5 partial; by-value captures, typed environments, invocation and static cleanup emission exist. | No native closure execution evidence in the audited environment; escaping/returned closures unsupported; M19.6 lifetime/partial cleanup and M19.7 hardening remain not started. |
| Scratch regions | Syntax, analysis and interfaces are described. | Runtime allocator and full executable region support are not evidenced. |
| `shared`, arenas, handles | Specification and synthesized interfaces exist. | Reference-counted runtime, arena slabs, generational handle implementation and native conformance are not evidenced. |
| Threads, locks, channels | Interfaces and design/specification exist. | Standard-library sources and native runtime implementations/concurrency tests are absent. |

The source/runtime mismatch details are recorded in the [readiness audit](./sushi-language-readiness-audit.md).

## Standard library

`sushi-hir::standard_modules()` synthesizes signatures for modules including
mathematics, strings, filesystem, networking, threads, synchronization, channels,
and arenas. `standard-library/README.md` confirms that source modules and bindings
are placeholders. Therefore an interface accepted during checking must not be
described as an executable standard-library implementation.

Missing work includes the actual module source tree, native bindings and ABI
contracts, resource cleanup, platform implementations, documentation, doctests, and
positive/negative execution tests for each public API. The proposed ordering and
module inventory are in the [standard-library roadmap](../roadmap/sushi-standard-library-roadmap.md).

## Developer experience and release infrastructure

| Area | Existing state | Missing |
| --- | --- | --- |
| CLI | `check`, `build`, `emit-ir`, and `run` pipeline commands exist. | Package-aware build/test, stable version reporting, installation, project initialization, diagnostics output contract and release packaging. |
| Formatter | Placeholder only. | Concrete syntax tree, stable formatting policy, idempotence and formatter tests. |
| Language server | Placeholder only. | Protocol implementation, incremental diagnostics, navigation, completion and editor integration. |
| Debugging | Placeholder only. | Debug information, source maps, debugger integration and value pretty-printers. |
| Package manager | Placeholder only. | Manifest/lockfile, dependency resolution, registry policy and reproducible builds. |
| Documentation | `documentation/README.md` says Phase 6+ placeholder. | Tutorials, reference generation, compiler guide and memory-model guide. |
| CI | No `.github` workflow directory was present. | Required LLVM 18 installation, fmt/clippy/tests, native tests, target matrix, fuzz/sanitizer jobs and artifact publishing. |
| Source extension | 76 `.sushi` files found outside generated/compiler-target trees; no `.su` files found. | If `.su` becomes the canonical extension, define compatibility and migrate examples, imports, conformance cases, scripts, docs and diagnostics coherently. |

See the [developer-tooling roadmap](../roadmap/sushi-developer-tooling-roadmap.md)
and [release plan](../roadmap/sushi-release-plan.md).

## Performance and portability

Stored benchmarks cover algebraic, generic and a narrow List/Map workload set; they
are single-host records and the algebraic prose table is inconsistent with its TSV.
The normal driver uses `llc -O0`, whereas the benchmark pipeline uses LLVM
`opt -O3` and `llc -O3`. No allocation-count instrumentation or cross-language
matrix exists.

The target layout is x86-64 System V oriented. There is no tested Windows, macOS, or
aarch64 native target claim, and no CI target matrix. See the [performance
roadmap](../roadmap/sushi-performance-roadmap.md) and [1.0 roadmap](../roadmap/sushi-1.0-roadmap.md).
