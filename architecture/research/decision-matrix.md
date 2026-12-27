# Decision matrix: selecting the memory architecture

**Status:** Phase 1 research artifact supporting ADR-0002.
**Important:** every score below is a documented engineering judgement made during
design review. No benchmark has been run, and no score is a measurement. Scores use a
1–5 scale (5 = best). Half points are used where a mechanism is strong in most cases
but has a known cost in others.

## 1. Hard constraints (veto rules)

A candidate is rejected regardless of score if it violates any of these:

| ID | Constraint | Source |
| --- | --- | --- |
| H1 | No tracing garbage collection in the language or runtime | Project requirement |
| H2 | Safe code must not permit use-after-free, double-free, dangling references, invalid access, uninitialized reads, buffer overflow, or data races | Project requirement |
| H3 | Memory reclamation must be automatic and deterministic | Project requirement |
| H4 | Safe code must not expose manual allocation/deallocation | Project requirement |
| H5 | Ordinary programs must not require explicit lifetime annotations | Usability goal |

Applying the veto rules:

| Alternative | H1 | H2 | H3 | H4 | H5 | Result |
| --- | --- | --- | --- | --- | --- | --- |
| A. Tracing GC | **Fail** | Pass (memory; races handled separately) | **Fail** (finalization/collection not deterministic) | Pass | Pass | **Rejected** |
| B. Universal RC | Pass | **Partial fail** (cycles leak; weak refs can dangle; sharing needs atomics) | Pass (acyclic) | Pass | Pass | **Rejected as universal mechanism** |
| C. Pure ownership/borrowing | Pass | Pass | Pass | Pass | **Fail as stated** (needs lifetimes in many APIs) | Not sufficient alone |
| D. Universal region inference | Pass | Pass | Pass | Pass | Pass in principle, but errors/escape rules are complex | High research risk |
| E. Universal generational refs | Pass | Partial (stale checked; leaks; data races not addressed) | Partial (manual/arena reclamation) | Partial | Pass | Not sufficient alone |
| F. Linear types | Pass | Pass | **Fail** without automatic drop (values must be explicitly consumed) | Pass | **Fail** (linearity is infectious) | Not sufficient alone |
| G. OBRRSG hybrid | Pass | Pass (safe subset) | Pass | Pass | Pass (no lifetime parameters in v0.1) | **Eligible** |

Only alternatives that pass the hard constraints advance to weighted scoring. The
hybrid (G) combines C, D, E and F elements and the scoped-RC subset of B; A and B are
shown for completeness because they are commonly proposed.

## 2. Weighted scoring

Weights reflect the project brief:

| Criterion | Weight | Rationale |
| --- | ---: | --- |
| Safety guarantees | 25% | Memory safety is the non-negotiable requirement |
| Runtime performance | 20% | Target is Rust-class native performance |
| Memory usage and predictability | 15% | No GC spikes; reasonable footprint |
| Ease of implementation and verification | 15% | Must be buildable by a small team; soundness must be auditable |
| Developer experience and learnability | 15% | English-like accessibility is a core goal |
| Systems control and FFI | 10% | Needed for a systems language, but unsafe is deliberately exceptional |

| Alternative | Safety (25) | Performance (20) | Memory (15) | Impl. (15) | DX (15) | Systems (10) | **Weighted total** |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| A. Tracing GC | 4 | 2 | 2 | 4 | 5 | 1 | 3.15 |
| B. Universal RC | 3 | 3 | 3 | 3 | 3 | 2 | 2.90 |
| C. Pure ownership/borrowing | 5 | 5 | 5 | 2 | 2 | 5 | 4.10 |
| D. Universal regions (full inference) | 4 | 5 | 5 | 1 | 2 | 4 | 3.60 |
| E. Universal generational references | 4 | 3 | 3 | 3 | 3 | 3 | 3.25 |
| F. Linear types with explicit consumption | 5 | 5 | 5 | 1 | 1 | 5 | 3.80 |
| **G. OBRRSG hybrid (proposed)** | **5** | **4.5** | **4.5** | **3** | **4** | **4.5** | **4.325** |

### Score justification for the hybrid

- **Safety 5:** compile-time ownership/borrows prevent all lifetime errors; `shared`
  is immutable so RC cycles are unconstructible; cycles go through generation-checked
  handles; concurrency is guarded by `sendable` and locks/channels. Unsafe code is
  isolated and excluded from the guarantee.
- **Performance 4.5:** ordinary owned/borrowed code has zero per-operation memory
  overhead; scratch regions use bump allocation; costs arise only for `shared`
  (RC operations) and arena handles (one generation check per access), which are used
  only where the problem requires them.
- **Memory 4.5:** no collector metadata or heap reservation; arenas may retain removed
  slots until reuse or arena drop, and `shared` pays a control block, so not a perfect 5.
- **Implementation 3:** four cooperating mechanisms add engineering work, but each is
  independently testable and the rules (escape rules, generation counters, atomic RC)
  are well understood. No whole-program region inference and no lifetime solver needed
  beyond non-lexical borrow regions.
- **Developer experience 4:** no lifetime parameters, automatic borrowing at call
  sites, English diagnostics. Borrow-checker errors remain possible and require
  learning, so not a 5.
- **Systems 4.5:** raw control exists in unsafe, FFI follows C ABI for FFI-safe types,
  bulk regions and arena layouts are available. v0.1 raw-pointer operations are
  intentionally limited.

## 3. Sensitivity analysis

- **If implementation effort were weighted 30% and DX 5%** (e.g. a one-person
  prototype): G still scores above C because C's implementation cost is 2; B would
  become more attractive but still fails safety/cycles. This is a reason to stage G:
  implement ownership + borrows first (Phase 3–5), then regions, then `shared`, then
  arenas.
- **If performance were weighted 35%:** C and F approach or exceed G by at most 0.2
  points. G remains the only candidate meeting the accessibility goal without lifetime
  annotations, which is a hard requirement in the project brief.
- **If cycles were out of scope:** pure ownership (C) would be the simpler choice.
  Cycles are in scope, and C plus `Rc<RefCell<...>>` would reintroduce runtime borrow
  failures and leaks, lowering C's safety score to 3–4.
- **Scoring uncertainty:** the gap between G (4.325) and C (4.10) is 0.225, smaller
  than the uncertainty in several scores. The decision therefore does not rest on the
  exact total alone; it rests on G passing the accessibility and cycle requirements
  that C fails in practice, while preserving C's zero-cost common case.

## 4. Decision

Adopt **Alternative G (OBRRSG)**:

1. Owned values, moves, copy semantics and deterministic drops as the backbone.
2. Compile-time borrows with non-lexical lifetimes, call-site auto-borrowing and
   elision rules; no user-written lifetime parameters in v0.1.
3. Lexical scratch regions with a hard no-escape rule and bulk reclamation.
4. `shared T` immutable reference counting (atomic when transferred across threads).
5. `Arena of T` + `Handle of T` with generation checks for cycles and stable handles.
6. `unsafe` blocks, raw pointers and `external` declarations as the only escape hatch.

The full rules are in `specification/ownership.md`, `specification/memory-model.md`
and `specification/concurrency.md`; the rationale is recorded in ADR-0002 and ADR-0003.
