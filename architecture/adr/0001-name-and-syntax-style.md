# ADR-0001: Provisional name, file extension and controlled-English style

- **Status:** Accepted for Phase 1 (provisional; name revisitable before 1.0)
- **Date:** 2026-12-27
- **Deciders:** Language architecture team (Phase 1)

## Context

The project directory is named `sushi`, and the brief uses `PROVISIONAL_LANGUAGE_NAME`
throughout. The language needs a working name, a source-file extension and a clear
interpretation of "English-like" that keeps the grammar formal and unambiguous.

## Decision

1. Use **Sushi** as the provisional name and `.sushi` as the source-file extension.
   The name is explicitly provisional; renaming is a mechanical change until a package
   registry exists.
2. "English-like" means **controlled English**: a fixed vocabulary of reserved keywords
   in canonical grammatical positions, not natural-language understanding. Every valid
   program is deterministically accepted or rejected by a formal lexer, parser and
   semantic checker.
3. Surface style rules:
   - every statement begins with a keyword (or is an expression statement of type
     `nothing`);
   - blocks close with `end`; no braces, no significant indentation, no semicolons;
   - operators are words (`plus`, `multiplied by`, `is greater than`);
   - the only punctuation is `()`, `[]`, `,`, `.`, `=`, `:` (map literals), `#`
     (comments) and `"` (text);
   - one canonical spelling per construct; aliases such as `let`, `func`, `return`,
     `else` are not keywords and get targeted diagnostics.

## Alternatives considered

- A more exotic or branded name — deferred; not worth bikeshedding before the
  specification is stable.
- Indentation-sensitive blocks (Python-like) — rejected because copy/paste and
  generated code make whitespace errors hard to see and the grammar would depend on
  layout tokens; `end` is unambiguous.
- Brace/semicolon syntax — rejected as less readable for the target audience and
  contrary to the brief's style.
- Natural-language snippets — rejected outright; not deterministic or formalizable.

## Consequences

- Positive: distinctive, readable, formally specifiable; file extension is clear.
- Negative: `end` is visually noisy in deeply nested code; keyword vocabulary is large
  (documented in `specification/lexical-rules.md`); the name may change.

## References

`architecture/grammar-design.md`, `specification/lexical-rules.md`,
`specification/grammar.ebnf`.
