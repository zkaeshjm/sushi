# ADR-0010: Keyword-led whitespace-insensitive syntax, `inspect`/`case`, closures capture by value

- **Status:** Accepted for Phase 1
- **Date:** 2026-12-27

## Context

Several grammar decisions determine whether the language is pleasant to read and
formally unambiguous: statement separation, the pattern-matching keyword, closure
capture semantics, and the exact spelling of declarations.

## Decision

1. **No newline tokens and no semicolons.** Statement boundaries follow from the
   grammar: every statement starts with a keyword, and keywords never continue an
   expression except as part of a fixed operator phrase. Whitespace only separates
   tokens. Formatting is the formatter's job, not the parser's.
2. **`inspect`/`case` for pattern matching.** Conditional statements use `when`;
   patterns use `case`, so a conditional `when` inside a case body cannot be confused
   with the next case, and `otherwise` has a single clear role in each construct.
3. **Closures capture by value and cannot mutate captures.** Captured Copy values are
   copied; non-Copy values are moved into the closure. Captured bindings are read-only
   inside the closure. Closure parameters are local and fully mutable. This removes
   function traits (`Fn`/`FnMut`/`FnOnce`), borrowed closure types and lifetime
   complexity; it is also directly compatible with threads (closure captures are owned
   and can be checked for Sendable).
4. **Declarations:** `define NAME [of ...] [with ...] giving TYPE ... end` for
   functions; `define structure NAME`, `define choice NAME`, `define contract NAME`,
   `implement ContractType for Type`; fields use `field is Type`; parameters use
   `name as Type`; cases use `case name with field as Type and ...`.
5. **No articles or optional filler words** (`a`, `an`, `the`, `named`) in the
   grammar. The brief's "define a structure named Student" becomes
   `define structure Student`.
6. **One name per item.** `define calculate total using ...` becomes
   `define calculate_total with ...`; function names are single identifiers.
7. **Calls use parentheses; structure construction uses named arguments** (`=`);
   choice construction uses positional arguments; both use `()`.
8. **Operators are words** and follow a documented precedence table (see spec).
   Logical `and`/`or` short-circuit; `not` binds looser than comparisons.

## Alternatives considered

- Newline-terminated statements (like Python/Go) — requires contextual continuation
  rules and makes generated/minified code fragile; rejected.
- `when` for both conditions and patterns — creates a real ambiguity and needs
  lookahead hacks; rejected.
- Borrowed closures with inferred lifetimes — powerful but introduces a large design
  and implementation burden; deferred (see risks, open questions).
- Allowing both `with` and `using` parameter spellings — hurts predictability; one
  spelling only.

## Consequences

- Positive: deterministic LL(k) parsing, simple tokenizer, closures safe for threads by
  construction, uniform declarations.
- Negative: non-Copy captures are moved (users must pre-clone for reuse); no mutation
  of captured state (use a `Lock` or explicit struct for stateful workers); whitespace
  cannot be used to reduce punctuation; multi-word operators can be verbose.

## References

`architecture/grammar-design.md`, `specification/grammar.ebnf`,
`specification/lexical-rules.md`.
