# Proposed type-system design

**Status:** Phase 1 proposal. Normative typing rules are in
`specification/type-system.md`; this document explains the design and its rationale.

## 1. Goals

- Static, strong, nominal typing with local type inference.
- No implicit conversions that can lose information, fail, or change meaning.
- Generics with explicit declaration and call-site inference, compiled by
  monomorphization (zero-cost).
- Contracts (interfaces) for bounded polymorphism and operator overloading, with
  explicit implementations only.
- Exhaustive pattern matching over algebraic data types, optionals and results.
- Null-free references: optionality is explicit in `option of T`.
- Errors as values: `result of T or E`; no exceptions.
- Ownership and mutability properties are part of typing (`borrowed`, `changing`,
  `shared`, `Copy`, `Cleanup`, `Sendable`, `Shareable`).

## 2. Type grammar (surface)

```
type ::= "whole number" | "natural number" | "small whole number" | "byte"
       | "decimal" | "truth" | "text" | "nothing"
       | "option" "of" type
       | "result" "of" type "or" type
       | "list" "of" type
       | "map" "from" type "to" type
       | "array" "of" type "with" const_expr
       | "box" "of" type
       | "function" "from" "(" [ type { "," type } ] ")" "to" type
       | "borrowed" type | "changing" type | "shared" type
       | "raw pointer" "to" type
       | "Self"
       | qname [ "of" type { "," type } ]
```

Surface types are desugared into an internal representation:

- `whole number` = `Int(64, signed)`; `natural number` = `UInt(64)`;
  `small whole number` = `Int(32)`; `byte` = `UInt(8)`; `decimal` = `Float(64)`;
  `truth` = `Bool`; `text` = `Text` (owned UTF-8 string); `nothing` = `Unit`.
- Named types resolve through modules to `Adt(id, args)` (a structure or choice),
  `Contract(id, args)` (only in bounds), or a built-in.
- `Self` resolves to the implementing type inside a contract/implementation.
- `shared`, `borrowed`, `changing`, `box` are type constructors with restricted
  positions (section 8).
- `function from (A...) to R` is a closure/function value type: a callable taking owned
  or borrowed parameters as written and returning `R`.

## 3. Typing judgments and inference

Judgments used in the specification:

- `Γ ⊢ e : τ` — expression `e` has type `τ` in environment `Γ`.
- `Γ ⊢ e ⇐ τ` — checking mode: `e` is checked against expected type `τ`.
- `Γ ⊢ e ⇒ τ` — synthesis mode: `τ` is inferred from `e`.
- `Γ ⊢ s ⊣ Γ'` — statement `s` transforms environment `Γ` into `Γ'`, where `Γ'` may
  remove moved bindings (ownership state is part of the environment). Type checking
  and ownership checking are specified separately but share the typed AST.
- `Γ ⊢ p : τ ⇒ Δ` — pattern `p` matches a scrutinee of type `τ`, extending the
  environment with bindings `Δ`.

### 3.1 Bidirectional checking

- Every `remember` without an explicit type is synthesized; with a type annotation it
  is checked against that type.
- Function bodies are checked against declared return/parameter types. There is no
  implicit return value; `give back e` checks `e` against the return type.
- Struct literal fields are checked against the field types; missing, duplicate or
  unknown fields are errors.
- Choice constructors: type arguments are inferred from field argument types and the
  expected type; zero-field constructors and `none` require an expected type (or a
  unique resolution from the scrutinee in patterns).
- List literals synthesize `list of T` when unconstrained; under an expected
  `array of T with N` or `list of T` they check elementwise. Empty `[]` requires an
  expected type (or type ascription through the enclosing declaration).
- `new_list()` / `new_map()` are generic prelude functions whose type parameters occur
  only in the return type; they rely on the expected type from bidirectional checking.
- Numeric literals are polymorphic integers/decimals while checking: an integer
  literal takes an expected integer type if the value is in range; otherwise it
  defaults to `whole number`. A decimal literal takes an expected `decimal` or defaults
  to `decimal`. There are no other implicit numeric conversions.
- Closure parameters without type annotations are inferred from the expected
  `function from (...)` type; if no expected type is available, parameter annotations
  are required. Closure return type is inferred from `give back` statements and the
  single-expression body; all returns must unify.
- `inspect` patterns are checked against the scrutinee type; constructor patterns
  bind field types (by value for `inspect moving`, by shared borrow for `inspect`);
  binding patterns bind the whole scrutinee; literal patterns must be compatible.

### 3.2 Unification and generic calls

Function calls to generic functions (and generic constructors) allocate fresh
metavariables for the declaration's type parameters. Parameter checking produces
equations; the expected return type (if known) also contributes. Unification is
first-order syntactic equality with no subtyping; occurs-check prevents infinite types.
After solving, remaining unconstrained metavariables must be determined by the expected
type or reported as ambiguous (with a fix: add a type annotation to a binding or
parameter). Defaulting applies only to numeric literals as described above, not to
generic type variables.

There is no Hindley–Milner let-generalization for ordinary bindings: a closure bound
with `remember` has a monomorphic function type (possibly with inferred parameter
types from an annotation). Polymorphism comes only from declared generic functions,
structures, choices and contracts. This keeps inference predictable and type errors
local.

### 3.3 Function subtyping?

None in v0.1. `function from (A) to R` is invariant in its parameter and result types.
Mutability of parameters is part of the type (`changing T` is not a subtype of `T`).
Auto-borrowing is a call-site coercion, not subtyping of function values.

## 4. Nominal data types

### 4.1 Structures

`define structure Student ... end` introduces a nominal product type with named fields.
Construction: `Student(name = "Saad", age = 20)`. Fields are accessed with `.field`;
assigning to a field requires an owned mutable place or a `changing` view, and is
checked by the borrow checker. Fields are never optional or null.

### 4.2 Choices (tagged unions / algebraic data types)

`define choice Shape ... end` introduces a nominal sum type with cases:

```
define choice Shape
    case circle with radius as decimal
    case rectangle with width as decimal and height as decimal
    case point
end
```

- Construction: `Shape.circle(2.0)`, `Shape.rectangle(3.0, 4.0)`, `Shape.point`.
- Pattern: `case Shape.circle(r)`, `case Shape.rectangle(w, h)`, `case Shape.point`.
- Cases are identified by `Type.case`; case names are scoped to their type.
- Recursive types must go through `box of T`, `list`, `map`, `shared`, or arena
  handles to have finite size. A structure or choice that contains itself by value is a
  compile-time error.
- Exhaustiveness: an `inspect` over a choice must mention every case, or include an
  `otherwise`/binding catch-all. For `option`/`result`, `none`/`some` and
  `failure`/`success` similarly. `truth` requires `true` and `false` or a catch-all;
  integer/text/decimal patterns always need a catch-all. Unreachable cases are errors
  (or warnings only behind a future flag; v0.1 reports unreachable case errors).
- Generic choices and structures have explicit type parameters; type arguments are
  inferred at construction.

### 4.3 Optionals and results

- `option of T` has cases `none` and `some(value)`; built-in choice.
- `result of T or E` has cases `success(value)` and `failure(problem)`; built-in choice.
- No null, no implicit unwrapping, no truthiness. `while`/`when`/`not` require `truth`.

## 5. Contracts, bounds and operator overloading

A contract declares method signatures with an implicit receiver `this`:

```
define contract Ordered following Equal
    define compare with other as borrowed Self giving whole number
end
```

- The receiver is borrowed immutably by default. `with changing this ...` declares an
  exclusive receiver; `with owning this` declares a consuming receiver.
- Implementations are explicit and nominal: `implement Ordered for Widget ... end`.
  There is no structural typing in v0.1.
- Contract inheritance is supported through `following` on contract declarations; an
  implementation must also implement inherited contracts, and a bound `T following
  Ordered` implies `T following Equal`.
- Bounds on generic parameters: `of T following Ordered and Displayable`. Bound checks
  are performed when a generic function/type is instantiated. Monomorphization
  resolves all method calls statically.
- Contract methods called through a bound or concrete receiver use method-call syntax
  `value.method(args)`; resolution considers contracts in scope that the receiver type
  implements. Ambiguity (two contracts with the same method in scope) is an error; the
  explicit form `Contract.method(value, args)` resolves it.
- v0.1 limits: contracts have no default method bodies, no associated types, no const
  generics; implementations are for concrete types (except compiler-provided generic
  built-ins); dynamic trait objects (`any Contract`) are not in v0.1.
- Method generics are not in v0.1. Methods use only the contract's and type's type
  parameters; the generic behaviour needed by the standard library (e.g. `with_lock`
  returning an arbitrary `R`) is provided as free generic functions.

### 5.1 Built-in operator contracts

Operators are syntax for primitive operations on built-in types or methods of
predefined contracts for user types. Overloading is limited to:

| Operator | Contract / method | Result |
| --- | --- | --- |
| `plus` | `Addable.add(borrowed this, borrowed other)` | `Self` |
| `minus` (binary) | `Subtractable.subtract` | `Self` |
| `multiplied by` | `Multipliable.multiply` | `Self` |
| `divided by` | `Dividable.divide` | `Self` |
| `modulo` | `Remainderable.remainder` | `Self` |
| `minus` (unary), `bitwise not` | `Negatable.negate`, `BitwiseNot.invert` | `Self` |
| `is equal to`, `is not equal to` | `Equal.equals` | `truth` |
| `is less than`, `is greater than`, `is at most`, `is at least` | `Ordered.compare` (implies `Equal`) | `truth` |
| `joined with` | text primitive only | `text` |
| `bitwise and/or`, `shifted left/right by` | integer primitives only | same integer type |

Restrictions: both operands must be the same type `Self`; result types are fixed as
above; `and`, `or`, `not`, `is equal to` by identity, assignment, `in`, indexing and
ranges cannot be overloaded; overloaded operations must be documented as obeying the
same algebraic intent as primitives (the compiler does not prove laws); there are no
implicit conversions in operator resolution. `Equal` and `Ordered` are not automatically
implemented for user types; a type owner writes an `implement` block.

## 6. Built-in marker properties

These are compile-time properties, not user-implementable contracts in v0.1:

| Property | Definition | Use |
| --- | --- | --- |
| `Copy` | Structural: scalars, `Handle of T`, `raw pointer to T`, `nothing`, arrays and structs/choices whose fields are Copy; never `Cleanup` implementors, `text`, `list`, `map`, `box`, `shared`, `function` | Implicit duplication on assignment/pass |
| `Cloneable` | Contract with `clone(borrowed this) -> Self`; built-in for all Copy types and standard containers; user types implement explicitly or use `clone` fieldwise | `clone(x)` |
| `Cleanup` | Contract with `clean_up(changing this) -> nothing`; compiler calls it on drop | Deterministic destructors |
| `Sendable` | Values safe to transfer to another thread: scalars, text/list/map/box/choice/struct of Sendable owned values, `shared T` where `T` is Shareable, `Lock`, channels, `Handle of T`, closures whose captures are Sendable. Never borrowed/changing/raw pointers | `threads.start`, channels |
| `Shareable` | `Sendable` values with no interior mutability; all immutable owned data and built-in sync handles | `share(x)`, `shared T` |
| `Displayable` | Contract `to_text(borrowed this) -> text`, built-in for primitives/text and compositional containers; required by `show` | Output |

`Handle of T` is Copy/Sendable/Shareable regardless of `T` for its own value; using it
still requires access to the arena holding `T`.

## 7. Mutability

Mutability is a property of places and views, not of types:

- A local binding introduced by `remember` is an owned mutable place; `set x to v`
  replaces/drops the old value. Constants are immutable.
- A `borrowed T` view allows reads only; `set`, moving out, or calling a
  `changing`-receiver method is rejected.
- A `changing T` view allows reads and writes; `set` on a `changing` binding writes
  through to the referenced place (it does not rebind the view). Passing a `changing`
  parameter onward reborrows it; calling a `changing` method on a `changing` place
  reborrows for the call.
- Fields reached through a `shared T` are read-only in safe code; `changing T` never
  points into `shared` data.
- `Cleanup` implementors are never Copy; `set` on an owned value drops the old value
  before storing the new one (and also drops on function exit of the new value's owner).

## 8. Where borrowing types may appear

- Parameters (including receivers), return types (with elision rules), and
  compiler-inferred local binding types.
- Nested inside `option`/`result` only in signatures/returned values and locals that
  hold the result (e.g. `option of borrowed T`).
- Not allowed: struct/choice fields, type arguments to `list`, `map`, `array`, `box`,
  `shared`, user generic types, closure captures (captures are owned), `Sendable` thread
  data, or contract bounds.
- `shared T` requires `T` to be an owned type (no borrows/raw pointers, no `Cleanup`?
  `Cleanup` is allowed: inner value is dropped when the last shared handle drops).
- `box of T` requires an owned `T`; `box of borrowed T` is invalid.
- `raw pointer to T` is allowed only in `unsafe` code, `external` declarations and
  raw-pointer intrinsics; it is not Sendable.

## 9. Compile-time constants

`constant NAME [as Type] = expr` is evaluated at compile time using the const
evaluator. Supported const expressions: literals, references to other constants,
parentheses, unary/binary operators on primitive/truth/text values, `convert` when it
is statically valid, list/array literals of constants, struct/choice constructors, and
calls to a small set of `const`-eligible prelude functions (v0.1: none user-defined).
Errors (division by zero, out-of-range conversion, unknown constant, non-const call)
are compile-time errors. Array lengths must be `natural number` constants (non-negative
whole numbers within target limits). Const evaluation never allocates at runtime.

## 10. Formal progress and soundness obligations

The type system is intended to satisfy:

- **Preservation:** a well-typed step does not change the type of a value or place.
- **Progress:** a well-typed closed program either is a value, takes a step, performs
  defined output, or reaches a defined trap (bounds, division by zero, explicit trap,
  failed `unreachable`? none in v0.1). Stuck states are not reachable in safe code.
- **Memory safety:** well-typed safe programs cannot access uninitialized, freed or
  out-of-bounds memory, or have data races (subject to the ownership/borrow rules and
  primitive library soundness).
- **Exhaustiveness:** `inspect` never falls through without matching.
- **Determinism of types:** inference has a principal solution (most general unifier)
  for the first-order constraints, or reports ambiguity.

Machine-checked proofs are not part of Phase 1; the conformance suite, negative tests
and runtime sanitizers are the practical validation plan. A future Coq/Lean/Agda
mechanization of the core calculi is a documented research option, not a v0.1
deliverable.

## 11. Deliberate limitations

- No subtyping, union types, intersection types, higher-kinded types, or associated
  types.
- No implicit conversions beyond literal adoption and auto-borrow/auto-deref coercions.
- No dynamic dispatch/trait objects; no variance annotations (containers are invariant).
- No generic user implementations and no generic methods.
- No user-defined operator symbols beyond the listed contracts.
- No `const` functions, macros, or compile-time reflection.

These limits keep the first compiler tractable and the specification testable; each is
a candidate for post-v0.1 ADRs.
