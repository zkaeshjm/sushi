# Compatibility, versioning and v0.1 boundaries

**Status:** Normative policy for Sushi 0.1-draft.

## 1. Specification status and authority

- Current language version: **0.1-draft** (Phase 1, 2026-12-27). No implementation
  exists yet; all examples are unvalidated by a compiler.
- `specification/` is the ultimate authority on valid programs and required behaviour.
  Architecture documents, ADRs and research notes are informative, not normative.
- A conforming implementation must accept all specified valid programs and reject
  invalid ones with diagnostics; it may add warnings, optimizations, tools and
  non-normative extensions only if they do not alter specified program meanings.
- Undefined-behaviour boundaries are part of the specification: `unsafe` and
  `external` are the only escape hatches.

## 2. v0.1 feature set and explicit limits

Included in v0.1:

- Controlled-English syntax, keyword statements, `end` blocks, word operators,
  closures capturing by value, `inspect`/`case` pattern matching, `attempt`, scratch
  regions, `unsafe`.
- Primitive types, structures, choices, generics, contracts (single receiver,
  inheritance, no default methods), static dispatch by monomorphization, bounded
  generics, operator overloading through listed contracts, constants, modules,
  visibility, FFI `external` declarations.
- Memory model: ownership/moves/drops, `Copy`, `Cloneable`, `Cleanup`, borrow checking
  with elision (stored results conservatively retained through local scope), `box`,
  `shared T` (non-atomic/atomic RC), scratch regions,
  `Arena of T` + `Handle of T`, `raw pointer` in unsafe.
- Standard modules: `mathematics`, `strings`, `filesystem`, `networking`, `threads`,
  `synchronization`, `channels`, `arenas`, plus prelude collection methods.
- Compiler architecture with Rust frontend and LLVM backend, source-level debugging
  (DWARF) as a required capability once implemented.

Explicitly **not** in v0.1 (documented limitations, candidates for later versions):

- Dynamic trait objects (`any Contract`), heterogeneous collections of contracts,
  virtual dispatch.
- Default contract methods, associated types, generic methods, generic user
  implementations, contract bounds with type parameters.
- Explicit lifetime parameters/annotations, borrowed closures, self-referential
  structs, returning views chosen from multiple inputs, `changing` returns,
  `changing`/`borrowed` fields.
- Trait-based iterators and custom `for each` protocols (only built-in list/array/
  range loops), map iteration.
- Macros, compile-time functions (`const fn`), reflection, attributes besides
  `public`/`private`.
- Async/await, coroutines, lightweight tasks, async I/O; user-facing atomic types and
  memory orderings; user-level unsafe impls of `Send`/`Sync`; thread-local storage APIs
  beyond OS/runtime internals; detached thread result retrieval.
- Inline assembly, custom allocators, manual memory APIs in safe code, weak
  references, `Rc`-style shared mutability, interior mutability in user types.
- Raw pointer arithmetic, pointer casts/comparisons, C callbacks, exporting Sushi
  functions, structs by value over FFI, union types, variadic externals, custom
  linking attributes.
- Incremental compilation, separate compilation ABI stability, REPL/JIT, cross-language
  incremental linking.
- Platform support beyond OS threads + POSIX-like file/socket APIs (Windows support is
  planned but its timeline is later than Linux/macOS Phase 6).

## 3. Versioning policy

- Language versions use `MAJOR.MINOR.PATCH`. Before `1.0`, minor releases (0.x) may
  include breaking changes; each release's changelog MUST list incompatibilities and
  migration guidance. Patch releases only fix defects/diagnostics without changing the
  meaning of valid programs.
- Compiler releases carry their own semantic version and report the supported language
  version (`sushi --version`). Runtime and compiler are versioned together for a
  release; the runtime exports an ABI version checked at link time.
- Specification and compiler may ship at different cadences but a compiler release MUST
  state the specification revision it implements.
- Starting at `1.0`:
  - breaking language changes require a new major version (or an edition mechanism if
    introduced by a future ADR);
  - additions that could change the meaning of existing valid programs (e.g. new
    default prelude names, new operator interpretations) require a major version or an
    opt-in edition;
  - adding new keywords is a breaking change for programs using those words as
    identifiers; v0.1 reserves the listed keyword set and adds new words only in a
    major release or edition.
- Deprecations: a feature marked deprecated emits a warning for at least one minor
  release before removal in a major release.

## 4. Stability of interfaces

- **Stable in 0.1 (subject to 0.x breaking-change policy):** grammar, type and memory
  semantics, guarantees listed in `memory-model.md` §8, standard-library interfaces in
  `standard-library.md`.
- **Unstable in 0.1:** diagnostic wording/codes (codes are stable identifiers once
  introduced, wording may improve), compiler flags, internal IR/ABI, runtime C ABI
  symbols (private), error message text from `Problem` (programs should not parse it
  unless documented), debug-info layout, timing/performance.
- **Forward compatibility:** programs should not rely on unspecified evaluation order
  beyond left-to-right specified contexts, on hash map/set iteration order (none in
  v0.1), on memory addresses, or on behavior of traps beyond defined abort semantics.

## 5. Implementation-defined and unspecified behavior

- Numeric-to-text formatting for decimal is specified in `standard-library.md` §5.
- Hash map internal layout/order is unspecified and not observable (no iteration in
  v0.1).
- Stack size, default thread stack size, allocator behavior (addresses, reuse),
  diagnostic text, compile-time performance and binary size are implementation-defined
  within resource limits.
- Evaluation order: left-to-right for operands, call arguments, struct field
  initializers and collection literal entries, statement order. No other order is
  guaranteed; programs must not depend on destructor interleavings across threads.
- Module initialization: there is no module-level executable initialization; constants
  are compile-time evaluated. This removes initialization-order questions.

## 6. Conformance and compatibility testing

Every normative rule SHOULD have positive and negative conformance tests keyed by
specification section (header comments in `tests/conformance` planned). A compiler
change that alters acceptance or behaviour must update the spec/changelog and add
regression tests. Alternative implementations must pass the conformance suite;
compatibility of the standard library is tested through the same examples and API
tests.
