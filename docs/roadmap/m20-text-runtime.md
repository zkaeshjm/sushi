# M20: Length-Aware Native Text

## Goal

Replace the native backend's NUL-terminated Text implementation with a
length-aware, UTF-8-preserving, ownership-safe representation. Keep Text
pointer-sized in SIR/LLVM, wire deep clone and deterministic cleanup through
temporaries, locals, aggregates, closures, and collections, and make unsafe
Rust runtime entry points explicit.

See [M20 Text Runtime Architecture](../design/m20-text-runtime-architecture.md)
for the ABI and ownership contract.

## Scope

Included:

- a tagged-length object header for static literals and uniquely-owned dynamic
  values;
- embedded-NUL-safe length, equality, ordering, hashing, concatenation,
  conversion, display, clone, and drop operations;
- SIR ownership-aware Text clone/drop operations and verifier checks;
- deterministic expression-temporary cleanup and recursive Text-containing
  aggregate/collection cleanup;
- Rust C-ABI pointer/callback safety contracts;
- runtime, verifier, lowerer, LLVM, driver, and native execution tests;
- specification and architecture/status documentation.

Explicitly excluded:

- general closure escape analysis or escaping-closure lifetime inference;
- closure feature work assigned to M19.6/M19.7;
- shared or mutable captures, new closure traits or syntax;
- new collection structures, garbage collection, or reference counting;
- broader platform backends or unrelated optimization.

## Completion gates

M20 can be marked complete only after:

1. Runtime and LLVM declarations implement the documented object ABI.
2. Text is non-Copy, cloning is deep, and each owned value is dropped exactly
   once on normal and supported early-exit paths.
3. Text-containing aggregates and List/Map callbacks invoke concrete clone
   and drop glue.
4. Unsafe pointer/callback entry points document and enforce their contracts.
5. Formatting, affected-crate Clippy, focused tests, and the workspace suite
   have recorded exact results.
6. Generated native executables run successfully with LLVM 18 for the focused
   text/ownership cases.

If LLVM 18 tools or libraries are unavailable, native execution remains
unverified and the milestone verdict must be PARTIAL.

## Current audit status

The length-tagged ABI, Text clone/drop instructions, lowerer cleanup, collection
callbacks and `Problem` cloning are implemented. Focused runtime, SIR ownership,
LLVM-text and driver tests pass. `cargo fmt --all -- --check` and strict Clippy
for the affected crates pass.

The full workspace run reports 279 passed, 29 failed and 7 ignored. All 29
failures are native-execution tests blocked by the missing LLVM 18 `llc`; the
installed LLVM 18.1.3 shared library is not enough to build an executable. The
new embedded-NUL/clone/join native execution test is ignored and was not run.
Therefore M20 is **PARTIAL**, not complete.
