# ADR-0012: v0.1 scope, honest validation and versioning policy

- **Status:** Accepted for Phase 1
- **Date:** 2026-12-27

## Context

The full vision includes a mature ecosystem, many advanced features, async
programming, benchmarks and a stabilized standard. Attempting everything at once
would produce a shallow, untrustworthy implementation. The brief demands honest
limitations, no fabricated benchmark results, no fake implementations, and a
specification-governed evolution.

## Decision

1. **v0.1 is a vertical slice, defined by the specification.** It includes the
   complete feature set documented in `specification/` with explicit v0.1 limits:
   - no dynamic trait objects, default contract methods, associated types, generic
     methods or generic user impls;
   - no explicit lifetime syntax, borrowed closures, self-referential structs;
   - no async/await, inline assembly, C callbacks, macros or user const functions;
   - FFI limited to scalar types and raw pointers with address/load/store operations.
2. **Validation before claims:**
   - No benchmark result is published without a committed script, environment record,
     raw output and comparison against equivalent Rust/C/C++/Go programs.
   - Performance targets are goals, not claims: "approach Rust-class performance with
     simpler syntax and deterministic memory management".
   - Memory-safety claims are backed by negative conformance tests, sanitizers and
     fuzzing once the compiler exists; until then the guarantees are design
     obligations, not measured facts.
3. **Specification authority:** `specification/` defines valid programs and required
   behaviour. Implementation changes that alter behaviour require a spec change and
   changelog entry; normative changes after 1.0 require an RFC/ADR process.
4. **Versioning:** language releases use semantic versioning; while major version is
   0, minor releases may break source compatibility with documented migration notes.
   Compiler and runtime report supported language and ABI versions separately.
   Deprecations require at least one minor release with warnings before removal.
5. **Compatibility policy:** guaranteed stable in 1.x: core grammar, type/memory
   semantics, standard-library interfaces marked stable; experimental items are
   labelled in the spec.

## Alternatives considered

- Implement a minimal toy subset first and defer the spec — rejected by the brief; the
  spec-first approach catches contradictions early and guides tests.
- Promise full-feature parity in v0.1 — unrealistic; cuts are explicit and documented.
- Publish preliminary speed comparisons from micro-prototypes — rejected; without a
  real compiler and equivalent harnesses those numbers would be misleading.

## Consequences

- Positive: scope is achievable and testable; users can trust documented limitations;
  future extensions have a clear process.
- Negative: v0.1 lacks conveniences some users expect (trait objects, closures with
  borrowed captures, async); performance validation waits for Phase 8.

## References

`specification/compatibility.md`, `architecture/roadmap.md`,
`architecture/risks.md`.
