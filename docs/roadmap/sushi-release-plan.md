# Sushi release plan

**Status date:** 2027-01-01

**Recommendation:** no 1.0 release or date commitment yet. The language spec is
`0.1-draft`; compiler, runtime, standard-library, platform and tooling contracts are
not release-complete.

## Release stages

### Internal development builds

Use pinned Rust and LLVM toolchains, state the native subset and target explicitly,
and retain test logs. Treat native tests blocked by missing `llc` as blocked, never as
passing. Do not distribute the current runtime as a stable Rust API while its public
safe raw-pointer functions remain unsound.

### Experimental preview

Only after Gate 0 and M19 native closure gates in the
[1.0 roadmap](./sushi-1.0-roadmap.md):

- Publish a clearly experimental compiler for a named OS/architecture/LLVM matrix.
- Include only functions and modules that type-check, link and execute.
- Document unsupported imports, closures, runtime APIs, target limitations and
  source-extension policy.
- Provide checksums and reproducible build instructions; collect bug reports without
  promising source stability.

### Compatibility-stabilization releases

Before calling any API stable:

- Freeze the v0.1 language subset, diagnostics and ABI boundaries.
- Resolve `.sushi` versus `.su` migration and document deprecation policy.
- Add executable conformance tests for every claimed spec rule and library API.
- Publish support windows for compiler, runtime ABI, LLVM and Rust.
- Exercise upgrade/downgrade and clean package installation.

### Release candidate

Require all P0 blockers closed, zero ignored required native tests, a green clean-
checkout CI matrix, security/soundness review, full supported standard library,
correct documentation, and reproducible package artifacts. Run the complete workspace
suite and native examples on every claimed platform. Attach logs, benchmark raw data,
source revision and toolchain manifest to the candidate.

### 1.0

Release only when the 1.0 exit criteria in the
[readiness roadmap](./sushi-1.0-roadmap.md) are met. Use semantic versioning for the
language after 1.0 as stated in
[`architecture/repository-architecture.md`](../../architecture/repository-architecture.md).
Maintain separate versions for compiler, runtime ABI and standard library; provide
compatibility and security support policies.

## Packaging and support gates

- **Toolchain:** LLVM 18 is the implemented backend target. Validate exact `llc`,
  linker and runtime requirements; clarify the repository's Rust toolchain pin
  (1.101.0) versus the manifest MSRV claim (1.85).
- **Platforms:** initially advertise only a platform with passing native CI. Current
  layout/driver evidence supports x86-64 System V assumptions; it does not establish
  Windows, macOS, or aarch64 support.
- **Artifacts:** distribute compiler, runtime, standard-library files and required
  metadata together. Test installation outside the checkout and without private
  local LLVM paths.
- **Security:** review external calls, raw-pointer APIs, package supply chain, runtime
  allocation/destruction and safe-code invariants. Provide vulnerability reporting
  and supported patch policy.
- **Documentation:** publish accurate install, build, test, feature, compatibility,
  diagnostics, unsafe/FFI, platform and release notes.
- **Reproducibility:** preserve source revision, tool versions, build flags, test
  logs, checksums, benchmark inputs and artifacts.

## Current no-go conditions

The current repository does not meet the release-candidate gate: valid embedded-NUL
text is corrupted; text clone/drop ownership is incomplete; runtime public safe pointer
APIs are unsound for Rust callers; LLVM 18 native closure execution is unverified;
standard-library sources and ecosystem tools are placeholders; there is no checked-in
CI workflow or demonstrated multi-platform support; and benchmark prose disagrees
with raw TSV data. These are release blockers, not release-note caveats.
