# Sushi Language Specification — Overview

**Version:** 0.1-draft (Phase 1, 2026-12-27)
**Status:** Normative specification for the v0.1 language; the compiler does not exist
yet. Where this specification and a future implementation disagree, this
specification is the authority and the implementation is defective.

## 1. Scope and conformance

This specification defines:

- the lexical structure and grammar of Sushi source files;
- static semantics: name resolution, typing, ownership, borrowing, concurrency
  properties, exhaustiveness and definite initialization;
- dynamic semantics: evaluation order, memory allocation/destruction, traps and
  program startup;
- the required standard-library interfaces (core prelude, filesystem, networking,
  threads, synchronization, channels, arenas, strings, mathematics);
- the safety guarantees for safe code and the undefined-behaviour policy for unsafe
  code and FFI;
- the compatibility and versioning policy.

A conforming implementation MUST accept every valid program defined here (subject to
resource limits) and reject every invalid program with a diagnostic; it MAY provide
additional tooling, warnings, optimizations and extensions only when they do not
change the meaning of specified programs. A program that has no lexical, syntactic or
static error has a defined meaning unless it enters `unsafe`/FFI or a trap occurs.

Keywords in this document: **MUST**, **MUST NOT**, **SHOULD** and **MAY** are used in
their conventional normative sense.

## 2. Design philosophy

1. **Readable precision.** Programs use a controlled English: keyword-led statements,
   `end`-closed blocks, word operators. Readability never comes at the cost of
   ambiguity; the grammar is formal (EBNF in `grammar.ebnf`).
2. **Safety without a collector.** Safe code cannot cause undefined behaviour,
   including use-after-free, dangling references, buffer overflows, uninitialized
   reads and data races. Memory is reclaimed deterministically without tracing GC.
3. **Performance by construction.** Values are inline/stack-allocated when possible;
   ownership moves are pointer-sized; borrows have no runtime representation; generics
   are monomorphized; the compiler targets LLVM with standard optimization, LTO and
   debug information.
4. **One obvious way.** One spelling per construct; explicit implementation of
   contracts; explicit optionals and results; no implicit conversions except literal
   adoption and documented borrow/deref coercions.
5. **Beginner accessibility, expert control.** Ordinary code does not mention
   lifetimes, allocators or pointers. Experts can use scratch regions, `shared` data,
   arenas, and `unsafe`/FFI when needed, with documented costs and guarantees.
6. **Honest limits.** Every guarantee is scoped; unsafe code, traps, leaks, deadlocks
   and resource limits are documented rather than hand-waved.

## 3. A first program

```
define main giving nothing
    remember name as text = "world"
    show "hello, " joined with name
end
```

Compilation model: a root source file defines `main`; imported modules are separate
`.sushi` files; the program is compiled ahead of time to a native executable linked
with the Sushi runtime. There is no interpreter, bytecode VM or garbage collector.

## 4. Program structure

- **Files and modules:** one file is one module; top-level declarations are private by
  default and exported with `public`. `use module name [from "path.sushi"] [as alias]`
  imports a standard-library module or a relative file. Imports are acyclic.
- **Top-level declarations:** functions (`define`), structures (`define structure`),
  choices (`define choice`), contracts (`define contract`), implementations
  (`implement Contract for Type`), constants (`constant`), imports (`use module`), and
  external functions (`external "symbol" function`).
- **Statements and blocks:** blocks are sequences of statements terminated by `end`.
  Statements are `remember`, `set`, `show`, `give back`, `when`, `repeat`, `inspect`,
  `attempt`, `within scratch region`, `unsafe`, `stop repeating`, `continue repeating`,
  `store` (unsafe only), or an expression of type `nothing`.
- **Entry point:** `main` in the root module, with one of the signatures below:
  - `define main giving nothing` — exit status 0 on normal return;
  - `define main giving whole number` — low 8 bits of the value are the POSIX exit
    status (other bits are ignored);
  - `define main giving result of nothing or Problem` — `success(nothing)` exits 0;
    `failure(p)` prints `p.message` to standard error and exits 1.

## 5. Types at a glance

| Type | Meaning |
| --- | --- |
| `whole number` | signed 64-bit integer (i64) |
| `natural number` | unsigned 64-bit integer (u64); sizes, indices, counts |
| `small whole number` | signed 32-bit integer (i32) |
| `byte` | unsigned 8-bit integer (u8) |
| `decimal` | IEEE-754 binary64 |
| `truth` | Boolean `true`/`false` |
| `text` | owned immutable-length UTF-8 string (mutable variable binding, immutable contents unless replaced) |
| `nothing` | unit type, sole value `nothing` |
| `list of T` | growable owned sequence |
| `map from K to V` | owned hash map |
| `array of T with N` | fixed-size inline array, `N` a compile-time `natural number` |
| `box of T` | owned heap allocation holding one `T` (recursion indirection) |
| `option of T` | `some(T)` or `none` |
| `result of T or E` | `success(T)` or `failure(E)` |
| `function from (A, ...) to R` | function/closure value |
| `shared T` | reference-counted immutable shared value |
| `borrowed T` / `changing T` | non-owning read-only / exclusive view |
| `raw pointer to T` | unchecked pointer, unsafe/FFI only |
| user `structure` / `choice` | nominal product / tagged-union types |

`Copy` values (scalars, handles, arrays and aggregates of Copy fields without
`Cleanup`) are duplicated on use. All other values are **owned** and are **moved** by
default; use `borrowed`/`changing` parameters to lend, `shared T` or `clone(x)` to
share/duplicate. No null; absence is `option`. No exceptions; failure is `result`.
Arithmetic on fixed-width integers wraps (two's complement); division by zero and
out-of-bounds indexing trap.

## 6. Memory, resources and concurrency in brief

- **Ownership and drops:** every non-Copy value has one owner. When the owner goes out
  of scope the value is dropped: `Cleanup.clean_up` runs (if implemented), then fields
  and owned storage are released, deterministically. Dropped values are invalid;
  using a moved value is a compile-time error.
- **Borrows:** `borrowed T` allows many readers; `changing T` allows one exclusive
  reader/writer. Temporary borrows end after their call; a stored borrowed result is
  retained through its local scope. Borrowed views may not outlive or conflict with
  their owner. Borrows are inferred at call sites and never
  appear in struct fields or closure captures.
- **Scratch regions:** `within scratch region ... end` allocates region-owned values in
  a bump allocator, runs their destructors at the end, then frees the region. No
  region-allocated value may escape.
- **Shared immutable data:** `shared T` is reference counted (atomically when crossing
  threads). It never permits mutation in safe code, so safe code cannot create
  reference cycles in `shared` values.
- **Cycles:** use `Arena of T` + `Handle of T` from the `arenas` module. Handles carry
  a generation; stale handles yield `none`/`false`, never memory access.
- **Concurrency:** OS threads via `threads.start` with closures whose captures are
  `sendable`; synchronization via `Lock of T` + `with_lock`, and typed channels from
  `channels`. Borrowed views and raw pointers are never sendable. Safe code has no data
  races. Deadlocks are possible and not prevented.
- **Unsafe:** `unsafe ... end` and `external "symbol" function ...` are the only places
  for raw pointers and C calls. Undefined behaviour is confined to these boundaries.

## 7. Specification map

| File | Contents |
| --- | --- |
| `lexical-rules.md` | source encoding, comments, identifiers, literals, reserved words, lexical errors |
| `grammar.ebnf` | complete context-free grammar and precedence |
| `type-system.md` | types, inference, contracts, generics, overloading, const evaluation |
| `ownership.md` | places, moves, drops, borrows, lifetimes, regions, closure captures |
| `memory-model.md` | runtimes objects, layout, allocators, shared/arena semantics, safety guarantees |
| `concurrency.md` | threads, sendable/shareable, locks, channels, memory ordering |
| `error-handling.md` | option/result, `attempt`, traps, error APIs |
| `standard-library.md` | prelude, core contracts, modules and interfaces |
| `undefined-behavior.md` | UB policy, unsafe contract, FFI rules, what is *not* UB |
| `compatibility.md` | v0.1 limits, stability and versioning policy |

Architecture rationale and rejected alternatives are in `architecture/`; they are not
normative for program validity.
