# Standard library (placeholder)

**Status: specification only — implemented in Phase 6.** The public interfaces
are normative in `specification/standard-library.md`; no `.sushi` library sources
or bindings exist yet.

Planned module groups:

- `core/` — prelude contracts (`Cloneable`, `Equal`, `Ordered`, `Displayable`,
  `Cleanup`, numeric contracts) and core helpers.
- `collections/` — list/map helpers beyond compiler-known built-in methods.
- `mathematics/` — numeric helpers, fallible parsers and checked arithmetic.
- `filesystem/` — result-based file and directory operations.
- `networking/` — TCP stream/listener APIs.
- `text/` — the `strings` module.

These subdirectories are empty placeholders until their Phase 6 milestones.
