# Memory-management alternatives analysis

**Status:** Phase 1 research artifact. This document evaluates candidate memory
architectures against Sushi's requirements before any compiler code is written.

## 1. Requirements

Sushi's memory system must satisfy all of the following:

- **R1 — Memory safety in safe code.** No use-after-free, double-free, dangling
  reference, invalid access, uninitialized read, buffer overflow, or data race.
- **R2 — No tracing garbage collection.** No stop-the-world or concurrent tracing
  collector, and no dependency on a GC runtime.
- **R3 — Automatic and deterministic reclamation.** Programmers do not manually
  allocate/free in safe code; destruction happens at statically known points.
- **R4 — Native performance.** Zero-cost abstractions in the common cases; predictable
  memory layout; stack allocation preferred; no per-operation overhead for ordinary
  borrowing.
- **R5 — Beginner-accessible.** Ordinary programs (strings, lists, structs, error
  handling) must not require lifetime annotations or allocator reasoning.
- **R6 — Cycles and shared data must be expressible safely.** Immutable sharing should
  be cheap; cyclic object graphs must not require `weak`/`unowned` correctness proofs
  from every programmer.
- **R7 — Systems capability.** Deterministic resource cleanup (files, locks), bulk
  allocation, FFI and explicit low-level control behind a clear boundary.
- **R8 — Implementable in a Rust compiler targeting LLVM** with reasonable effort and
  testability.

## 2. Alternative A — Tracing garbage collection

**Examples:** Java, Go, Python (for cycles), JavaScript, C#.

**Mechanism:** unreachable objects are discovered by tracing from roots and reclaimed
later. Moving/generational collectors compact memory and give allocation cheapness in
exchange for pause/concurrency overhead.

**Strengths:** cycles are automatic; no ownership annotations; very ergonomic for
graph-shaped data; mature collectors are remarkably efficient.

**Weaknesses for Sushi:**

- Violates R2 directly.
- Finalizers are not deterministic; resource cleanup still needs explicit scopes.
- Memory overhead, unpredictable pauses and runtime dependency conflict with systems
  programming goals (embedded, OS interfaces, predictable latency).
- FFI and native data layout become harder.

**Verdict: rejected** by a non-negotiable project constraint. Go and Java remain useful
references for tooling, not memory management.

## 3. Alternative B — Universal reference counting (Perceus-style)

**Examples:** Koka (Perceus), Swift (ARC), Objective-C, GStreamer-style manual RC.

**Mechanism:** each heap object carries a count; copies increment, drops decrement and
free at zero. Perceus (Koka) inserts counts automatically, drops eagerly, and reuses
freed allocations when shapes match. Swift's ARC is similar but relies on compiler
optimizations and requires `weak`/`unowned` to break cycles.

**Strengths:**

- Deterministic destruction (R3), automatic (no manual free), no tracing (R2).
- Good fit for immutable functional data and short-lived values; Perceus reuse is
  effective for tree-shaped transformations.

**Weaknesses for Sushi:**

- Cycles leak unless the programmer breaks them with weak references; weak references
  reintroduce use-after-free hazards at runtime.
- Every assignment, argument pass and container operation may adjust counts; atomic
  counting for cross-thread sharing is expensive, non-atomic counting is unsound for
  sharing.
- Unique ownership is not exploited by the type system: a value passed by reference in
  a loop may still be counted unless the optimizer proves uniqueness.
- Hard to give C-compatible deterministic layout/FFI and predictable systems
  performance; explaining counts to beginners is not easier than ownership errors.

**Verdict: rejected as the universal mechanism.** Adopted only for immutable `shared`
values, where copies are genuine sharing and counts replace deep copies.

## 4. Alternative C — Pure ownership and borrowing (Rust-style)

**Examples:** Rust, Pony (reference capabilities differ), Mojo (ownership subset).

**Mechanism:** each value has one owner; assignment/passing moves non-Copy values;
borrows are checked at compile time; lifetimes ensure references do not outlive owners;
unsafe code is explicit. Destructors run at scope exit and on drop.

**Strengths:**

- Zero runtime overhead for the core rules; deterministic destruction; data-race-free
  safe concurrency with `Send`/`Sync`; excellent performance and FFI story.
- Mature proof that R1, R4, R7 are achievable together.

**Weaknesses for Sushi:**

- Cycles require `Rc`/`Arc` plus `RefCell`/`Mutex` or `Weak`, with runtime borrow
  failures and leak-prone graphs.
- Explicit lifetime annotations and sigils hurt readability; borrow-checker errors are
  a known barrier for beginners.
- Shared immutable data (`Arc<T>`) is usable but awkward by default.
- Strict single ownership sometimes forces cloning or index-based workarounds.

**Verdict: adopted as the backbone**, with changes: English syntax, no user-written
lifetimes in v0.1, auto-borrowing at call sites, immutable `shared` values,
arena/generational handles for cycles, and scratch regions for bulk allocation.

## 5. Alternative D — Region-based memory management

**Examples:** Tofte–Talpin regions, MLKit, Cyclone (region annotations), Vale regions.

**Mechanism:** allocations are associated with a region; regions are deallocated in
bulk when their scope ends. Static region inference (or annotations) guarantees that no
reference outlives its region.

**Strengths:**

- Extremely cheap allocation (bump pointer) and deallocation (bulk free).
- Deterministic, no tracing, good locality; naturally handles temporary graphs.
- Full region inference can give automatic memory with no per-object RC.

**Weaknesses for Sushi:**

- Whole-program inference is complex and produces hard error messages; modular
  inference needs effect-like region polymorphism.
- Long-lived data escapes regions and needs another strategy.
- Premature bulk free risks dangling references unless escape rules are strict.

**Verdict: adopted as a scoped, opt-in mechanism** (`within scratch region ... end`)
combined with escape analysis and compiler-enforced no-escape rules, not as the
universal memory strategy. This captures the performance/grammar simplicity while
keeping the type system modular.

## 6. Alternative E — Generational references

**Examples:** Vale, various ECS/arena libraries, WebAssembly table handles.

**Mechanism:** a reference is (index, generation). Every slot or object carries a
generation that is incremented on deallocation/reuse. Each dereference checks the
generation and traps or returns invalid if stale. Vale applies this to references
generally; arenas apply it to handles.

**Strengths:**

- Eliminates use-after-free even for cyclic graphs and manual deallocation, with no
  tracing.
- Simple runtime rule; easy to audit; handles cycles because there is no ownership
  graph among nodes.
- For arenas, handles are small Copy values and checks are a load + compare + branch.

**Weaknesses:**

- Runtime check cost per access (mitigated by hoisting, arenas, and using static
  borrows for traversal within a critical section).
- Does not prevent data races, memory leaks, or logic errors on its own; generations
  can wrap if counters are too narrow.
- As a universal reference representation it adds space and cost to every reference.

**Verdict: adopted for arena handles** (`Handle of T` with generation check; stale
handle yields `none`, never UB). Rejected as the representation of ordinary references,
which remain zero-cost compile-time borrows.

## 7. Alternative F — Linear/affine type systems with manual deallocation

**Examples:** linear Haskell (linear arrows), Idris/QTT linearity, Clean uniqueness,
research languages; partially Rust's affine types.

**Mechanism:** values of linear type must be used exactly once (or at most once for
affine), and a destructor/close operation consumes them. Ownership and move semantics
are special cases; uniqueness enables in-place update.

**Strengths:** strong reasoning for resources and protocols; enables in-place mutation
via uniqueness; good for sessions and file handles.

**Weaknesses:** without automatic drop, every value needs explicit consumption, which
is unacceptable ergonomics for ordinary values; full linearity is notoriously
infectious; combining it with borrowing and higher-order functions is complex.

**Verdict: partially adopted.** Sushi uses affine ownership (moves, at-most-once use
unless borrowed/copied) plus compiler-inserted drops, and uniqueness for mutable
borrows and scratch in-place updates. Full linear types are left as a research option
for protocol states (future ADR), not required in v0.1.

## 8. Summary comparison

| Criterion | A Tracing GC | B Universal RC | C Pure ownership | D Universal regions | E Generational refs | F Linear types |
| --- | --- | --- | --- | --- | --- | --- |
| Safe by construction | Yes | Acyclic only; weak refs risky | Yes (safe subset) | Yes if escape-checked | Yes (checked at runtime) | Yes |
| Deterministic destruction | No | Yes | Yes | Region-end batch only | Manual/arena drop | Only if explicit |
| No GC | Fails | Yes | Yes | Yes | Yes | Yes |
| Cycles | Easy | Leak without weak | Hard | Yes inside region | Yes in arena | Hard |
| Runtime overhead (ordinary use) | Medium–high | Per copy/drop, atomic when shared | Near zero | Very low in region | Per access if universal | Near zero |
| Memory overhead | Medium | Count per object | Minimal | Very low in region | Index+generation | Minimal |
| Compile-time complexity | Low | Medium | High | Very high (inference) | Medium | Very high |
| Beginner ergonomics | High | Medium | Low–medium | Medium | Medium | Low |
| FFI / systems fit | Poor | Medium | Excellent | Good | Good | Good |
| Implementation effort in Sushi | N/A (forbidden) | Medium | High | Very high | Medium | Very high |

## 9. Proposed hybrid: OBRRSG

**Owned values + Borrows + Regions + shared RC + Generational handles** ("OBRRSG",
informally the *Sushi memory model*):

| Data pattern | Mechanism | Runtime cost | Determinism |
| --- | --- | --- | --- |
| Primitives, small records, fixed arrays | Stack/inline values; `Copy` duplicates bits | None | Scope exit |
| Owned heap values (text, list, map, box, dynamic data) | Unique ownership, moves, compiler-inserted drop | Allocation/free only; moves are pointer-sized for heap handles | Drop at scope exit / move point |
| Temporary access to values | `borrowed T` / `changing T` with non-lexical lifetime inference | None (erased; may become pointer or be optimized away) | Compile-time only |
| Temporary bulk allocations | `within scratch region ... end`; bump allocator | Bump pointer; bulk free | Region end |
| Immutable data shared across owners/threads | `shared T` with reference count; atomic when sent across threads | Count increment/decrement on clone/drop; immutable access pays no per-access count | Last handle drop |
| Cyclic graphs / stable-address nodes | `Arena of T` + `Handle of T` (index + generation) | Generation check per access; bump/slot allocation | Arena drop; stale handles return `none` |
| FFI, raw memory, unchecked operations | `raw pointer to T`, `unsafe`, `external` | Programmer-controlled | Programmer-controlled; UB possible inside `unsafe` |

### Why this combination

- The **common case** (owned values, function parameters, structs, loops) uses
  compile-time ownership and borrows: zero runtime bookkeeping, stack allocation
  whenever escape analysis proves it safe.
- **Sharing without mutation** is the only case where reference counting is needed. By
  forbidding mutation through `shared`, shared graphs are built only by references to
  already-existing immutable data, so reference cycles cannot be created in safe code.
- **Cycles** therefore require an arena. The arena owns all nodes, so dropping the
  arena frees the cycle; handles carry generations, so a removed node can never be
  accessed through a stale handle.
- **Bulk temporary allocation** uses lexical scratch regions rather than whole-program
  region inference. The rule "no region-allocated value escapes" is local and
  teachable, and gives bump-allocation performance for parsers, serializers, and graph
  algorithms.
- **Shared mutable state** is not allowed through ownership tricks. It requires
  synchronization primitives (`Lock of T`, channels) whose safety is provided by the
  runtime/library and whose `sendable`/`shareable` properties are checked at compile
  time.

### Guarantees and non-guarantees

Guaranteed in safe code:

- No use-after-free, double-free, dangling reference, invalid dereference, buffer
  overflow, uninitialized read, or data race.
- Deterministic destruction of owned values at statically defined points.
- Shared immutable values are freed when the last handle drops.
- Stale arena handles never dereference freed slots; access returns `none`.
- Runtime bounds checks, null-free types, and defined integer overflow (wrapping) mean
  memory-unsafe behaviour cannot arise from safe arithmetic.

Not guaranteed:

- Zero allocations for arbitrary dynamic programs.
- Zero reference-count overhead for programs that share immutable values heavily.
- No leaks of arena entries: arenas hold values until removed or the arena drops;
  removing cyclic nodes may leave unreachable nodes in the arena until explicit removal
  or arena destruction.
- Deadlock freedom, termination, or absence of logic errors.
- Any guarantee inside `unsafe` blocks or for faulty `external` declarations.

## 10. Per-value size and layout sketch (target)

| Type | Representation |
| --- | --- |
| `whole number`, `natural number`, `decimal`, `truth` | 8 bytes (bool 1 byte plus padding where stored) |
| `small whole number` | 4 bytes |
| `byte` | 1 byte |
| `text` | owned pointer + length + capacity (24 bytes on 64-bit) |
| `list of T` | owned pointer + length + capacity (24 bytes) |
| `map from K to V` | owned hash-table handle |
| `array of T with N` | N × size(T), inline |
| `box of T` | single non-null owned pointer |
| `shared T` | non-null pointer to control block (strong + weak counts + value) |
| `Handle of T` | index (u32) + generation (u32), 8 bytes, Copy |
| `Arena of T` | owned slab storage with generations |
| `borrowed T`, `changing T` | non-null pointer in compiled code; optimized to value/inlined when non-escaping |
| closure value | function pointer + environment pointer (owned) |
| `option of T` | tagged union with niche optimization for pointer-like payloads where sound |

These layouts are implementation targets, not ABI guarantees, except for FFI-safe
types defined in the FFI specification.
