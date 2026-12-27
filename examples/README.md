# Sushi example programs

**Status: Phase 1 hand-checked examples — not compiler-validated.** No Sushi
compiler backend exists yet, so none of these programs has been compiled or
executed. They are written against `specification/` and are intended to become the
first syntax and semantic conformance corpus in Phase 2. As of milestone 2.5 all 36
source files lex and parse the full implemented grammar — declarations, types,
statements, expressions, places and patterns — with zero diagnostics and round-trip
through the debug printer. They have not been type-checked, borrow-checked or
executed. If an example and a specification chapter disagree, treat it as a bug in
one of the two.

There are **35 complete programs**, one per directory. Each program's entry point
is `main.sushi`; `modules/` has a second file, `geometry.sushi`, imported by
`main.sushi`. Programs use only the v0.1 subset described in the specification.

## Index

| # | Directory | Concepts | Description |
| --- | --- | --- | --- |
| 1 | `hello-world/` | entry point, `show` | Prints one greeting. |
| 2 | `variables/` | `remember`, `set`, explicit types | Introduces mutable local bindings of scalar and text types. |
| 3 | `constants/` | top-level `constant`, compile-time evaluation | Defines typed and inferred constants and uses them in expressions. |
| 4 | `arithmetic/` | word operators, wrapping, `convert` | Demonstrates integer and decimal arithmetic, wrapping, shifts and explicit conversion. |
| 5 | `conditions/` | `when`, `otherwise when`, `otherwise`, `truth` | Shows non-truthy conditionals and logical precedence. |
| 6 | `loops/` | range loops, `repeat while`, loop control | Counts, counts down, and demonstrates `continue repeating` and `stop repeating`. |
| 7 | `functions/` | top-level functions, recursion, parameters | Implements factorial and greatest common divisor. |
| 8 | `structures/` | structure declarations, named fields, methods | Builds `Student` values and implements `Displayable`. |
| 9 | `choices/` | tagged unions, exhaustive `inspect` | Computes areas for a `Shape` choice with circle, rectangle and point cases. |
| 10 | `optionals/` | `option of T`, `some`, `none`, `inspect` | Returns optional positions from a search and handles absence explicitly. |
| 11 | `results/` | `result of T or Problem`, `attempt`, failure propagation | Parses and validates an integer, returning either a value or a `Problem`. |
| 12 | `error-handling/` | nested `attempt`, handlers, `inspect` on results | Propagates failures across helper functions and reports each outcome. |
| 13 | `lists/` | `list of T`, `new_list`, mutation and lookup | Pushes, inserts, removes, pops and reads elements, including option-returning `pop` and `get`. |
| 14 | `maps/` | `map from K to V`, `Hashable` keys, lookup/insert/remove | Counts word occurrences and uses a map literal. |
| 15 | `arrays/` | `array of T with N`, indexing, changing loops | Mutates fixed-size scores in place and sums them. |
| 16 | `generics/` | generic functions/structures, contract bounds | Shows identity, pair swapping and a `Displayable` bound. |
| 17 | `contracts/` | contract declarations, `implement`, bounds | Implements `Named` and `Aged` for concrete types and calls methods generically. |
| 18 | `operator-overloading/` | `Addable`, `Equal`, `Displayable` | Implements vector addition, equality and text formatting as word operators. |
| 19 | `closures/` | function types, captures by value, higher-order functions | Captures Copy and moved text values, calls closures repeatedly, and passes one to a helper. |
| 20 | `modules/` | `use module ... from`, alias, visibility | Imports public geometry functions and types from a second source file. |
| 21 | `recursive-types/` | `box of T`, recursive choices, `unbox` | Builds a binary search tree behind boxes and sums its values. |
| 22 | `shared/` | `share`, `clone`, immutable shared handles | Shares a text list across two handles and reads it through each. |
| 23 | `arenas/` | `Arena of T`, `Handle of T`, generations | Links arena nodes, follows handles, removes one, and observes a stale handle. |
| 24 | `scratch-regions/` | `within scratch region`, bulk reclamation | Builds a region-local list, mutates it, returns only a Copy total. |
| 25 | `destructors/` | `Cleanup`, drop order, replacement | Prints the exact order in which tracked locals and parameters are cleaned up. |
| 26 | `unsafe/` | `unsafe`, `address of`, `load`, `store` | Reads and writes a local through a raw pointer inside an unsafe block. |
| 27 | `ffi/` | `external`, C ABI, `unsafe` call | Declares C `abs` and calls it with a small whole number. |
| 28 | `threads/` | `threads.start`, `threads.join`, `Sendable` captures | Runs a computation on a worker thread and joins for its result. |
| 29 | `locks/` | `Lock of T`, `with_lock`, cloned handles | Two threads increment one locked counter through cloned handles. |
| 30 | `channels/` | `new_channel`, sender clones, `receive` | Two producers send values until the channel closes; the receiver sums them. |
| 31 | `filesystem/` | `filesystem`, `result`, `attempt` | Writes, reads, appends, reads again, and removes a file. |
| 32 | `networking/` | TCP listener/client/stream, `result` | Exchanges one message over a loopback TCP connection on an ephemeral port. |
| 33 | `text/` | `strings`, UTF-8 character versus byte lengths | Trims, searches, transforms, splits and iterates over text. |
| 34 | `mathematics/` | `mathematics`, parsers, checked arithmetic | Uses numeric helpers, fallible parsing, and overflow-checked addition. |
| 35 | `sorting/` | lists, `changing` parameter, nested loops | Sorts a list of whole numbers with insertion sort. |

## Reading notes

- **Not yet verified.** "Hand-checked" means reviewed against the normative
  grammar and chapters; it does not mean type-checked, borrow-checked, compiled or
  run. Lexing, full syntax parsing (declarations, types, statements, expressions,
  places and patterns) and debug-printer round-trips pass, but all semantic checks
  are still pending. See risk R-20 in `architecture/risks.md`.
- **Side effects.** Most examples only print. `filesystem/` creates and removes
  `sushi_filesystem_example.txt` in the program's working directory; `networking/`
  binds and connects to `127.0.0.1`; `ffi/` expects the C standard library symbol
  `abs`; `threads/`, `locks/` and `channels/` use OS threads.
- **Module files.** `modules/main.sushi` imports `geometry.sushi` by a relative
  path, so both files must stay in that directory.
- **Style.** Comments are plain `#` comments explaining the feature being shown.
  Programs favor clarity over defensive handling; traps such as out-of-range
  indexing are intentionally avoided or used as documented examples.
