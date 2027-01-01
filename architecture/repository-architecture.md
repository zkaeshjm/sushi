# Repository architecture

**Status:** Phase 1 architecture; Phase 2 complete, Phase 4 native core
implemented through Milestone 18 and M19.1–M19.5 closure capture metadata, concrete
environment planning, typed SIR closure operations, and LLVM-text environment and
indirect-invocation lowering. M19.5's supported non-escaping, by-value closure subset
is natively verified under the LLVM 18.1.3 toolchain (`llc-18`): deterministic
reverse-order, exactly-once capture cleanup is confirmed by running the emitted
executables. M20 has wired a tagged-length, ownership-aware Text ABI through
runtime, SIR, lowering, LLVM and Text collection glue; its native execution and full
workspace validation remain pending.
The `compiler/` Rust
workspace has 14 crates:
`sushi-source`, `sushi-diagnostics`, `sushi-syntax`, `sushi-hir`, `sushi-types`,
`sushi-ownership`, `sushi-mono`, `sushi-closures`, `sushi-ir`, `sushi-opt`,
`sushi-lower`, `sushi-llvm`, `sushi-runtime` and `sushi-driver`, covering parsing,
module interfaces, type/generic/exhaustiveness checking, ownership/borrow/region
checks, deterministic monomorphization, concrete closure environment/initialization
metadata, SIR verification, lowering, optimization, textual LLVM 18 emission,
runtime subset and CLI. Top-level `tests/`, `benchmarks/`, `examples/` and
`specification/` are populated; `runtime/`, `standard-library/`, `tools/` and
`documentation/` still contain placeholders or future plans.

## 1. Monorepo layout

The project brief suggested a `language/` wrapper directory. Since this repository
*is* the language repository, the wrapper is omitted and everything lives at the root
("adapt the structure where technically justified").

```
/
├── README.md, LICENSE, CONTRIBUTING.md, CHANGELOG.md, .gitignore
├── specification/            # normative language definition
│   ├── overview.md
│   ├── lexical-rules.md
│   ├── grammar.ebnf
│   ├── type-system.md
│   ├── ownership.md
│   ├── memory-model.md
│   ├── concurrency.md
│   ├── error-handling.md
│   ├── standard-library.md
│   ├── compatibility.md
│   └── undefined-behavior.md
├── architecture/             # research, proposals, decisions, plans
│   ├── research/
│   │   ├── language-comparison.md
│   │   ├── memory-management-alternatives.md
│   │   └── decision-matrix.md
│   ├── adr/0001..0012-*.md
│   ├── grammar-design.md
│   ├── type-system.md
│   ├── memory-architecture.md
│   ├── compiler-architecture.md
│   ├── repository-architecture.md
│   ├── roadmap.md
│   └── risks.md
├── examples/                 # 35 complete programs, one directory each
├── compiler/                 # Rust workspace: frontend → analysis → IR → LLVM
├── runtime/                  # native runtime support library (Rust)
├── standard-library/         # core, collections, mathematics, filesystem,
│                             # networking, text/ (strings module) (specs + later sources)
├── tools/                    # formatter, language-server, debugger, package-manager
├── tests/                    # lexer, parser, semantic, ownership, memory, compiler,
│                             # integration, regression, fuzz, conformance
├── benchmarks/               # rust, cpp, c, go, sushi (harnesses; no results yet)
└── documentation/            # tutorials, reference, compiler-architecture, memory-model
```

## 2. Why these boundaries

| Boundary | Reason |
| --- | --- |
| `specification/` separate from `compiler/` | The spec is the authority; compiler bugs must be classified against it. Spec changes require an ADR or changelog entry |
| `architecture/` separate from `specification/` | Rationale, rejected alternatives and plans are not normative requirements; keeps the spec readable |
| Compiler crates separate from runtime | Frontend is pure Rust, testable without LLVM; runtime is a separately compiled/versioned native library with a narrow C ABI to compiler-generated code |
| `standard-library/` separate from `runtime/` | Library is written in Sushi where possible; runtime holds only primitives the language cannot express (allocator, atomics, OS calls, thread spawn) |
| `tools/` separate from `compiler/` | Tools consume compiler library crates; compiler binary has no dependency on LSP/formatter UI |
| `tests/conformance/` separate from unit tests | Conformance cases are driven by spec sections and must pass on every implementation (including future alternative backends) |
| `benchmarks/` separated by language | Equivalent algorithms compiled with each ecosystem's optimized settings; scripts and environment records committed with results |

## 3. Compiler workspace crates

See `architecture/compiler-architecture.md` §3 for the crate graph. Rules:

- `sushi-syntax` depends only on `sushi-source`/diagnostics; no LLVM, no type info.
- `sushi-types` depends on `sushi-hir`, never on IR/LLVM.
- `sushi-ownership` depends on typed HIR/CFG; no LLVM.
- `sushi-mono` depends on syntax/HIR/types/diagnostics and no IR/LLVM; it produces a
  deterministic concrete `MonoProgram` consumed by lowering, per-instance ownership
  checks and closure environment generation.
- `sushi-closures` depends on types/mono/ownership/IR layout metadata and diagnostics,
  with no LLVM; it produces deterministic closure environment and initialization
  metadata without executable closure SIR ops, allocation or drop glue.
- `sushi-llvm` is the only crate that knows LLVM; currently it emits textual LLVM 18
  IR and `sushi-driver` invokes `llc`/`cc` (no `inkwell` dependency).
- `sushi-driver` is the only crate that invokes linkers and the filesystem for outputs.
- All crates deny `unsafe_code` except documented runtime/FFI shims; no `unwrap` on
  user-input paths (enforced by clippy lints in CI once code exists).

## 4. Standard library layout

`standard-library/core` (language prelude contracts and types, mostly compiler-known),
`collections` (list/map adapters and helpers), `mathematics`, `filesystem`,
`networking`, `text` (home of the `strings` module). In Phase 6 these become `.sushi`
source modules plus thin runtime bindings; prelude modules are implicitly imported,
others via `use module NAME`.

## 5. Tests layout

- `tests/lexer`, `parser`, `semantic`, `ownership`, `memory`, `compiler` — unit and
  golden tests, likely colocated in crates and mirrored here for conformance data.
- `tests/integration` — complete programs compiled and executed.
- `tests/regression` — one file per fixed bug with issue reference.
- `tests/fuzz` — cargo-fuzz targets (lexer, parser, type checker, SIR verifier).
- `tests/conformance` — manifest mapping spec section → positive/negative cases with
  expected diagnostics/exit codes/stdout. Every normative rule should have an ID
  (e.g. `OWN-014`) referenced from tests.

## 6. Build, test and CI plan (once code exists)

- Rust stable pinned via `rust-toolchain.toml`; MSRV documented. LLVM 18+ via
  `llvm-sys`/`inkwell` feature `llvm18-0` (exact version pinned).
- `cargo build --workspace`, `cargo test --workspace`, `cargo clippy -- -D warnings`,
  `cargo fmt --check`.
- CI matrix: Linux x86_64 (primary), Linux aarch64 (cross/QEMU), macOS aarch64, Windows
  x86_64 (later). Sanitizer job for runtime tests.
- Fuzz smoke job on a schedule; benchmark job only publishes with environment metadata
  and raw outputs.

## 7. Dependency policy

Small, audited dependencies. Allowed: `inkwell`/`llvm-sys` (LLVM), `clap` or
`lexopt` (CLI), `serde`/`serde_json` (diagnostics JSON and package manifests), `proptest`
(property tests), `criterion` (benchmarks), `cargo-fuzz`/`libfuzzer-sys` (fuzzing).
No GC/JavaScript/Python runtime dependency is permitted anywhere in the compiler or
runtime pipeline. Every new dependency requires review for maintenance and license
compatibility (MIT/Apache-2.0/BSD-like).

## 8. Versioning and releases

- Spec version `0.1-draft` now; language releases follow semantic versioning after 1.0.
- Compiler version is independent of language version but reports supported spec
  version. Runtime C ABI is versioned separately (`sushi_rt_abi_version` symbol).
- Package manifest `sushi.toml` with `[package] name, version, edition` and
  `[dependencies]`; lockfile `sushi.lock` planned for reproducibility.
