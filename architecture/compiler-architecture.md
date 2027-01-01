# Compiler architecture

**Status:** Phases 2–3 core implemented plus Phase 4 native core and Milestones
15–17 (algebraic types, typed shared-payload layout, boxes/recursive types, heap
provenance, generic monomorphization), M18 native collections core, and M19.1–M19.5
closure capture metadata, concrete environment generation, typed SIR closure
operations, source-to-SIR closure lowering, and SIR verification. M20 has introduced
the length-tagged native Text ABI and ownership-aware clone/drop lowering, but remains
in progress pending full validation and LLVM 18 native execution. The Rust workspace
under `compiler/` contains `sushi-source`, `sushi-diagnostics`, `sushi-syntax`,
`sushi-hir`, `sushi-types`, `sushi-ownership`, `sushi-mono`, `sushi-closures`,
`sushi-ir`, `sushi-opt`, `sushi-lower`, `sushi-llvm`, `sushi-runtime` and
`sushi-driver`: source manager, diagnostics, lexer/parser/debug printer, HIR/name
resolution, type checking, CFG ownership/borrow analysis, deterministic
monomorphization, closure environment and initialization metadata, SIR with
structural/ownership/variant/provenance/closure verification, lowering (including
closure bodies, capture reads, construction, slots, erasure and invocation), plus
native LLVM closure environments and indirect invocation,
optimizer, textual LLVM 18 backend, runtime subset and CLI. M19.5 closure lowering
is verified at the LLVM-text level **and natively**: with the LLVM 18.1.3 toolchain
(`llc-18`/`opt-18`) installed, the native closure tests build and run the emitted
executables, confirming deterministic reverse-order, exactly-once capture cleanup.
M18 connects list operations and list iteration, and map construction, lookup, mutation and
destruction, to existing typed SIR/LLVM/runtime groundwork. Immutable and
changing-value map iteration also lower to typed SIR slot operations. M19.5 lowers
the supported non-escaping closure subset to LLVM environment structs and indirect
calls and verifies it by native execution. Complete escape/lifetime proof remains
M19.6. Moving map iteration and
broader ownership evidence remain incomplete; imported bodies and the rest of
Phase 4.5–8 remain plans.

## 1. Pipeline

```
source files
   │  source manager (FileId, byte offsets, line table, UTF-8 validation)
   ▼
lexer ──► token stream (with spans and trivia/doc comments)
   │
   ▼
parser ──► untyped AST (lossless enough for the formatter)
   │
   ▼
name resolution ──► module graph, symbols, scopes, resolved paths
   │
   ▼
type checker + inference ──► typed AST/HIR (types on every expression and pattern)
   │
   ▼
monomorphization (sushi-mono) ──► sorted concrete MonoProgram instances,
                                  bounds/arity validation, collision-free symbols,
                                  concrete closure descriptors
   │
   ▼
ownership + borrow checker (module + per-instance) ──► move/borrow/region facts,
                                  closure capture facts, drop points, errors
   │
   ▼
closure environments (sushi-closures) ──► concrete typed environment metadata,
                                  deterministic initialization plans
   │
   ▼
lowering (lower_module_with_closures) ──► typed SSA IR (custom "SIR"): concrete
             monomorphized functions, closure bodies/environments/slots/invokes,
             explicit drops, checked arithmetic/indexing, boxes/choices, arena/shared/region
             operations (planned)
   │
   ▼
IR optimization passes ──► SIR opt (DCE, inlining, drop/refcount elaboration, escape
                           analysis metadata, region confirmation, constant folding)
   │
   ▼
LLVM lowering ──► LLVM IR modules ──► LLVM optimization pipeline (O2/O3, LTO)
   │
   ▼
object files ──► system linker (cc/lld) ──► native executable
```

Ordinary compilation never invokes an interpreter, a scripting runtime, or a
transpiler to another high-level language. The only runtime dependency is the small
Sushi runtime library linked into executables (allocation, panic/trap, reference
counts, arenas, threads, I/O primitives).

## 2. Component responsibilities

| # | Component | Input | Output | Notes |
| --- | --- | --- | --- | --- |
| 1 | Source manager | file paths, CLI | `SourceMap`, `FileId`, spans, line/column mapping | Handles UTF-8 decoding, BOM, newline normalization for diagnostics; path canonicalization for modules |
| 2 | Lexer | source text + `FileId` | `Vec<Token>` | Pure, total function; never panics on malformed input; produces error tokens and keeps going for recovery |
| 3 | Token stream | tokens | cursor with lookahead (`peek(k)`) | Trivia (whitespace/comments) kept separately; doc comments attached to declarations by parser |
| 4 | Parser | token stream | `ast::Module` (untyped AST) | Hand-written recursive descent + Pratt/precedence climbing for expressions; bounded lookahead; recovers at statement/declaration boundaries |
| 5 | AST | — | data structures | Every node has a `Span` (byte range in a file); identifiers keep spelling and resolved ID slot; AST is immutable after parsing (typed info in separate maps/HIR) |
| 6 | Name resolution | AST + module loader | resolved symbol table, module graph | Resolves imports, declaration visibility, local scopes, type names, paths, method names, contract impls; detects duplicates, cycles in imports, private access |
| 7 | Scope management | AST | scope tree, binding IDs | Lexical scopes for blocks, loop labels (nearest loop), pattern bindings, closure captures, `attempt` success bindings with definite-initialization flow |
| 8 | Type checker | resolved AST | typed HIR | Bidirectional checking, first-order unification for generic calls, literal typing, pattern exhaustiveness, contract/impl conformance, bound checking |
| 9 | Type inference engine | constraints from HIR | substitution | Small custom unifier (no external solver); occurs check; ambiguity diagnostics; expected-type propagation |
| 10 | Ownership analyzer | typed HIR | move/init states, partial-move sets, drop schedule | Computes places, Copy/move decisions, drop insertion points, Cleanup calls, `moving` loops, returns, closure capture facts |
| 10a | Closure environment generator | monomorphized closure descriptors + ownership capture facts | concrete typed environments, initialization plans | Deterministic identities/layouts, nested links and prefix-only init metadata; source diagnostics separated from internal invariant errors; no allocation or executable SIR ops |
| 11 | Borrow checker / lifetime verifier | typed HIR + CFG | borrow errors or approved borrows | Non-lexical lifetime constraints, borrow-set dataflow over MIR-like CFG; returns conflict diagnostics with two-source spans |
| 12 | Control-flow analysis | typed HIR/CFG | CFG, dominance, reachability, definite assignment, divergence | Shared by ownership, exhaustiveness, return-path checking, and drop elaboration; built before borrow checking |
| 13 | Typed IR (SIR) | typed HIR + ownership facts | SSA IR per module/generic instance | Explicit types, basic blocks, phi nodes, explicit `drop`, checked ops, closures, intrinsic calls; no LLVM types yet |
| 14 | Memory optimization passes | SIR | optimized SIR | Monomorphization, constant folding, DCE, inlining, drop elaboration/flags, refcount elision candidates, escape analysis metadata; pass manager with verification after each pass |
| 15 | LLVM backend | SIR | LLVM IR (via `inkwell` or textual emission) | Target data layout, ABI lowering, exception-free cleanup blocks, debug locations; isolates LLVM types from the frontend |
| 16 | Native executable generation | LLVM objects + runtime | linked binary | Invokes `cc`/`clang`/`lld`; supports `--emit=llvm-ir`, `--emit=obj`, `--emit=asm`, `-O0..-O3`, `--release`, `--debug` |
| 17 | Diagnostic engine | spans + errors | human/JSON diagnostics | Stable error codes (e.g. `E0308`), primary span, labels, notes, suggested fix; source snippets with carets; `--error-format=json` for tools |
| 18 | Debug information | spans, symbols, types | DWARF via LLVM | Line tables for all MIR/LLVM instructions; variable names/scopes; basic type DI; structs/fields; enums/choices as tagged unions; optimized-out markers |

Supporting crates/tools: module loader and package resolver, formatter (CST/AST-printer,
not part of the compiler binary necessarily), language server (wraps compiler crates),
documentation generator, test harness. See `architecture/repository-architecture.md`.

## 3. Workspace layout (target)

```
compiler/
  Cargo.toml                  # workspace root
  crates/
    sushi-source/             # FileId, spans, source map, diagnostics rendering
    sushi-syntax/             # lexer, token kinds, parser, AST, unparser/CST hooks
    sushi-hir/                # resolved HIR, type representations, name resolution
    sushi-types/              # type checker, unifier, contract solving, exhaustiveness
    sushi-ownership/          # CFG, ownership, drop elaboration, borrow checker, regions, capture facts
    sushi-mono/               # deterministic concrete generic monomorphization, closure descriptors
    sushi-closures/           # concrete closure environments and deterministic initialization plans
    sushi-ir/                 # SIR definitions, verifier, builder, DataLayout, box liveness
    sushi-opt/                # optimization passes over SIR
    sushi-llvm/               # LLVM lowering and target/ABI handling (feature-gated)
    sushi-driver/             # CLI, pipeline orchestration, incremental caches
    sushi-runtime-sys/        # declarations + build glue for runtime library (compiled separately)
    sushi-diagnostics/        # error codes, messages, suggestions, JSON output
  src/main.rs                 # thin `sushi` binary calling sushi-driver
```

Dependency direction is strictly acyclic:

```
source → syntax → hir → types → mono → ownership(per-instance) → closures → ir → opt → llvm → driver
                     ↘ diagnostics (depended on by all, depends only on source/span)
```

Milestone 2.0 created `compiler/crates/sushi-source` and
`compiler/crates/sushi-diagnostics`; milestone 2.1 added the `sushi-syntax` lexer;
milestone 2.2 added the untyped AST and declaration/type parser; milestone 2.3 added
statement/block parsing and the canonical debug printer; milestone 2.4 added
expression, place and pattern parsing, completing the untyped frontend; milestone 2.5
added multi-diagnostic recovery coverage and the manifest-driven syntax conformance
runner. The remaining crates in this layout are
added as their milestones begin. The frontend crates (`sushi-source`, `sushi-syntax`,
`sushi-hir`, `sushi-types`) are pure Rust with no LLVM dependency and must remain
independently testable and fuzzable.

## 4. Frontend details

### 4.1 Lexer
- Operates on bytes with UTF-8 validation; produces spans (start/end byte offsets).
- Token kinds: identifiers, integer/decimal literals, text literals, keywords
  (including multi-word phrases matched by the parser, not the lexer), punctuation,
  newline-insensitive whitespace/comments, EOF.
- Never fails catastrophically: unknown characters become `Error` tokens with
  diagnostics. All numeric/string literal errors carry precise spans.

### 4.2 Parser
- Recursive descent for declarations/statements/types; Pratt parsing for expression
  precedence (table from `specification/type-system.md` §5 and `grammar.ebnf`).
- Lookahead limited to 2–3 tokens; no backtracking beyond speculative parsing of
  `taking` closure bodies (resolved on the first token after parameters).
- Error recovery: synchronize at statement keywords, `end`, top-level declaration
  keywords; produce multiple diagnostics per file where safe.
- Produces an untyped AST with stable node IDs for later side tables.
- Milestone 2.2 implemented declarations, signatures and the full type grammar;
  milestone 2.3 implemented all statement forms and blocks; milestone 2.4 implements
  the full expression grammar (precedence climbing, prefix `not` binding, single
  non-associative comparisons, calls with named arguments, collections, closures,
  pointer/conversion primaries and postfix chains), places and the full pattern
  grammar. The parser bounds type, statement, expression and pattern nesting at 64
  levels (`E0106`) so adversarial input produces diagnostics instead of stack
  exhaustion; delimited over-deep expressions recover to their closer, over-deep
  patterns are skipped iteratively, and `Missing` placeholders appear only in parses
  with diagnostics. Syntax diagnostics use `E0100`–`E0108` (`E0108` expected place).
  `debug_print(module, _source)` emits canonical parseable Sushi for round-trip tests
  from AST nodes, printing expressions, places and patterns canonically with explicit
  AST parentheses and decimal points; non-documentation comments (including comments
  inside expressions) are not represented and are dropped.

### 4.3 Name resolution
- Loads root module plus imported modules; builds a module graph; rejects import
  cycles (v0.1 modules cannot be mutually recursive; documented).
- Two-pass per module: collect top-level declarations (types, contracts, functions,
  constants, imports, externals), then resolve bodies.
- Visibility: items are private by default; `public` exports. Module-qualified access
  requires the module import binding; within a module, unqualified names resolve.
- Reports private access, unknown names, duplicate definitions, ambiguous imports,
  unresolved constructors/methods.

### 4.4 Type checking
- Uses bidirectional checking per `architecture/type-system.md`. Produces typed HIR
  with a `Type` for every expression, pattern, field, and generic instance.
- Exhaustiveness uses Maranget-style usefulness checking on pattern matrices
  (adapted to choices, option/result, literals, bindings).
- Contract conformance: method name, parameter types, receiver mutability, return type
  must match exactly after substitution; missing/extra methods are errors.
- Operator resolution: primitive first, then contract method lookup per type; reports
  missing `implement` with suggestions.

## 5. Ownership and borrow analysis

Runs after type checking and lowering to a CFG per function.

1. **Place lowering:** every assignment/call/read is expressed over places (local,
   field, index, deref-of-box, deref-of-borrow); indices are treated as opaque for
   alias analysis except that borrows of a collection cover the whole collection.
2. **Move/init analysis:** forward dataflow over reachable CFG states (initialized,
   moved, maybe-moved fields; loop fixpoint, conservative merge). Emits definite-
   assignment and use-after-move errors. Inserts drops at scope exits and before
   overwrites; handles partial moves (a struct with moved field drops only remaining
   fields).
3. **Borrow checking:** constraints generated from every borrow creation, use of a
   borrowed place, pass to borrowed parameters, returned borrows, and loop backedges.
   CFG dataflow checks overlapping incompatible borrows; stored borrowed results are
   currently retained through their local scope rather than released at last use.
   Changing borrows are tracked as exclusive; shared borrows allow aliasing only for
   reads.
4. **Drop elaboration:** produces a drop schedule per CFG edge; values moved out are
   marked; conditional moves use drop flags only when needed. For `Cleanup` types calls
   are ordered before field drops.
5. **Region-escape checking:** allocation-region attribute propagation through
   assignments, returns, captures, `share`, channel sends; errors when a scratch value
   escapes.
6. **Sendable/shareable checking:** structural property computation and checks at
   `threads.start`, `share`, channel operations, `Cloneable` etc.

The checker may iterate borrow constraints to a fixpoint over loops; failure to
converge is an internal compiler error (with a bug-report diagnostic), never a silently
accepted program.

## 6. Typed IR (SIR)

SIR is a custom, typed, SSA-based CFG IR, deliberately independent of LLVM:

- **Types:** primitive ints/floats/bool, unit, aggregates (structs/choices with known
  layout), pointers/references with provenance-like kinds (`Owned`, `Borrowed`,
  `Changing`, `SharedHandle`, `Box`, `FunctionValue`, `RawPtr`), arrays, and opaque
  runtime handles. Concrete SIR functions/instructions may not contain unresolved
  generic parameters; layout templates may declare parameters only for their own
  parameter lists.
- **Functions:** monomorphized concrete functions; generic functions stay as templates
  until `sushi-mono` produces concrete `MonoProgram` instances; each function has
  blocks, params, locals (address-taken), and instructions:
  - arithmetic/bitwise/comparison with explicit wrapping/checked/trapping variants
  - memory: `load`, `store`, `alloca`, `borrow`, `end_borrow` (debug-only), `move`
  - aggregates: `make_struct`, `extract_field`, `make_choice`, `switch_choice`
  - calls: direct, closure (`call_indirect`), intrinsic, external
  - resource ops: `alloc_box`, `free_box`, `unbox`, `clone`, `drop_begin`, `drop`,
    `cleanup_call`, `shared_clone`, `shared_drop`, `share_new`, `region_begin`,
    `region_alloc`, `region_end`, arena intrinsics (`arena_get`, `arena_with`,
    `arena_remove`)
  - checks: `bounds_check`, `div_check`, `trap`
  - control: `br`, `condbr`, `switch_int`, `return`, `unreachable`
- **Verification:** every pass has a verifier: SSA dominance, type agreement, borrow
  facts consistent, each owned value has exactly one drop on each path, `changing`
  references unique, region attributes well-formed. `--verify-ir` runs after every
  pass in debug builds and in CI.
- **Why custom IR:** ownership/drop/region facts and choice lowering are clearer at a
  typed level; LLVM's `inalloca`/cleanup complexity is confined to the backend.
  MLIR was evaluated (see ADR-0005): its region-based dialect infrastructure and
  transform dialect are attractive, but LLVM IR lowering and ownership-specific
  analyses would still be custom; a small SIR keeps the frontend independent and the
  build lighter. MLIR can replace SIR later behind the same interface if pass
  development justifies it.

## 7. Optimization plan

Mandatory before native code is considered usable:

- Monomorphization of generics and contracts; deduplication of identical instances.
- Constant folding/evaluation, copy propagation, simple algebraic simplification.
- Dead code elimination (unreachable blocks, unused pure instructions, unused private
  functions after monomorphization).
- Inlining of small functions and closure bodies (needed so borrows and drops erase).
- Drop elaboration with drop flags only where necessary.
- Escape analysis to identify non-escaping locals/closures for stack promotion; SROA
  and LLVM `mem2reg`/GVN handle scalar replacement.
- Scratch region confirmation: allocations in regions lower to bump pointer; individual
  frees inside regions removed; destructors still emitted.
- Checked-operation optimization: bounds checks hoisted when index range is provably
  in bounds (LLVM IndVarSimplify/SCEV where patterns are recognizable).

Later/research (not required for first working compiler): Perceus-style refcount
elision for `shared` temporaries, devirtualization (no dynamic dispatch in v0.1),
profile-guided layout, auto-vectorization hints from `array` loops (LLVM loop
vectorizer already handles simple loops).

## 8. LLVM backend

- Target: LLVM 18+ (exact supported range pinned when the backend begins; Rust 1.101.0
  is pinned in `rust-toolchain.toml`). The LLVM 18.1.3 shared libraries and the
  standalone tools `llc-18`/`opt-18` are installed; `llvm-config`/`clang` are not
  required by the test pipeline (the driver and `sushi-llvm` native helpers invoke
  `llc`/`opt` directly and link with `cc`). See `architecture/risks.md`.
- ABI: target C ABI for `external` functions and FFI-safe types; internal Sushi
  calling convention is LLVM's default plus `byval`/`sret` where appropriate. Struct
  return values are lowered via `sret`; small aggregates via LLVM's standard ABI.
- Choices: tag + union payload with alignment; niche optimization is an optimization
  for `option` of pointer-like types, only when layout tests confirm soundness.
- Drops: lowered as explicit basic blocks at every exit edge; no unwinding tables are
  required because runtime traps abort.
- Closures: `{ fn_ptr, env_ptr }` struct; environment is a drop-managed owned struct.
  M19.5 emits this ABI and deterministic field cleanup for a supported non-escaping
  subset. IR-level tests pass and native closure execution is verified under the
  LLVM 18.1.3 toolchain (reverse-order, exactly-once cleanup confirmed at runtime);
  unsupported cases (escaping returns, nested owned Move, non-Copy move-out) are
  rejected at compile time. General escape/lifetime proof is M19.6.
- Text: an opaque pointer to a tagged-length UTF-8 object; dynamic clone/drop and
  length-aware literals, comparisons and concatenation are wired through the runtime.
  Text-containing collections and the built-in `Problem` clone use deep clone glue.
  Native Text execution remains unverified.
- Debug info: DICompileUnit per module, subprograms with line tables, DILocalVariable
  for locals/params, DICompositeType for structs/choices, DIEnumerator? Tag values
  presented as discriminants; optimized builds mark optimized-out variables.
- Build modes: debug (`-O0`, overflow/checks unchanged, debug info full), release
  (`-O2` default, optional `-O3`, LTO optional), `--emit` stages for tests and tools.

## 9. Runtime library (native, no GC)

Written in Rust with `#![no_std]`-friendly core where practical, linked as a static
library into produced executables. Components:

- **Allocator interface:** global allocator plus region/arena allocators; collections
  are allocator-parametric (store an allocator handle/vtable pointer or are
  monomorphized on allocator kind where profitable).
- **Allocation failure:** aborts with a trap diagnostic (no recoverable OOM in v0.1).
- **Trap:** prints `runtime error: <message>` with optional source location and exits
  nonzero; no unwinding; OS reclaims memory.
- **Shared counts:** non-atomic and atomic counters; control block with strong count;
  drop glue callbacks generated by compiler; `shared_drop` frees at zero.
- **Arena/slab:** slot storage with generation tags, free list, retirement on
  generation wrap; checked get/with/remove; drop-all on arena destruction.
- **Strings/text:** UTF-8 owned text with an 8-byte tagged-length header and payload
  (no NUL terminator), deep clone/drop, length-aware comparison, hashing,
  concatenation and display. Static LLVM literals use an immortal tag; dynamic
  values are uniquely owned. Native execution evidence is pending LLVM 18 tools.
- **Collections:** the runtime has an allocator-backed list vector and open-addressed
  map storage with callback-based hashing, equality and destruction. Source lowering
  currently exposes only a subset; see the M18 status entry for implemented native
  operations and remaining gaps.
- **I/O and OS:** filesystem, networking, threads, locks, channels wrapping OS APIs
  (POSIX first; Windows later) with errors mapped to `Problem`.
- **Platform layer:** `runtime/src/platform/` abstraction for allocation, threads,
  time, file, sockets; per-OS modules.

## 10. Diagnostics and tooling integration

- Every error has a code, message, primary span, optional secondary spans, notes and
  suggested replacements (machine-applicable where possible, used by the formatter/LSP
  later).
- Diagnostics are plain data, rendered by `sushi-diagnostics`; the same data feeds the
  CLI, JSON output, LSP and documentation tests. Milestone 2.0 implements the data
  model and plain-text human renderer; JSON output is future work.
- Compiler frontend exposes a library API (`check_module`, `compile_file`) plus a
  stable-ish JSON dump of tokens/AST/HIR/SIR under hidden flags for tests and fuzzing.

## 11. Testing architecture

| Layer | Method |
| --- | --- |
| Lexer | unit tests per token/escape/error; property test: arbitrary bytes never panic/loop; fuzz target |
| Parser | golden AST snapshots; positive/negative grammar cases; property: parser terminates on bounded nesting, produces valid spans/IDs; deterministic fuzz-smoke (including no `Missing` nodes without diagnostics); debug-printer round-trip tests; manifest-driven conformance runner (milestone 2.5 covers declarations, types, statements, expressions, places and patterns across all 36 example files and every lexical/parser diagnostic code) |
| Resolution/types | table-driven positive/negative cases with expected diagnostic codes; inference property tests; exhaustiveness property tests |
| Ownership/borrows | hand-written matrix of legal/illegal programs; negative tests for UAF/double-free/dangling/aliasing; property tests for CFG dataflow monotonicity |
| SIR/opt | verifier after every pass; snapshot tests; property: optimized SIR preserves semantics on test interpreter; fuzz SIR builder |
| Backend | compile-and-run tests (`--emit=exe`) with expected stdout/exit codes; differential tests debug vs release; compare with a reference SIR interpreter (test-only, never shipped as execution backend) |
| Runtime | unit tests + sanitizer builds (ASan/UBSan/TSan) over generated programs; targeted memory-safety suite |
| End-to-end | conformance suite indexed by spec section; regression corpus of every fixed bug |
| Benchmarks | Criterion microbenchmarks + native benchmark programs with reproducible scripts (Phase 8) |

## 12. Incremental compilation (future)

Not in the first implementation: start with whole-program batch compilation of a
module graph. Design HIR/SIR so modules can be cached by content hash later (the
package manager wants fast rebuilds). Cross-module inlining/LTO is optional via LLVM.

## 13. Out of scope for the first compiler

Interpreter/REPL execution backend, JIT, incremental queries, C++ interop beyond C ABI,
async/await runtime, dynamic trait objects, proc macros, cross-compilation matrix.
These can arrive after v0.1 proves the core pipeline.
