# Runtime (placeholder)

**Status: not started — Phase 4+.** This directory is reserved for the native
runtime support library: allocator entry points, traps, `show` output, drop
helpers, reference-count primitives, scratch-region allocation, arena slabs,
locks, channels and OS wrappers. It will be written in Rust with a narrow C ABI
consumed by compiler-generated code; design boundaries are in
`architecture/compiler-architecture.md` and `architecture/memory-architecture.md`.

`src/` is an empty placeholder directory. No runtime code exists yet.
