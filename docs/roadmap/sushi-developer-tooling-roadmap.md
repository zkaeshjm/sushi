# Sushi developer-tooling roadmap

**Status date:** 2027-01-01

**Current state:** the CLI has a compiler pipeline; formatter, language server,
debugger and package manager are placeholders. There is no checked-in `.github`
workflow directory.

## 1. CI and reproducible toolchain (first)

- Provision the exact required LLVM 18 `llc` and any needed `opt` in CI; record
  versions and fail clearly on incompatible major versions.
- Run `cargo fmt --all -- --check`, Clippy with `-D warnings`, focused crate tests,
  `cargo test --workspace --no-fail-fast`, and native executable tests.
- Add a required native closure job; ignored tests do not satisfy it.
- Add a target matrix only after each target's data layout, calling convention,
  runtime libraries and linker are implemented and tested.
- Add scheduled fuzz and sanitizer jobs after the targets and toolchains are stable.
- Keep benchmark publishing separate from correctness gates and publish raw samples,
  environment and source revision.

## 2. CLI and project workflow

The current driver exposes `check`, `build`, `emit-ir`, and `run`; it invokes `llc`
and `cc` directly and has no evidenced package/project workflow. Define stable
`--help`/`--version`, diagnostics and exit-code contracts, target/optimization
selection, output paths, runtime discovery, and clean error messages. A clean install
must not rely on a private local LLVM path or hard-coded developer artifact.

Add project initialization, `test`, package metadata and reproducible build behavior
only with an explicit manifest and lockfile policy. Keep the first project workflow
small; avoid designing a registry before local package builds work.

## 3. Source-file extension policy

The repository contains `.sushi` files and no `.su` files. If `.su` is the intended
canonical extension, decide migration before stabilizing tools:

1. Specify whether `.sushi` is accepted during a compatibility window.
2. Update root-file discovery, import resolution, diagnostics and examples.
3. Rename or support conformance cases, benchmark programs and scripts.
4. Test mixed-extension import behavior and duplicate-module detection.
5. Update docs, editor integration, package metadata and generated artifacts.
6. Add a repository check so stale extension references are intentional.

Do not make the compiler accept both extensions accidentally through arbitrary path
handling; define the policy first.

## 4. Formatter and language server

Build on the parser's AST only if source-preserving formatting needs are handled; the
current debug printer explicitly drops non-documentation comments and is not a
lossless formatter. A formatter needs comment/trivia retention, idempotence, stable
formatting rules, range formatting and golden tests.

The language server should reuse compiler diagnostics and source maps; add document
versioning, cancellation, incremental invalidation, completion, definitions, hover,
rename and formatting tests before shipping an editor extension.

## 5. Debugging and documentation

Debugging depends on source locations, debug-info generation and optimized-build
policy. Choose GDB/LLDB or DAP support and test local variables, aggregates, choices,
boxes, closures, and cleanup-sensitive frames.

Generate the reference from the normative specification and stable doc comments.
Add beginner tutorials and compiler/memory guides only after the described APIs are
executable and tested. Current `documentation/README.md` is a placeholder.

## 6. Package manager and distribution

Define a manifest, lockfile, package layout, dependency integrity and no-arbitrary-
build-script policy before registry work. Test offline and clean-cache builds, runtime
linkage, version conflicts, and package installation. Publish checksummed compiler,
runtime and standard-library artifacts for each supported platform.

The root `tools/README.md` and `documentation/README.md` record the current
placeholder status. See the [release plan](./sushi-release-plan.md) for artifact and
CI gates.
