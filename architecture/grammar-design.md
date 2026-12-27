# Controlled-English grammar design

**Status:** Phase 1 proposal. The normative grammar is `specification/grammar.ebnf`;
this document explains the design decisions and resolves the differences from the
illustrative examples in the project brief.

## 1. What "English-like" means here

Sushi uses a **controlled English**: a small, fixed set of English keywords in fixed
grammatical positions. It never attempts to parse unrestricted natural language.

Principles:

1. **Every statement begins with a keyword.** This gives a clear statement boundary
   without semicolons: `remember`, `set`, `show`, `give back`, `when`, `repeat`,
   `inspect`, `attempt`, `within`, `unsafe`, `stop repeating`, `continue repeating`, or
   an expression statement (calls returning `nothing`).
2. **Blocks open with their construct keyword and close with `end`.** No braces, no
   significant indentation, no colons.
3. **One canonical way to spell each construct.** Aliases (`let`, `var`, `func`,
   `return`, `else`, `match`, `for`, `try`) are not accepted; they produce a diagnostic
   suggesting the canonical form.
4. **Words do the work of symbols.** Operators are words (`plus`, `multiplied by`,
   `is greater than`); the only punctuation is parentheses for grouping/calls, brackets
   for indexing/literals, commas for lists, dots for qualification/fields, `=` for
   bindings and named arguments, `:` inside map literals, and `#` for comments.
5. **No implicit magic.** Conditions are `truth`; there is no truthiness. Equality is
   `is equal to`, never `=` or `==`; assignment is `set ... to ...`, never `=`.
6. **English keywords are reserved.** Multi-word phrases use reserved words or fixed
   patterns; `number` stays usable as an identifier (`whole number` is a keyword
   followed by the contextual word `number`, which is not reserved).

## 2. Grammar shape

- **Top level:** optional visibility (`public`/`private`) plus declarations:
  functions (`define`), structures (`define structure`), choices (`define choice`),
  contracts (`define contract`), implementations (`implement ... for ...`),
  constants (`constant`), imports (`use module ...`), `external` functions.
- **Type parameter lists:** `of T following Bound and Other, U` — comma separates
  parameters, `and` joins bounds on one parameter.
- **Function declarations:**
  `define name of T following Bound with a as T and b as borrowed text giving R`
  followed by a block and `end`. Return type is mandatory (`giving nothing` for
  procedures). Parameter types are mandatory.
- **Method declarations** inside contracts/implementations use an implicit borrowed
  receiver `this`; `changing this` or `owning this` as the first parameter selects
  exclusive or consuming receivers.
- **Calls and constructors** use parentheses: `f(a, b)`, `Student(name = "A", age = 1)`,
  `Shape.circle(2.0)`. Named arguments (`name = value`) are allowed only for structure
  construction.
- **Closures** use `taking x and y giving x plus y` (single expression) or
  `taking x ... end` (block). Zero-parameter closures start with `taking giving ...` or
  `taking` followed by statements/`end`. Closures capture enclosing bindings **by
  value** (Copy copies, non-Copy moves), which is simple, thread-safe and avoids
  lifetime-laden closure types.
- **Control flow:**
  - `when cond ... otherwise when cond2 ... otherwise ... end`
  - `repeat for each n from 1 to 10 ... end` (inclusive ascending)
  - `repeat for each x in moving items ... end`, optional `changing` element binding
    (`repeat for each changing x in items ... end`)
  - `repeat while cond ... end`
  - `inspect value ... case Pattern ... otherwise ... end`
  - `attempt expr as value otherwise problem ... end`
  - `within scratch region ... end`
  - `unsafe ... end`
- **Patterns** replace conditional `when` clauses inside `inspect`: using `case` avoids
  the dangling-`otherwise` ambiguity between conditional `when` and pattern matching
  that would arise if both used `when`.
- **Entry point:** `main` in the root module, returning `nothing`, `result of nothing or
  Problem`, or a whole-number exit status.

## 3. Differences from the brief's illustrative examples

The examples in the brief were explicitly "not final grammar". The controlled grammar
changes them as follows, with reasons:

| Brief example | Sushi v0.1 | Why |
| --- | --- | --- |
| `remember age as whole number = 20` | same | Already consistent |
| `show "Adult"` | same | `show` is a statement |
| `repeat for each number from 1 to 10` | same, with block and `end` | Complete block syntax; `number` is not a reserved word |
| `define calculate total using price and quantity` | `define calculate_total with price as decimal and quantity as whole number giving decimal ... end` | One identifier per name; typed parameters and return; `using` would conflict with capability words; `with ... and ...` is the single parameter syntax |
| `give back price multiplied by quantity` | same | `give back` returns; return type must be numeric-compatible |
| `define a structure named Student` / `name is text` | `define structure Student` ... `name is text` ... `end` | Removes optional articles (`a`, `named`) that complicate the grammar; field syntax retained |
| `remember students as a list of Student` | `remember students as list of Student = []` | Type syntax `list of T` without article; initialization is mandatory to avoid uninitialized values |
| `add new Student to students` | `students.push(Student(...))` | One way to invoke operations: method call on the built-in list; the type checker resolves `push` |
| `when age is greater than 18` ... `otherwise` ... `end` | same | Kept |
| `attempt ... otherwise error ... end` with `read file named ...` | `attempt filesystem.read_text("data.txt") as content otherwise problem ... end` | `attempt` binds success on fallthrough and failure in the handler; file API is an ordinary module function returning `result of text or Problem` instead of an English phrase form |
| `show error message` | `show problem.message` | Field access is uniform |

## 4. Ambiguity and parser requirements

The grammar is designed for a hand-written recursive-descent parser with bounded
lookahead (LL(2) in a few places, LL(3) for struct-vs-function arguments in semantic
resolution). Known points and resolutions:

1. **Statement boundaries without newlines.** Statements start with keywords or an
   expression. An expression never consumes a following keyword that cannot continue
   an expression, so `remember x = 1 remember y = 2` and multi-line programs parse
   identically. Reserved clause keywords (`end`, `otherwise`, `case`) cannot begin an
   expression, so block parsing is deterministic.
2. **Dangling `otherwise`.** Conditional `otherwise` binds to the nearest unmatched
   `when` because blocks are parsed recursively; an `otherwise` cannot appear except as
   part of a `when`, `inspect`, or `attempt` construct. The specification's grammar
   notes this precedence explicitly.
3. **Conditional `when` vs pattern cases.** Pattern matching uses `case`, so a
   conditional `when` inside a case body cannot be confused with the next case.
   Pattern guards use the unambiguous phrase `case pattern guarded by condition`
   (`guarded` is reserved) rather than `when`, because an existing case body may begin
   with a `when` statement.
4. **`Shape.circle(x)` and `module.function(x)`.** Both parse as a path followed by a
   call or as a field access followed by a call; the resolver classifies the head
   (`Shape` is a type/choice, `module` is a module, a value is a struct) and reports
   precise errors. There is no expression-level ambiguity.
5. **Named arguments vs comparisons.** Named arguments use `=`, which is not an
   operator; `f(x = 1)` is syntactically unambiguous. Functions reject named arguments
   during checking.
6. **Generic type arguments only in types, never in expressions.** Calls infer type
   arguments; ambiguity is resolved by the expected type. This avoids `<`/`>` conflicts
   and keeps expressions readable.
7. **`convert` precedence.** `convert` is a unary prefix operator, so
   `convert x to whole number plus 1` means `(convert x to whole number) plus 1`.
8. **Closure body greediness.** A single-expression closure `taking x giving E` extends
   as far right as the expression context permits; in `f(taking x giving x plus 1)`
   the `)` terminates it. A closure in an infix expression after its `giving E` cannot
   be followed by an operator outside the closure; parentheses are required to compose
   closures with operators.
9. **List vs map literals.** `[a, b]` is a list/array literal; `[k : v, ...]` is a map
   literal. Mixing forms is an error. Empty `[]` takes its type from context.
10. **Closure vs block.** After `taking` parameters, `giving` introduces a
    single-expression body; any other token starts a statement list closed by `end`.
    A closure with no parameters is `taking giving E` or `taking` followed by a block.
11. **`not` precedence.** `not` binds looser than comparisons: `not a is equal to b`
    means `not (a is equal to b)`, matching English.
12. **`bitwise` prefix.** Unary `bitwise not` is part of unary expressions; binary
    `bitwise and`, `bitwise or`, `bitwise exclusive or` are word sequences beginning
    with the same keyword; the lookahead distinguishes them.

## 5. Lexical choices

- **Whitespace-insensitive** except for separating words and terminating comments.
  Indentation is conventional and enforced by the formatter, not the grammar.
- **Comments:** `#` to end of line; `#* ... *#` block comments; `##` doc comments
  attach to the following declaration (documentation tool reads them).
- **Identifiers:** ASCII letters, digits and underscore, starting with a letter or
  underscore. `_` alone is not a valid identifier. Conventions (not enforced):
  `UpperCamelCase` for types/contracts, `snake_case` for functions, variables, cases
  and fields, `UPPER_SNAKE_CASE` for constants.
- **Multi-word type and operator phrases** are token sequences of reserved words
  (plus the non-reserved word `number` in integer type names). There are no
  context-free lexical "phrase tokens", which keeps error recovery simple; the parser
  matches fixed sequences.
- **Reserved words** are listed in `specification/lexical-rules.md`. `this`, `Self`
  and `text` are reserved; `number` (contextual in integer type names), `error` and
  `value` are ordinary identifiers. `result` is reserved for `result of`; see the
  lexical rules for the exact list.

## 6. Ergonomics checks

- A beginner can read `when age is greater than 18 ... otherwise ... end` without
  knowing operator symbols.
- Function signatures are verbose but self-documenting: parameter names, types and
  return type are always visible.
- The language uses 2-space or 4-space indentation conventionally; the formatter
  picks one (4 spaces planned) and the compiler ignores it.
- Error messages can quote the exact English construct expected: e.g.
  `expected 'giving' followed by a return type after the parameter list`.
