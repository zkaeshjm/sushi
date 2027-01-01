# M20 Text Runtime Architecture

## Status and scope

This document defines the M20 native Text ABI and ownership contract. It does
not add closure escape analysis or any M19.6/M19.7 behavior. Text remains a
single opaque pointer in SIR and LLVM; this ABI changes what that pointer
references, not its register or aggregate width.

The design is not considered complete until runtime, compiler, collection,
documentation, and native execution tests agree with it. LLVM IR generation
alone is not native execution evidence.

## Representation

A Text value is a non-null pointer to an immutable allocation:

```text
offset 0: u64 tagged byte length
offset 8: exactly `length` bytes of valid UTF-8
```

The high bit of the little-endian 64-bit length word marks an immortal static
literal. The lower 63 bits contain the byte length. Dynamic values have the
high bit clear and are uniquely owned. The maximum representable length is
`2^63 - 1`, additionally bounded by the target allocator's maximum `Layout`.
The supported native target is currently x86_64 System V.

The object header is 8-byte aligned and the payload begins at byte offset 8.
The SIR/LLVM type remains `ptr` and therefore remains pointer-sized and
pointer-aligned in `DataLayout`. No NUL terminator is stored or required.

### Static literals

LLVM emits each source literal as a private, immutable global containing the
tagged length followed by its UTF-8 bytes. Empty literals still have a valid
header and a non-null object address. Literal values are immortal; dropping
one is a valid no-op. The compiler must not use a literal's storage as an
owned dynamic allocation.

### Dynamic values

Runtime constructors allocate exactly `8 + length` bytes with alignment 8,
write an untagged length, then copy the bytes. Empty dynamic Text still owns an
8-byte allocation. Allocation/layout overflow and allocation failure use the
runtime's existing explicit abort policy; no invalid or success-shaped
fallback value is returned.

Every runtime-produced Text is valid UTF-8. Operations validate object
metadata and UTF-8 before interpreting bytes. An invalid runtime input is a
runtime error, not a truncated string or lossy conversion. Embedded NUL is an
ordinary byte in the payload and has no terminator semantics.

## Ownership operations

Text is non-Copy. SIR `TextClone` performs a deep allocation and byte copy;
moving a Text transfers its pointer and invalidates the source place. SIR
`TextDrop` consumes one owned Text value. It reads the header, does nothing
for an immortal literal, and otherwise reconstructs the exact allocation
layout and deallocates it. A borrowed Text is never dropped by the borrower.
Dropping null, corrupt, already-freed, or otherwise invalid owned handles is
outside the unsafe runtime ABI contract.

The verifier rejects generic `Copy` of Text, use of a dropped value as a
`TextClone` source, and a second `TextDrop` of the same owned SIR value. It
does not perform general use-after-drop analysis for every SIR operand.
Text values passed as owned arguments or returned from functions transfer
ownership according to their SIR signature and call-site lowering.
Borrowed/changing parameters continue to use the existing view rules.

Lowering tracks owned Text expression temporaries: intermediate owned values
are dropped after their last use, borrowed values are not registered as owned
temporaries, and a result being moved into a slot, argument, or return is
removed from temporary cleanup. Temporary cleanup must also run on supported
early-return paths. Locals and aggregate fields use the existing drop-flag and
generated cleanup-glue machinery.

## Runtime API and function-value ABI

LLVM passes Text handles as opaque `ptr` values. Runtime operations use the
header length rather than C-string functions:

- construction from a pointer and byte length;
- clone and drop;
- byte length and byte access for runtime operations;
- concatenation, equality, ordering, hashing, and display;
- existing numeric/truth-to-Text conversions.

The exact exported symbols and declarations must match between the runtime and
LLVM backend. Text collection callbacks use the same Text clone/drop
operations; Text-containing List, Map, structure, choice, and closure capture
values therefore retain concrete recursive cleanup.

Rust functions exported through C ABI that dereference caller-provided pointers
or invoke caller-provided callbacks are `unsafe extern "C"` and document their
pointer, allocation, aliasing, ownership, and callback preconditions. The
compiler-generated C ABI declarations retain their symbol names and machine
calling convention. No separate safe Rust-facing constructor is exposed;
Rust callers of pointer-based construction use the same unsafe contract.

No implicit conversion to or from NUL-terminated C strings is part of this
ABI. Explicit foreign-function text interop is outside M20.

## Cleanup and failure behavior

Runtime drop glue for Text must be called before the containing allocation is
freed. List and Map callbacks drop every live element/entry exactly once;
their existing moved-slot/tombstone behavior remains authoritative for
whether a value is live. Generated aggregate cleanup follows concrete field
types. Closure environment cleanup remains governed by the existing M19.5
environment lifecycle and is not a new escape/lifetime analysis.

Partially initialized aggregate and closure cleanup continues to use existing
initialization/drop flags. Zero-sized values still undergo their language-level
initialization and ownership transitions even though LLVM may represent their
storage as `zeroinitializer`; a zero-sized type with no destructor has no
runtime drop call. Text itself is non-zero-sized.

## Compatibility and validation

The change preserves the pointer-sized Text LLVM type and the exported
function calling convention, but changes the meaning of runtime Text pointers.
All callers must be rebuilt together; old C-string handles are not ABI
compatible. The runtime and compiler are versioned and linked as one Sushi
toolchain, so mixed old/new artifacts are unsupported.

Validation includes runtime tests for embedded NUL, UTF-8, empty values,
clone independence and drop; SIR verifier tests for ownership; lowerer tests
for temporary and slot cleanup; LLVM IR checks for literal layout and runtime
calls; collection and aggregate cleanup tests; and native executable tests
with LLVM 18. An unavailable native toolchain must be reported as a limitation
and must not be represented as a passing native test.
