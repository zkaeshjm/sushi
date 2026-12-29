# Type system

**Status:** Normative for Sushi 0.1-draft. Diagnostic examples are illustrative.

## 1. Type expressions and formation

The grammar of types is in `grammar.ebnf` §5. The built-in types and their required
properties are:

| Type | Kind | Copy | Sendable | Notes |
| --- | --- | --- | --- | --- |
| `whole number` | signed 64-bit integer | yes | yes | arithmetic wraps modulo 2^64 |
| `natural number` | unsigned 64-bit integer | yes | yes | sizes, indices, counts |
| `small whole number` | signed 32-bit integer | yes | yes | FFI-friendly 32-bit |
| `byte` | unsigned 8-bit integer | yes | yes | |
| `decimal` | IEEE-754 binary64 | yes | yes | |
| `truth` | Boolean | yes | yes | only type accepted by conditions |
| `text` | owned UTF-8 string | no | yes | immutable contents |
| `nothing` | unit | yes | yes | sole value `nothing` |
| `list of T` | growable sequence | no | iff T | owned |
| `map from K to V` | hash map | no | iff K,V | K must be Hashable |
| `array of T with N` | fixed inline array | yes iff T Copy | iff T | N const natural |
| `box of T` | owned heap allocation | no | iff T | recursion indirection |
| `option of T` | built-in choice | yes iff T Copy | iff T | `some(x)` / `none` |
| `result of T or E` | built-in choice | yes iff T,E Copy | iff T,E | `success(x)` / `failure(e)` |
| `function from (A...) to R` | function/closure value | no | iff captures | no lifetime-parametric closures in v0.1 |
| `shared T` | immutable RC value | no | iff T Shareable | T must be owned type |
| `borrowed T` | read-only view | no | no | restricted positions (§7) |
| `changing T` | exclusive view | no | no | restricted positions (§7) |
| `Handle of T` | arena handle (index+generation) | yes | yes | `T` phantom type parameter |
| `Arena of T` | arena storage | no | iff T Sendable | owned; module `arenas` |
| `Lock of T` | built-in lock handle | no | iff T Sendable | Copy via `clone`; shareable |
| `ChannelSender of T`, `ChannelReceiver of T` | built-in channel endpoints | no | iff T Sendable | clone sender; receiver single |
| `ThreadHandle of T` | join handle | no | no | `threads` |
| `raw pointer to T` | raw address | yes | no | unsafe/external only |

`T` in a user `structure`/`choice` is nominal. Recursive definitions must pass through
`box of T`, `list`, `map`, `shared`, arena handles, or function types. Direct or
mutual recursion by value (e.g. `structure Node` with field `next is Node`) is
ill-formed.

`Self` is valid only inside contract declarations and implementations and denotes the
implementing type.

### 1.1 Type identity

Types are equal by structure of built-in constructors and by nominal identity of user
types and contracts (with equal type arguments). There is no subtyping. Contracts are
not types of values (no trait objects in v0.1); they appear only in bounds and
`implement` headers.

## 2. Value categories, places and expressions

- A **place** is a local binding, field access, list/array index via `[]`, dereference
  of `box`/`shared` where applicable, or `this`. Places have types and mutability
  determined by the owning place/view.
- A place expression in a **reading context** yields:
  - a copy if its type is Copy;
  - a borrowed view if a borrow/auto-borrow is expected or the value is non-Copy and
    accessed through an index/borrow;
  - a move only if the place is movable (owned local/field not behind a borrow or
    index) and the context consumes ownership.
- An **owning context** is the initializer of `remember`, an argument to an owned
  parameter, `give back`, a struct/choice constructor field, a list literal element in
  an owned list literal (elements are moved), `box(e)`, `share(e)`, the receiver of an
  `owning this` method, the box operand of `unbox(e)`, and the scrutinee of `inspect
  moving`. `unbox(e)` consumes a `box of T` and yields an owned `T`.
- **Reading through views.** When a place expression has type `borrowed T` or
  `changing T` (for example a pattern binding from a non-moving `inspect` or a value
  reached through the result of `get`), field access, indexing, method calls, `show`,
  `inspect` and operator operands read through the view implicitly. If `T` is Copy the
  value is copied; otherwise it is reborrowed with the view's permissions and cannot
  be moved out. Passing such a view where an owned `T` is expected is an error.
- No expression has type `void`; procedures return `nothing`. An expression used as a
  statement MUST have type `nothing`.

## 3. Primitive operations and operator typing

Word operators desugar as follows. No operator has an implicit conversion.

| Operator | Operand types | Result | Notes |
| --- | --- | --- | --- |
| `plus`, `minus`, `multiplied by` | same integer type or both `decimal` | same | integers wrap modulo 2^width |
| `divided by` | same integer or `decimal` | same | integer division truncates toward zero; division by zero or `MIN / -1` traps |
| `modulo` | same integer | same | sign of dividend; divisor 0 traps; `MIN modulo -1` traps |
| `minus` (unary) | integer or decimal | same | wrapping for integers |
| `bitwise and/or/exclusive or`, `bitwise not` | same integer type | same | bitwise on two's-complement bits |
| `shifted left by`, `shifted right by` | left integer as above; right operand same integer? | left type | see below |
| `is equal to`, `is not equal to` | same type (primitive, text, or implementing `Equal`) | `truth` | |
| `is less than`, `is greater than`, `is at most`, `is at least` | same type implementing `Ordered` (or integer/decimal/text primitives) | `truth` | |
| `joined with` | `text`, `text` | `text` | allocates a new text |
| `and`, `or` | `truth`, `truth` | `truth` | short-circuit, left-to-right |
| `not` | `truth` | `truth` | |
| `convert E to T` | primitive conversions only (§3.2) | T | checked/trapping |

- **Shifts:** the right operand must be an integer (any integer type); it is treated
  as a non-negative count. If the count is negative or ≥ bit width of the left type,
  the result is `0` for left shift and logical right shift, and the sign fill (`0` or
  all ones) for arithmetic right shift on signed integers. No undefined behaviour.
- **Equality** for built-ins is structural for optionals/results/arrays? v0.1: `Equal`
  is built-in for scalars, `text`, `truth`, `nothing`, and `Handle of T`. Lists, maps,
  arrays, structs, choices, boxes, shared values and functions do NOT implicitly
  support `is equal to`; use an explicit `implement Equal` for user types. (Arrays of
  Copy types are not implicitly comparable in v0.1.)
- **Text ordering** is lexicographic by Unicode scalar value.
- `decimal` equality follows IEEE-754 (`NaN is equal to NaN` is `false`; `-0.0` equals
  `0.0`). Ordering with `NaN` is `false` for all four comparisons. Decimal literals in
  v0.1 may not denote NaN or infinity; runtime operations may produce them (e.g.,
  `0.0 divided by 0.0` yields NaN per IEEE-754? No: floating division by zero follows
  IEEE-754 and does NOT trap; only integer division by zero traps).
- Boolean `and`/`or` evaluate the right operand only when needed. Other binary
  operators evaluate left then right.

### 3.1 Integer overflow

Unsigned and signed integer `plus`, `minus`, `multiplied by`, unary `minus` and shifts
wrap modulo 2^width (two's complement). Overflow is defined, never UB, and not a trap.
Checked variants are standard-library functions returning `option of T`.

### 3.2 `convert`

`convert E to T` is well-typed only for primitive numeric/truth/text conversions:

- integer → integer of any width/signedness: value is converted if representable in
  the target; otherwise the program **traps** at that conversion (runtime check);
- `decimal` → integer: truncates toward zero, then traps if out of range or NaN/infinite;
- integer → `decimal`: rounds to nearest (ties to even per IEEE-754); values beyond
  exact range round normally;
- `byte` etc. are integers;
- `truth` → integer: `false`→0, `true`→1; integer → `truth` is NOT allowed (use
  comparison);
- `whole number`, `natural number`, `decimal`, `truth` → `text`: canonical decimal /
  `true`/`false` representation;
- `text` → numeric: NOT allowed via `convert` (parsing is fallible; use
  `mathematics.parse_whole_number` etc.).
- No conversion between unrelated types, no user-defined conversions.

## 4. Bindings, variables and scoping

- `remember name [as T] = e`:
  - if `T` is present, `e` is checked against `T` and moved/copied/borrowed as required;
  - otherwise `T` is synthesized from `e`; if `e` is a place of non-Copy type in a
    reading context where inference cannot choose between borrow and move, the binding
    is an owned move when the place is movable, otherwise a compile-time error asking
    for `clone` or an explicit type.
  - The binding is an owned, mutable local place unless its type is a borrow/view.
  - Re-`remember` of the same name in the same scope is an error; shadowing in nested
    scopes or by pattern/case/loop/closure parameters is allowed and creates a new
    binding.
- `set place to e`: `place` must be a mutable place (owned local not borrowed, field
  reachable through an owned mutable place or `changing` view, list/array index
  through such a place, or a `changing` binding). `e` must have the place's type. The
  old value is dropped before the new value is stored, unless it was moved out earlier.
  Assigning to an immutable constant, a `borrowed` view, or a moved/uninitialized place
  is an error.
- Constants are module-level only: `constant NAME [as T] = const_expr`, immutable.
- `attempt` success bindings and non-`changing` loop variables are immutable owned or
  borrowed bindings: they cannot be the target of `set` (an owned success binding may
  still be moved out of into a mutable `remember`). Pattern bindings from `inspect`
  are immutable views/copies and cannot be assigned. A `changing` loop variable is an
  exclusive view: `set x to v` writes the referenced element rather than rebinding the
  loop variable. Owned function and closure parameters are mutable local places and
  may be targets of `set`; `borrowed` parameters and an immutable `this` receiver may
  not. A `changing this` receiver permits writes through the view, not replacing
  `this`.

## 5. Functions and calls

- Each argument is checked against the corresponding parameter type:
  - owned `T`: argument is moved/copied; non-Copy must be movable;
  - `borrowed T`: argument must be a place or temporary; an immutable borrow is
    created (auto-borrow);
  - `changing T`: argument must be a mutable place; an exclusive borrow is created.
- Named arguments (`name = expr`) are valid only in structure construction. Calling a
  function with named arguments, or a structure with positional arguments, is an error.
- Calling a type name as a function constructs a structure; all fields must be
  supplied exactly once with named arguments. Calling `Choice.case(...)` constructs a
  choice case with exactly its fields positionally; a zero-field case is written
  `Choice.case` without parentheses. `Shape.circle` without parentheses is not a
  constructor call and is an error unless it names a zero-field case.
- Generic calls: see §6.
- Methods: `receiver.name(args)` requires `name` to be a method of a contract
  implemented by the receiver type (or a built-in method), visible in scope. Receiver
  mode:
  - default (method declared without receiver parameter): receiver is borrowed
    immutably; the call auto-borrows any place/temporary of the receiver type;
  - `changing this`: receiver must be a mutable place; exclusive borrow;
  - `owning this`: receiver is moved/copied into the method; the receiver place is
    consumed.
  For `shared T` receivers, only default methods (immutable) are callable; auto-deref
  borrows the inner value. For `box of T`, auto-deref applies for field access/method
  calls/borrows.
- Explicit contract call: `Contract.method(receiver, args...)` may be used to
  disambiguate when two visible contracts provide the same method name. The receiver
  is the first argument and must be an implemented type; receiver mode still applies.
- Return paths: a function with return type other than `nothing` MUST `give back` (or
  diverge by a trap? no trap expression in v0.1; every reachable path must return or
  loop forever). `give back e` is required to have `e` for non-`nothing`; `give back`
  without expression (or `give back nothing`) is valid only for `nothing`.

## 6. Generics, contracts and bounds

### 6.1 Declarations

- `generic_parameters`: type parameters with optional bounds
  `T following Contract1 and Contract2`. A bound must be a contract (no type
  parameters in bounds in v0.1). Duplicate bounds are errors.
- Generic functions, structures, choices and contracts use type parameters in their
  signatures/fields/cases. Type parameters are in scope throughout the declaration body.
- A generic function's type parameters must be inferable from arguments and/or the
  expected return type; otherwise a call without enough context is an ambiguity error
  (`E0306`).

### 6.2 Instantiation and monomorphization

- At a call/construction, fresh type variables replace the declaration's parameters.
  Parameter checking and the expected return type generate equalities; first-order
  unification computes a substitution. Occurs-check fails with an "infinite type"
  error. Unresolved type variables are errors (`E0306`). There is no explicit
  call-site type-argument syntax in v0.1; type arguments are determined by arguments
  and expected-type context.
- Before the body is checked for a concrete instantiation, each bound is verified: the
  type argument must implement every bound contract (`E0305`). Monomorphization is a
  dedicated phase after type checking and before IR lowering. Only concrete type
  arguments are permitted; a type parameter, `Self`, inference variable or error type
  must never reach SIR or LLVM (`E0318` for malformed/wrong-arity instantiations or a
  missing native generic body). Code generation is per concrete instance, with
  identical `(function, concrete type arguments)` instances deduplicated and emitted
  deterministically.
- Generic recursion must converge on concrete type arguments. Expansion beyond the
  implementation's bounded nesting/instance limits is rejected with `E0319` and an
  instantiation-chain diagnostic; it is never silently truncated or lowered with a
  residual type parameter.
- Generic structures and choices keep parameterised layout templates; every concrete
  `Type::Named` instantiation is checked for exact arity and bounds. Generic choices'
  cases are constructed with type arguments inferred from fields and the expected type.
  A payload-free case value (for example `Tree.leaf`) uses the expected type to infer
  the choice's type arguments; `none`, `[]` and payload-free generic cases without
  context are ambiguity errors (`E0306`).
- Ownership, move and borrow rules are checked for each concrete generic function
  instance using its substituted concrete types, so Copy versus non-Copy behavior is
  enforced per instantiation.
- `new_list()` and `new_list(capacity)` and `new_map()` are prelude generic functions returning
  `list of T`/`map from K to V` whose type variables must be determined by the
  expected type (e.g. annotation or argument position).

### 6.3 Contracts and implementations

- A contract declares one or more method signatures plus optional supercontracts
  (`following`). A contract method has an implicit receiver `this` of type `Self`,
  borrowed immutably by default, or declared with `changing this` / `owning this` as
  the first parameter.
- `implement ContractType for Type ... end`:
  - all methods of the named contract and all its supercontracts MUST be implemented
    exactly once; extra methods are errors;
  - each implementation method signature must match the contract signature after
    substituting `Self := Type` and contract/type arguments, including receiver mode
    and parameter types (parameter names may differ);
  - the target type and contract must be local or built-in (no orphan implementations
    by default; v0.1 rule: either the contract or the type must be declared in the
    current module);
  - an implementation is visible in the module where it is declared and must be
    imported/available where method resolution occurs; duplicate overlapping
    implementations are errors.
- v0.1 limits: no default methods, no associated types, no generic methods, no
  generic user implementations, no dynamic dispatch. Built-in methods on list, map,
  array, text, option, result (`clone`, etc.) are provided as compiler-known contracts
  and prelude items.

### 6.4 Operator overloading

- For non-primitive operand types, `plus`, `minus`, `minus` (unary), `multiplied by`,
  `divided by`, `modulo`, `bitwise not`, `is equal to`/`is not equal to`, and the four
  ordering comparisons desugar to the corresponding contract method (`Addable`,
  `Subtractable`, `Multipliable`, `Dividable`, `Remainderable`, `Negatable`,
  `BitwiseNot`, `Equal`, `Ordered`). The contract must be visible and implemented.
- Both operands must have the same type; the result must match the contract signature;
  comparison results are `truth`.
- `Ordered` has supercontract `Equal`. `a is less than b` desugars to
  `a.compare(b) is less than 0`; `is greater than` to `> 0`; `is at most` to `<= 0`;
  `is at least` to `>= 0`. The zero comparisons are primitive integer comparisons.
- Overloading is NOT available for `and`, `or`, `not`, `joined with`, shifts, `convert`,
  `in`, indexing, range loops, `is`, or assignment.
- Operator overload implementations SHOULD preserve the documented semantics (e.g.
  equality reflexive on non-NaN values; ordering transitive for `Ordered`); violating
  laws is a logic error, not undefined behaviour, except that `PartialOrd`-like
  inconsistency only affects program logic. Division by zero in a user implementation
  is governed by the implementation's own operations; it need not trap unless it
  performs a primitive division.

## 7. Borrowed types: well-formedness positions

- `borrowed T` / `changing T` are permitted:
  - as function/method parameter types;
  - as function/method return types with elision (`ownership.md` §6);
  - as the type of a compiler-inferred local binding (`remember x = ...` may infer a
    borrow);
  - nested inside at most one `option of ...` or `result of ... or ...` in return
    types and local bindings that hold returned values (`option of borrowed T`); no
    other nesting.
- They are forbidden: in structure/choice fields; as type arguments to `list`, `map`,
  `array`, `box`, `shared`, user generic types, `Handle`, `Arena`, `Lock`, `ThreadHandle`,
  channel types; in closure capture types; in `external` signatures; in constant types;
  as `changing borrowed T`, `changing changing T`, `borrowed borrowed T`,
  `borrowed changing T`; as `changing` return types; as type arguments in contract
  bounds.
- `Self` cannot be borrowed/changing as a type argument; only as receiver/`Self` in
  signatures where the rules above apply.

## 8. Pattern matching and exhaustiveness

- Scrutinee types allowed: `choice`, `option`, `result`, `truth`, integer/decimal/text
  types, `box of T`, and types with an unsupported structure only via binding/wildcard.
- A pattern must be compatible with the scrutinee type:
  - `case Type.case(p1, ..., pn)` requires scrutinee type `Type` (or a generic
    instance) and exactly `n` subpatterns matching fields in order; the case must
    exist. A zero-field case is written `Type.case` with no parentheses.
  - `some(p)`, `none`, `success(p)`, `failure(p)` match the built-in choices; `box(p)`
    matches `box of T` and opens the box; the subpattern matches `T`.
  - A literal pattern requires a literal type equal to the scrutinee type; integer and
    decimal literal patterns are typed like literals (must fit/be representable).
  - A bare identifier binds the whole scrutinee (value if `inspect moving`, `T`; shared
    borrow if `inspect` without moving, `borrowed T`; Copy types in the non-moving
    case may be treated as copies for reads). Bindings are immutable in the case body.
  - `otherwise` matches anything and binds nothing.
- A case may have a guard: `case pattern guarded by condition block`. The
  `condition` expression must have type `truth`. It is evaluated only after the
  pattern matches, with the pattern bindings in scope as **read-only** bindings;
  moving a non-Copy binding out of a guard (`consume(x)` where `x` is a guard-bound
  pattern binding and `consume` takes ownership) is an `E0404` error. If the guard is
  false, matching continues with the next case. A failed guard does not consume a
  moving scrutinee or its payload bindings.
- Coverage: unguarded cases contribute coverage; guarded cases do not (a guard may
  fail even if the pattern matches). For a `choice`, all cases must be covered by
  unguarded cases unless a binding/`otherwise` catch-all appears. For `option`:
  `some` and `none`. For `result`: `success` and `failure`. For `truth`: `true` and
  `false` (or catch-all). Integer/decimal/text patterns always require a catch-all.
  A `box(p)` coverage depends on `p`.
- Unreachable pattern cases (a case that can never match given earlier unguarded
  cases) are compile-time errors. An `inspect` without `otherwise` must be exhaustive.
- `inspect moving e` consumes `e` (move/copy); bindings own payloads. `inspect e`
  without `moving` evaluates `e`: if `e` is a place, it is borrowed for the duration of
  the inspect; if `e` is already a borrowed view, its borrow is reused; if `e` is a
  temporary, it lives for the inspect. Non-Copy bindings in a non-moving inspect are
  borrowed views.
- A binding inside a case is scoped to that case body. Case bodies have their own
  lexical block (locals declared inside do not escape).

## 9. Statement and control-flow rules

- `when e ...`: `e` MUST have type `truth`. All branches are checked against the
  enclosing expected context (function return, definite assignment).
- `repeat for each n from a to b`: `a` and `b` MUST have type `whole number` (or
  integer literal typed as whole number); `n` is an immutable `whole number` bound each
  iteration to `a, a+1, ..., b` inclusive; if `a > b` the loop runs zero times.
  Overflow of the counter at the maximum value terminates the loop after that
  iteration (no wrap-around infinite loop).
- `repeat for each x in e`: `e` must be `list of T`, `array of T with N` (iterate
  values), `text` (iterates one-scalar `text` chunks? v0.1: iteration over text is not
  supported; use `strings` module functions), or an iterator accepted by a future
  protocol (not in v0.1). In v0.1 collections allowed: `list of T` and `array of T with
  N`.
  - `[changing]` present: requires `e` to be a mutable place (list) or owned array
    place; binds each element by exclusive view (`changing T`); the collection is
    exclusively borrowed for the whole loop, so it cannot be used/resized/assigned in
    the body except through the loop variable. Not allowed with `moving` or with
    arrays? Arrays: changing binding of array elements is allowed (`set x to ...`
    updates the element).
  - `moving` present: consumes `e` (must be movable/copyable); each iteration binds an
    owned `T` moved out of the collection; if the loop is left early, remaining
    elements (and the current unbound element) are dropped in order.
  - neither: borrows `e` immutably for the whole loop; `x` is bound as `borrowed T`
    for non-Copy T and as a Copy value for Copy T (a copy for reading). The collection
    cannot be mutated/moved while the loop is running.
- `repeat for each key k and [changing] value v in e`: `e` must be `map from K to V`.
  `k` is immutable (a Copy copy for Copy K, otherwise a borrowed view); `v` is a
  Copy copy or borrowed view unless `changing value` is written, in which case it is
  an exclusive `changing V` view. The map remains borrowed for the full loop, so
  insertion, removal, replacement of entries or moving/dropping the map is forbidden
  in the body. Map iteration order is unspecified and can change after structural
  mutation. With `moving`, the map is consumed and each occupied key/value pair is
  transferred into owned loop bindings; unvisited entries are destroyed on early
  exit. Hash-table iteration order is unspecified.
- `repeat while e`: `e` must be `truth`; evaluated before each iteration.
- `stop repeating`: exits the nearest enclosing loop. `continue repeating`: starts the
  next iteration of the nearest enclosing loop. Both are errors outside a loop.
  Dropping behavior on early exit follows `ownership.md` §4.
- `attempt e [as x] otherwise p B end`: `e` must be `result of T or E`.
  - If `x` is present, on success `x: T` is bound and definite after `end`; if `x` is
    omitted, `T` must be `nothing`.
  - `p` is bound as `E` (a copy if Copy, otherwise an owned value moved out of the
    failure payload) in `B`.
  - `B` may fall through; after `end`, `x` is definitely initialized only if `B`
    diverges on all paths (return, loop jump, or a trap-free non-terminating
    construct). Uses of `x` before initialization are errors.
  - `e` is evaluated once; no exception or unwinding exists.
- `within scratch region B end`: `B` is checked in a new region context for
  allocation-escape rules (`ownership.md` §7); local values allocated in the region do
  not outlive it.
- `unsafe B end`: permits `store` statements, `external` calls, raw-pointer-typed
  expressions and the raw pointer intrinsics. Safe code restrictions still apply to
  non-raw values.
- `inspect` must be exhaustive as in §8.

## 10. Definite initialization / moves (typing interface)

The type checker records for every `remember`, binding and parameter an ownership
state (owned, borrowed, moved, uninitialized). Control-flow-sensitive checks
(ownership doc §3) reject reads, moves, borrows and drops of uninitialized or moved
places. Branching on `when`/`inspect` merges states: a place is uninitialized after
the join if it is uninitialized on any reachable branch; loop back-edges require a
fixpoint (a place moved in the loop body is uninitialized at the loop head on the next
iteration).

## 11. Compile-time evaluation

A constant initializer is evaluated at compile time if it consists only of:
literals and `nothing`/`none`; references to previously declared constants; `convert`
with statically known result; unary/binary primitive operators and comparisons; `and`/
`or`/`not`; `joined with`; list/array literals; structure and choice constructors;
`box` is NOT const-allowed; `clone`/`new_list`/`new_map`/`shared`/`threads.*` etc. are
not const-allowed. Constant division/modulo by zero, trapping `convert`, or overflow
of a typed constant operation is a compile-time error (integer wrap is not a trap, so
it is allowed and wraps). Array lengths must be constant `natural number` values.

## 12. Compile-time properties (summary)

`Copy` (structural, no Cleanup, no heap/borrow/shared/function; `Handle`, raw pointers
and `Lock`? Lock is non-Copy), `Cloneable` (contract; built-in impls for primitives,
text, list/map/array/box/option/result/choice/struct when fields Cloneable where
implemented; user types must implement explicitly if fields include non-Cloneable
values or to opt in), `Cleanup` (contract; drops), `Equal`, `Ordered`, `Displayable`,
`Hashable`, `Sendable`/`Shareable` (defined in `concurrency.md` §2). The compiler
derives Copy only; all other contracts require `implement` except the documented
built-in implementations. Full signatures are in `standard-library.md`.
