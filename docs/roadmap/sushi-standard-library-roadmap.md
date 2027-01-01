# Sushi standard-library roadmap

**Status date:** 2027-01-01

**Current state:** specification and synthesized HIR interfaces exist; the
`standard-library/` source and binding directories are placeholders. This document
sequences implementation; it does not add library code.

## Invariants

- A synthesized signature is not evidence that a function is linkable or executable.
- Every public module function needs source/runtime implementation, ABI ownership
  documentation, positive and negative tests, and at least one execution test on each
  claimed platform.
- Resource-returning APIs must define cleanup on success, failure, replacement,
  early return, and cancellation/termination paths where applicable.
- Fix the core text representation and clone/drop defects before building public text,
  filesystem, map-key, or parsing APIs on them.
- Keep runtime primitives small and expose safe, typed Sushi wrappers; unsafe C
  pointer contracts must not leak into the safe language surface.

## Recommended order

### 1. Core values and contracts

Stabilize `Cloneable`, `Equal`, `Ordered`, `Displayable`, `Cleanup`, numeric
contracts, `Problem`, options/results, and text ownership. The language currently
knows many interfaces through `sushi-hir::standard_modules()` and built-in type
rules. Decide which are compiler intrinsics and which must have source definitions;
avoid duplicate or mismatched contracts.

**Gate:** text supports length-aware UTF-8 and U+0000; clone/drop are correct; equality,
ordering and hashing agree; generic bounds resolve to implementations that link.

### 2. Collections adapters

The compiler/runtime already lower documented List and Map operations. Add source
helpers beyond compiler-known methods, with tests for non-Copy and nested elements,
replacement, removal, early exit, map key laws, text keys, and exact cleanup. Do not
reimplement compiler intrinsics as wrappers without a clear API boundary.

### 3. Mathematics and strings

Implement the specified numeric helpers and the `strings` module, including UTF-8
character-vs-byte behavior. Test empty text, embedded NUL, multi-byte scalars,
invalid parse input, overflow and allocation failure. Keep formatting and parsing
semantics locale-independent and specified.

### 4. Filesystem

Implement result-based operations with explicit encoding, path and error contracts.
Ensure file handles and buffers are cleaned up across all exits. Test missing paths,
permissions, empty files, Unicode paths where supported, and temporary-directory
isolation.

### 5. Threads, synchronization, channels

Implement only after `Sendable`/`Shareable` checks and memory primitives have
conformance coverage. Test thread startup/join, panic/failure policy, lock lifetime,
channel close, sender clones, blocked receivers, and destruction across threads.
Deadlock remains possible and should be documented; do not claim async support.

### 6. Networking

Implement TCP APIs with result-based errors, shutdown and resource cleanup. Use
loopback tests with timeouts and deterministic port allocation; keep external network
access out of routine test jobs.

### 7. Packaging and docs

Ship module sources/bindings in a versioned layout; test the installed package rather
than repository-local paths. Generate the reference from normative declarations and
doc comments, add examples/doctests, and make every module's supported OS scope clear.

## Initial module inventory

The synthesized interfaces currently name mathematics, strings, filesystem,
networking, threads, synchronization/locks, channels, and arenas, alongside core and
collections operations. The source placeholder README groups them as `core`,
`collections`, `mathematics`, `filesystem`, `networking`, and `text`. Confirm and
publish the exact module namespace before stabilizing package compatibility.

`shared`, arenas, locks and channels also depend on memory/concurrency runtime work;
their signatures alone are not a readiness signal. See
[`architecture/roadmap.md`](../../architecture/roadmap.md) Phase 6 and the
[missing-features inventory](../audit/sushi-missing-features.md).
