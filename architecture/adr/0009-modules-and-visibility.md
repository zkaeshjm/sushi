# ADR-0009: Modules, visibility and package layout

- **Status:** Accepted for Phase 1
- **Date:** 2026-12-27

## Context

Sushi needs modules, namespaces, visibility and a package system that stays simple for
beginners and supports tooling.

## Decision

1. **A file is a module.** The module name is declared by the import binding; the
   file stem is the conventional name (e.g. `geometry.sushi` → `geometry`).
2. **Imports** have one form: `use module NAME [from "path.sushi"] [as ALIAS]`.
   - With `from`, the path is relative to the importing file; the imported module is
     bound to `ALIAS` or `NAME`.
   - Without `from`, `NAME` resolves to a standard-library module (`filesystem`,
     `networking`, `threads`, `synchronization`, `channels`, `arenas`, `mathematics`,
     `strings`).
   - Package dependencies (future package manager) expose their modules through the
     same syntax; resolution searches the standard library, declared package
     dependencies, then relative files.
3. **Namespaces are modules.** Access is `module.symbol`; types inside modules are
   qualified the same way, including generic types (`threads.ThreadHandle of nothing`).
   Within the defining module, unqualified names work.
4. **Visibility:** top-level declarations are private by default; `public` exports
   them. `private` may be written explicitly for emphasis. Fields of a public type are
   accessible wherever the type is accessible in v0.1 (no per-field visibility).
   `main` in the root module is the entry point regardless of visibility.
5. **No cyclic imports** in v0.1. The loader detects cycles and reports them. Mutual
   recursion across functions in the same module is allowed.
6. **Entry point:** the root source file must define `main`; signatures allowed:
   `giving nothing`, `giving whole number` (exit status), or
   `giving result of nothing or Problem` (failure prints the problem and exits 1).
7. **Packages** are directories with `sushi.toml` (`[package] name, version, edition`;
   `[dependencies]`), a source root (convention `src/` with `main.sushi` for
   executables or `lib.sushi` for libraries), and an optional lockfile `sushi.lock`.
   No build scripts in v0.1.
8. Standard-library modules are built into the toolchain for v0.1 (their interfaces are
   specified in `specification/standard-library.md`); they may be written in Sushi
   plus runtime primitives later without changing import syntax.

## Alternatives considered

- Path-based `import` with braces and lists (Rust/JS-style) — more punctuation and
  complexity; one-module-per-import is readable and easy to resolve.
- Package-level global namespace and implicit prelude of everything — rejected;
  explicit imports keep name resolution predictable. Core types/contracts and a small
  prelude are implicit.
- Per-field visibility and properties — deferred; adds syntax without need for v0.1.
- Cyclic module support — deferred; adds initialization-order complexity.

## Consequences

- Positive: simple resolution, no initialization-order pitfalls, names map directly
  to files, tooling can resolve modules statically.
- Negative: more import lines; no cyclic modules; fields are not encapsulated
  independently of the type.

## References

`specification/overview.md` (module system), `specification/grammar.ebnf`,
`architecture/repository-architecture.md`.
