# Language comparison: C, C++, Rust, Go, Python, Java, Swift, Vale and Koka

**Status:** Phase 1 research artifact. Facts reflect the languages as of 2026 and are
stated qualitatively; no performance numbers are claimed in this document.

## 1. Purpose

Sushi aims to combine five properties that are rarely found together:

1. an English-like, formally unambiguous surface syntax;
2. static typing with strong inference and no implicit unsafe conversions;
3. native-code performance in the class of Rust and C++;
4. memory safety without a tracing collector and with deterministic destruction;
5. ordinary programs that do not require manual lifetime annotation.

This comparison identifies what each reference language gets right, what it gives up,
and which mechanism Sushi borrows or deliberately rejects.

## 2. Comparison matrix

| Language | Surface syntax | Type system | Memory management | Concurrency safety | Error model | Typical performance profile | Key lesson for Sushi |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **C** | Terse, punctuation-heavy, preprocessor | Weak static; implicit conversions; no generics | Manual `malloc`/`free`; stack objects | Data races are UB; atomics in language | Return codes, `errno` | Excellent, predictable, little runtime | Proof that low overhead is possible; proof that manual memory and UB are unacceptable defaults |
| **C++** | Very large, punctuation-heavy | Strong-ish static; templates, overloads, many implicit conversions | Manual + RAII + smart pointers; optional tracing GC removed | Data races are UB; atomics, mutexes | Exceptions and error codes | Excellent; abstractions can be zero-cost | RAII/deterministic destruction and move semantics work; complexity and implicit conversions are cautionary |
| **Rust** | Punctuation-heavy (`&`, `<>`, `::`, `?`, macros) | Strong static; Hindley–Milner-style inference, traits, lifetimes | Ownership, moves, compile-time borrow checking; no GC; `Rc`/`Arc`; `unsafe` | `Send`/`Sync` checked at compile time; data-race-free safe code | `Result<T, E>` with `?`; panics | Excellent, comparable to C/C++ on many workloads | Closest memory/safety model; syntax and lifetime learning curve are the gap Sushi targets |
| **Go** | Small, clean, braces, no generics until recently | Static, structural interfaces, limited generics | Concurrent tracing GC; escape analysis; no deterministic destructors | Goroutines/channels; races remain possible in shared memory | Explicit `error` values; `panic`/`recover` | Good, but GC and runtime add overhead and latency spikes | Simple concurrency and tooling are strengths; tracing GC violates Sushi's constraints |
| **Python** | Indentation-based, very readable, dynamic | Dynamic, optional gradual typing | Reference counting plus tracing cycle collector | GIL historically; free-threaded builds evolving; races possible | Exceptions | Slow for native compute relative to compiled languages | Demonstrates readability matters; dynamic typing and GC are not acceptable for Sushi |
| **Java** | Braces, verbose OO, annotations | Static nominal OO, generics via erasure | Tracing GC (multiple collectors) | `synchronized`, `java.util.concurrent`; data races possible | Exceptions | Good JIT performance, but startup and memory footprint cost | Mature tooling; tracing GC and JVM startup are the costs Sushi avoids |
| **Swift** | Modern, braces, readable, optionals | Static, protocols, generics, value/reference split | ARC (atomic/non-atomic refcounts; deterministic for acyclic graphs); cycles need `weak`/`unowned` | Actors and `Sendable`; strict checking evolving | `throws`/`try`, `Result`, optionals | Good, close to native; ARC traffic can be optimized but remains | Value semantics, optionals, protocol-oriented generics are good models; cycles and ARC overhead are lessons |
| **Vale** | Modern, C/Rust-like | Static, generics, ownership/constraint-based | Hybrid: generational references, regions, ownership (research) | Single-threaded focus historically; concurrency model still evolving | Result-like | Research prototype; overhead depends on memory strategy | Generational references make stale-handle detection safe and practical for cycles; tooling/maturity risk is high |
| **Koka** | Functional, ML-like, effect handlers | Strong static, row-polymorphic effects, inference | Perceus reference counting with reuse; no tracing GC | Effects can model concurrency; runtime support | `result`/exceptions via effects | Good functional performance; RC operations per value unless optimized | Compiler-inferred RC with reuse shows automatic memory without GC; functional syntax and RC traffic are trade-offs |

## 3. Per-language analysis

### 3.1 C

C is the baseline for predictable native performance and direct machine control. It is
also the clearest catalogue of what Sushi must prevent: use-after-free, double-free,
buffer overflows, uninitialized reads, integer-related undefined behaviour, and data
races are all possible in ordinary code. C's syntax is compact but not self-explanatory,
and its declaration syntax (especially function pointers and arrays) is a barrier for
beginners.

**Adopted:** ahead-of-time native compilation, explicit width integer types, FFI as an
explicit boundary, manual control quarantined in unsafe code.

**Rejected:** manual allocation in safe code, implicit numeric conversions, undefined
behaviour in safe code, punctuation-driven statement syntax.

### 3.2 C++

C++ proves that deterministic destruction (RAII) and move semantics can coexist with
high performance. Smart pointers and containers remove most manual memory management.
However, the language is enormous, has many interacting subtyping and conversion rules,
and still permits memory unsafety and data races in ordinary code. Template error
messages and build complexity are widely reported pain points.

**Adopted:** deterministic destruction via destructors, move semantics, zero-cost
generic programming through monomorphization, operator overloading under strict rules.

**Rejected:** implicit conversions, multiple inheritance, manual memory in safe code,
unchecked templates, exceptions as the primary error mechanism.

### 3.3 Rust

Rust is the primary reference for Sushi's memory model. Ownership, affine move
semantics, non-lexical lifetimes, borrow checking, `Send`/`Sync`, and RAII provide
memory and data-race safety without a collector, at native speed. The costs are
well-documented: sigils (`&`, `&mut`, `<>`, `::`, `?`), lifetime annotations, macro
syntax, and a steep learning curve.

Sushi's differences are deliberate:

- No lifetime parameter syntax in v0.1; elision rules plus non-lexical lifetime
  inference cover the common cases, and types that need explicit lifetimes are kept out
  of ordinary code.
- Ownership errors are reported in the same controlled-English vocabulary as the source.
- Shared immutable data uses an explicit `shared T` type with reference counting instead
  of `Rc`/`Arc` spelling; safe code cannot mutate through it, so cycles are impossible.
- Cycles are represented with arena-allocated nodes and generation-checked handles.
- Scoped scratch regions are first-class syntax, not a library pattern.
- No user-defined macros in v0.1; compile-time evaluation uses `constant`.

### 3.4 Go

Go's strengths are fast compiles, simple tooling, readable code, and a concurrency
model that is easy to start with. Its tracing GC is efficient but still introduces stop
work, memory overhead and unpredictable latency; finalizers are not deterministic
destruction. Go's simplicity is partly achieved by omitting generics for years and by
allowing nil and data races.

**Adopted:** cohesive tooling (build, format, test, package), channels, a single
obvious formatting style, fast incremental compiler design as a goal.

**Rejected:** tracing GC, nil pointers, unsynchronized shared mutation, implicit
interfaces; Sushi contracts are explicit `implement` declarations so method resolution
and error messages stay predictable.

### 3.5 Python

Python is the benchmark for approachability: readable names, minimal punctuation,
indentation, a REPL, and an enormous ecosystem. Those benefits come with dynamic typing,
exceptions for control flow, the GIL's historical limits, and interpreter overhead for
compute-heavy work.

**Adopted:** English keywords, optional type annotations where inference suffices,
error messages written for learners, a formatter with no configuration, a documentation
generator and a package manager from the start.

**Rejected:** dynamic typing, indentation-sensitive blocks (Sushi uses explicit `end`),
exceptions, tracing collection.

### 3.6 Java

Java brought garbage collection, a large standard library, and strong tooling to the
mainstream. Generics are erased, startup is slow compared with native executables,
memory overhead is significant, and deterministic resource cleanup requires
try-with-resources. Data races remain possible on shared fields.

**Adopted:** nominal interfaces with explicit implementation, a documented standard
library, tooling as part of the language project.

**Rejected:** tracing GC, JVM dependency, type erasure, implicit null, checked
exceptions.

### 3.7 Swift

Swift shows that a modern language can pair readability with strong static typing and
native performance. Value types with copy-on-write, optionals, `throws`, protocols and
generics produce expressive code. Automatic Reference Counting gives deterministic
destruction for acyclic objects, but cycles require `weak`/`unowned` annotations and
remain a common bug source; ARC also inserts retain/release traffic, mitigated by
optimizations.

**Adopted:** optionals as ordinary generic values, value semantics as the default,
protocol-like contracts, error propagation that is visible but not noisy.

**Rejected:** ARC as the universal ownership strategy (too costly for a systems
language and cycles still need special handling); Sushi uses move semantics and static
borrows for owned data, and restricts reference counting to `shared` immutable values.

### 3.8 Vale

Vale is the closest research project to Sushi's intended memory model. Its generational
references make dangling references impossible by checking a generation counter at
runtime; regions and ownership modes can avoid or amortize those checks. This is the
key idea Sushi adopts for cyclic object graphs and arena storage. Vale is experimental:
the language, tooling and concurrency story are not yet stable, and runtime generation
checks are not free.

**Adopted:** generational handles for cycles and arenas, with stale-handle detection
returning `none` rather than causing undefined behaviour.

**Rejected:** making generational references the universal representation of all
references. Sushi uses compile-time borrows for ordinary references and pays for
generation checks only in arenas.

### 3.9 Koka

Koka is a research language built around algebraic effects and Perceus, a
compiler-directed reference-counting scheme that reclaims values deterministically,
supports reuse of allocations, and avoids tracing GC. Perceus is a serious existence
proof that automatic memory management need not be tracing.

**Adopted:** the idea of compiler-generated reference-count operations with reuse for
shared immutable data; deterministic destruction as a semantic guarantee.

**Rejected:** universal reference counting for every value (traffic and atomicity costs
in systems code), functional-only syntax, algebraic effect handlers in v0.1 (Sushi
keeps explicit error results and a conventional statement language).

## 4. Recurring trade-offs and Sushi's position

| Tension | Common resolutions | Sushi v0.1 position |
| --- | --- | --- |
| Safety vs control | C/C++ choose control; Java/Go choose safety with GC; Rust tries both | Safe by default; low-level control only in `unsafe` and `external` |
| Automatic memory vs determinism | Tracing GC is automatic but non-deterministic; RAII/ARC are deterministic | Deterministic ownership + regions + immutable RC + arena handles; no tracing GC |
| Simplicity vs expressiveness | Go and Python simplify; C++ and Rust add power | Small orthogonal core grammar; generics, contracts, pattern matching as structured features |
| Readability vs conciseness | Python wins readability; Rust/C++ favour concise symbols | English keywords and `end` blocks; no semicolons; brackets/parentheses only where needed |
| Concurrency safety vs ease | Go makes spawning easy but allows races; Rust checks data races | `sendable`/`shareable` checking on `threads.start` and `shared`; locks and channels in std |

## 5. Gaps found in existing languages

1. **No widely used native language combines English-like syntax with Rust-class
   memory safety.** Python-like languages are dynamic or interpreted; Rust-like
   languages are punctuation-heavy.
2. **Deterministic destruction without a collector is usually all-or-nothing.**
   Rust has no easy cycles; Swift has ARC everywhere with cycle annotations; Koka
   counts everything. A hybrid that chooses the cheapest safe strategy per pattern is
   missing from production languages.
3. **Generational references are validated in research (Vale) but rarely integrated
   with a full ownership, generics and contracts language.** Sushi integrates them as
   a scoped, opt-in arena mechanism.
4. **Error messages are an afterthought.** Sushi treats diagnostics as a specified
   subsystem, with source spans, error codes, and suggested fixes from Phase 2.
5. **Borrow checking is rarely taught well.** Sushi keeps lifetime parameters out of
   v0.1 user code and uses elision plus flow-sensitive inference, at the cost of
   expressiveness documented in `specification/compatibility.md`.

## 6. Conclusions for the design

- Adopt ownership/move semantics and borrow checking (Rust) as the backbone.
- Adopt deterministic destructors and RAII ordering (C++/Rust/Swift).
- Use reference counting only for immutable sharing (Swift/Perceus lessons), which
  removes the cycle problem from safe code.
- Use generational handles inside arenas for cycles (Vale), with explicit runtime
  checks and no possibility of use-after-free.
- Use scoped regions for temporary bulk allocation (region inference research).
- Reject tracing GC, exceptions, implicit null, implicit numeric conversions and
  implicit interfaces.
- Keep the surface syntax consistent, keyword-led and formally specified, with English
  diagnostics and no semicolon/brace noise.

The quantitative decision behind the memory architecture is in
`architecture/research/decision-matrix.md`.
