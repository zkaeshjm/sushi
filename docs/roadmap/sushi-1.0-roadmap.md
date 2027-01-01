# Sushi 1.0 roadmap

**Status date:** 2027-01-01

**Current verdict:** not ready for 1.0. This roadmap uses the existing M19 milestones
and Phase 5–8 structure; it assigns no new milestone numbers or dates and does not
implement any feature.

## Gate 0 — Correctness and safety blockers

Resolve before broadening the release candidate:

- Replace the null-terminated-only text ABI with a representation that preserves
  arbitrary valid UTF-8, including U+0000. Define length, ownership, clone and drop
  contracts once and use them consistently across literals, conversions, joins,
  equality, ordering, hashing, maps, runtime and FFI.
- Make text cleanup exactly once and make clone produce the specified independent
  owned value. Test allocation and destruction counters; do not add a free path while
  clone remains a shallow alias.
- Correct the Rust-facing runtime API so safe Rust cannot trigger undefined behavior
  with caller-controlled raw pointers.
- Review SIR box provenance assumptions and add adversarial alias, loop, branch,
  early-return and invalid-state tests. Run sanitizers and fuzz targets when available.
- Make the supported subset explicit. Do not promise APIs that type-check but cannot
  link or execute.

**Exit:** focused tests fail before the fixes and pass afterward; safety contracts are
documented; no known release-blocking text or safe-Rust API soundness defect remains.

## Gate 1 — Finish the existing M19 closure sequence

Do not skip or renumber the existing milestones:

1. M19.5 is **PARTIAL** until native closure invocation and destruction tests run
   against LLVM 18 and pass. Exercise direct closure drop and closure-slot cleanup,
   multiple captures, reverse order, moved-out and zero-sized fields, nested
   environments, branches, early return, and exactly-once destruction before
   deallocation. At the M19.5 boundary, verify that incomplete initialization is
   rejected; test partial-cleanup behavior only after M19.6 implements it.
2. M19.6 remains the existing lifetime, ownership and deterministic partial/early-exit
   destruction work. Keep escaping and returned closures rejected until its
   acceptance criteria are met; do not add general escape analysis outside that
   milestone.
3. M19.7 remains optimization, benchmarks and hardening after correctness gates.

**Exit:** the M19 roadmap's acceptance criteria are satisfied by LLVM 18 native
executions, not merely generated IR or ignored tests.

## Gate 2 — Complete the existing memory-system phase

Continue the existing [Phase 5 plan](../../architecture/roadmap.md):

- Establish a test-only SIR interpreter for differential semantics.
- Complete drop elaboration, leak/double-drop and allocation-failure tests.
- Implement executable scratch regions, `shared`, and arena/generational-handle
  behavior only with their ownership and safety tests.
- Add sanitizer and memory-conformance jobs.
- Reconcile the current box implementation with the phase plan rather than duplicating
  completed work.

**Exit:** the supported memory model has executable conformance evidence, including
safe code's no-use-after-free/no-double-drop guarantees.

## Gate 3 — Implement the standard library

Follow [Phase 6](../../architecture/roadmap.md) and the
[standard-library roadmap](./sushi-standard-library-roadmap.md). Implement source
modules and native bindings for only the declared v0.1 API. Prioritize core text and
ownership correctness before file, network, and concurrency APIs.

**Exit:** each public supported declaration links and runs; resources are cleaned up;
the conformance suite and examples cover success, failure, ownership, and platform
behavior.

## Gate 4 — Toolchain, platform, and ecosystem

- Declare the exact LLVM 18 and Rust versions, supported OS/architectures, ABI and
  linker requirements.
- Add CI for formatting, Clippy, workspace and native tests, and every claimed target.
- Build a release/optimization path distinct from the current `llc -O0` normal driver
  path, with debug/release differential tests.
- Implement the minimum usable project/build/test and installation workflow. Sequence
  formatter, language server, debugger, package manager and documentation tooling
  according to the [tooling roadmap](./sushi-developer-tooling-roadmap.md).
- Decide the `.sushi`/`.su` source-extension policy and migrate or preserve compatibility
  consistently across imports, tests, examples and scripts.

**Exit:** a clean machine can install the pinned toolchain, build, test and run the
documented subset from a project without private local paths.

## Gate 5 — Specification, performance, and release candidate

- Review the normative spec against compiler behavior and a rule-indexed conformance
  suite; resolve stale or contradictory repository status claims.
- Audit the safety boundary and FFI/runtime contracts independently.
- Reconcile benchmark prose with TSV/raw data, record source revision, and run the
  declared release pipeline on a controlled host. Avoid general claims from the
  current three narrow suites.
- Publish supported features, limitations, compatibility policy, known issues,
  checksums, versioning, installation and rollback instructions.
- Run release-candidate tests from a clean checkout and retain logs/artifacts.

**1.0 exit:** all P0 blockers closed; claimed language/runtime features pass CI on all
supported targets; no known safe-code memory-safety defect; M19.5 native closure gate
met; standard-library and package/tool contracts are stable; spec and implementation
agree; release artifacts are reproducible.

## Deferred and explicitly not a 1.0 prerequisite unless scope changes

Use the existing specification and architecture decisions rather than silently
expanding v0.1. Async/await, borrowed closures, shared/mutable captures, structural
function captures, dynamic dispatch, REPL, and broader unsupported syntax/features
remain out of scope unless the language scope is formally revised. M19.6/M19.7 are
planned existing milestones, not work performed by this audit.
