# Technical risk register

**Status:** Phase 1 register, updated through the algebraic-types milestone. Likelihood/impact are
qualitative (High/Medium/Low). Each risk has a mitigation and, where relevant, a trigger
for revisiting the design.

| ID | Risk | Likelihood | Impact | Mitigation / notes |
| --- | --- | --- | --- | --- |
| R-01 | **Toolchain availability.** Rust/Cargo are installed locally (Rust 1.101.0, pinned in `rust-toolchain.toml`). LLVM 18.1.3 is installed system-wide via the `llvm-18`/`llvm-18-tools` packages, providing `llc-18`/`opt-18` (and `llc`/`opt` under `/usr/lib/llvm-18/bin/`), which the native tests and benchmarks locate via the driver/`sushi-llvm` `find_llc` fallback (`/usr/lib/llvm-18/bin/llc`) or `SUSHI_LLC`. | Low (tool installed) | Medium | Keep the Rust channel pinned; retain `SUSHI_LLC`/PATH/system-path discovery for portability; provision a standard LLVM 18 toolchain in CI before relying on native tests there. No codegen was faked. |
| R-02 | **Specification/compiler drift.** Hand-written EBNF and examples may contain subtle inconsistencies. | High | Medium | Milestone 2.1 corrected the reserved-word list (`choice`, `from`) and synced it with `Keyword::ALL`; milestone 2.2 parses declarations and types in all 36 example files with zero diagnostics and found a contract-`following` ambiguity (R-11); milestone 2.3 parsed statements and block structure in all 36 files with zero diagnostics and found contextual-`as` and whitespace-insensitive expression-statement boundaries (R-11); milestone 2.4 parses expressions, places and patterns in all 36 files with zero diagnostics and round-trip, and records the additional pattern/closure boundary cases in R-11. Maintain conformance IDs per normative rule (milestone 2.5) and treat every mismatch as a bug in one or the other. |
| R-03 | **Borrow checker implementation complexity.** NLL + returned borrows + auto-borrow + closures-by-value interact in loops and branches. | High | High | Start with a conservative, sound borrow checker (reject unsure cases) and relax; build CFG/borrow-set framework in 3.6; large negative/positive matrix; never accept based on heuristics. |
| R-04 | **Borrow checker usability.** Even without lifetime syntax, move/borrow errors may frustrate beginners. | Medium | Medium | Auto-borrow at call sites; clear diagnostics with suggestions (`clone`, reorder use, narrow scope); tutorials; future explicit lifetime syntax as opt-in. |
| R-05 | **Region escape analysis soundness.** Scratch-region values leaking through containers, closures, returns or generic calls. | Medium | High | Treat allocator/region as part of value metadata; reject uncertain flows (conservative); dedicated tests; implement late (5.2) after core ownership is solid. |
| R-06 | **`shared` cycles becoming constructible.** If any future feature permits safe mutation through `shared`, RC cycles leak. | Low now / Medium later | High | v0.1 forbids changing access to `shared`; any interior-mutability/sync feature requires a design review (ADR) and cycle analysis. Lock is a separate trusted built-in, not `shared` of user data. |
| R-07 | **Generational check overhead / generation wrap.** Arena access pays a check; 32-bit wrap could alias. | Medium | Medium | Use 32-bit generation; retire slots on wrap; encourage borrow-based bulk traversal via `with_value`; measure in Phase 8. |
| R-08 | **Performance claims unsubstantiated.** LLVM optimizations may not erase drops/refcounts/checks as hoped. | Medium | High | Reproducible Sushi-vs-Rust benchmarks exist in `benchmarks/` with environment/raw timings/IR evidence. The shared-payload layout intentionally trades construction/extraction speed for footprint; measured tight-loop regressions vs the previous per-variant layout (~2–7× on this host) are recorded and no zero-cost claim is made. A pointer-based representation is the planned follow-up. |
| R-09 | **ABI and FFI complexity.** Struct passing, C ABI details, raw-pointer semantics, platform differences. | Medium | High | Restrict FFI-safe types in v0.1 to primitives and raw pointers; test against C headers; document UB policy; isolate in `sushi-llvm` and runtime platform layer. |
| R-10 | **Concurrency model gaps.** Synchronization primitives must be sound; channels/locks can deadlock; `Sendable` must be enforced consistently. | Medium | High | Built-in `Lock`/channels with OS primitives; structural Sendable/Shareable checks; TSan tests; document deadlock as possible. No async in v0.1. |
| R-11 | **Grammar ambiguities.** Whitespace-insensitive statement boundaries, closure greediness, path/call classification. Milestone 2.2 found a concrete ambiguity: in `define contract C of T following X`, EBNF allows `following X` as either the last type parameter's bound or the contract's supercontract list. Milestone 2.3 records that `as` is contextual (`load ... as Type`, `attempt ... as name`, `store ... as Type`) and that an expression statement without a newline can absorb a following statement beginning with `(` , `[` or an operator such as `minus`/`bitwise`. Milestone 2.4 adds: a comparison is non-associative and cannot take `not` as its right operand; an array-length expression stops at top-level `or` (the success type of `result of T or E`) and at `and` when it begins another parameter-like `identifier as` or `changing/owning this`; nested delimited subexpressions reset those stops; an unqualified pattern call `foo(x)` parses as binding `foo` plus expression statement `(x)` because zero-field cases must be qualified; and a parameterless `taking` block closure whose first statement starts with an identifier is read as declaring a closure parameter. | Medium | Medium | LL(k) analysis and parser tests; `case` for patterns; if an ambiguity is found, amend spec via ADR and add regression tests. Current parser greedily attaches `following` after generic parameters to the type parameter; non-generic contracts still parse supercontract lists. A parser regression test pins this until the specification/ADR clarifies the syntax. Statement/expression separation relies on keyword-led statements and block terminators; milestone 2.4 regression tests pin the comparison/`not`, array-length stop, pattern-splitting and closure-parameter behaviours; document the newline/leading-token boundaries as style rules. |
| R-12 | **Keyword ergonomics.** Large reserved-word list limits identifier choices (`left`, `right`, `result`, `text`, `value` is free, etc.). | Medium | Low–Medium | Keep contextual `number`; document reserved words; consider context-sensitive keywords only with formal analysis. |
| R-13 | **Ecosystem scope creep.** Formatter, LSP, debugger, package manager, docs generator are each large projects. | High | Medium | Sequence them in Phase 7 after compiler and stdlib; minimal package manager first; formatter and LSP share CST. |
| R-14 | **LLVM version/API churn.** `inkwell`/`llvm-sys` bindings vary by LLVM release. | Medium | Medium | Pin LLVM version and crate version; isolate LLVM in one crate; keep SIR independent; textual LLVM emission as fallback path. |
| R-15 | **Trap-based runtime errors skip destructors.** Program abort on bounds/division/trap leaves resource cleanup to the OS. | Medium | Medium | Documented; acceptable for traps (process exits). Users needing recoverable errors use option/result APIs. Revisit unwinding only with strong justification. |
| R-16 | **Generic/contract compilation corner cases.** Monomorphization blow-up, bound resolution, operator overloading ambiguity. | Medium | Medium | Explicit bounds, no generic impls/methods/dynamic dispatch in v0.1; deduplicate instances; compile-time error on ambiguity. |
| R-17 | **Package supply chain.** Registry, dependencies, build scripts could introduce security issues. | Medium (later) | Medium | No arbitrary build scripts in v0.1 package format; lockfile; signed/hashed packages; dependency review. |
| R-18 | **Scope too large for available effort.** Full language + runtime + stdlib + tools is years of work. | High | High | Phased roadmap with gates; v0.1 feature cuts documented; build a vertical slice early (Phase 4 core) while keeping memory guarantees tested incrementally. |
| R-19 | **Unsafe-code bugs.** Raw pointer ops/FFI can violate memory safety; runtime itself written in Rust with unsafe OS wrappers. | Medium | High | Keep unsafe surface tiny; encapsulate platform calls; code review; sanitizers/fuzzing; explicit UB policy; safe API wrappers for `external`. |
| R-20 | **Examples unverified by a compiler.** 35 hand-written examples may have semantic mistakes. | Medium (semantic checks pass) | Medium | Explicitly marked provisional. All 36 example files lex, parse, round-trip, and pass type + ownership diagnostics with zero errors; ten core examples compile and execute natively, while the remaining examples exercise collections/boxes/closures/imports outside the current native subset. Fix examples and spec together as lowering broadens. |

## Open design questions to resolve before/while implementing

1. **Closure captures by value only:** is this acceptable ergonomics for callbacks that
   need to read large strings without cloning? Mitigation: pass borrowed parameters to
   functions; consider borrowed closures post-v0.1 with lifetime elision.
2. **`new_list()` / `new_map()` with expected-type inference:** confirm that local
   inference without let-generalization handles the standard patterns; otherwise add a
   typed constructor syntax.

## Resolved during the Phase 1 consistency review

These items were open in earlier drafts and are now specified; they still need
conformance tests once an implementation exists.

- **Map keys:** `Hashable following Equal` is specified in
  `specification/standard-library.md` §1.2, with built-in implementations for integer
  types, `byte`, `truth`, `text` and `Handle of T`; user key types implement it
  explicitly. The examples use `text` keys.
- **`Cleanup` and `Cloneable`:** `Cleanup` implementors are never Copy;
  `clone` runs only through the explicit `Cloneable` contract; built-in resource
  handles other than the documented lock/sender/shared handles are not made
  cloneable by default.
- **`changing` loop variables:** `set item to v` writes the referenced element and
  field assignment through `item` is allowed; `item` itself is an exclusive view,
  not an owned local.
- **Integer overflow helpers:** wrapping arithmetic is the primitive semantics;
  `mathematics` provides `checked_add_whole`, `checked_subtract_whole` and
  `checked_multiply_whole`.
- **Box opening:** `unbox(e)` was added to the grammar, reserved words and prelude
  as the consuming counterpart of `box(e)`; pattern `box(p)` remains available.
- **Reading through views:** implicit reads through `borrowed`/`changing` views
  (copy for Copy types, reborrow otherwise) are stated in `type-system.md` §2.
- **Binding mutability:** `attempt` success bindings and pattern bindings are
  immutable; owned function/closure parameters may be `set`; `changing` loop
  variables write through their view. The rule is stated in `type-system.md` §4.
- **Reserved-word list correction (milestone 2.1):** `choice` and `from` appeared as
  grammar terminals but were missing from the reserved-word list; both are now
  reserved, for 101 words plus `Self` (102 keywords). A lexer test keeps the
  specification list and the compiler's `Keyword::ALL` synchronized.
- **Example grammar alignment:** a throwaway grammar-shaped parser was used during
  authoring to catch reserved-word and construct-shape mistakes. It is not part of
  the repository; the real parser now validates all 36 example files at the syntax
  level (milestone 2.4) and any remaining specification/example contradiction is
  tracked under R-02/R-11 for the milestone 2.5 conformance harness. Milestone 2.0
  provided the workspace, source manager and diagnostics; milestone 2.1 added the
  lexer; milestone 2.2 added declarations/types; milestone 2.3 added statements and
  blocks; milestone 2.4 added expressions, places and patterns. This is still not
  semantic validation.
