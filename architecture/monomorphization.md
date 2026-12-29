# Generic monomorphization (Milestone 17)

**Status: implemented.** `sushi-mono` is the dedicated phase between type
checking/ownership interfaces and SIR lowering. It discovers every concrete
generic function instance reachable from a module, validates concrete types and
contract bounds, rejects non-converging instantiation chains, and assigns
deterministic collision-free symbols. `sushi-lower` consumes the resulting
`MonoProgram`; no unresolved type parameter reaches SIR or LLVM.

## 1. Phase position

```
source → syntax → HIR → types (generic inference) → mono → per-instance ownership checks → lower → SIR → LLVM
```

- Generic function declarations remain **templates** in the AST/interface. They
  are not lowered directly and are skipped by the normal whole-module ownership
  walk; every concrete instance discovered by `sushi-mono` is checked separately
  with `sushi-ownership::check_ownership_instance`.
- Generic structures and choices remain parameterised layout templates in the
  interface. Every concrete `Type::Named` instantiation is validated for
  arity/bounds and lowered using the canonical `DataLayout`. Concrete recursive
  generic choices (for example `Tree of Tracked`) receive recursive drop glue
  generated from the concrete instantiation.

## 2. Discovery and validation (`sushi-mono`)

`monomorphize(module, interface, catalog, typed) -> Result<MonoProgram, DiagnosticBag>`:

1. **Root scan.** Non-generic functions, implementation methods and constants
   are walked with the typed side tables. Generic declarations are not roots.
2. **Demand collection.** A monomorphized call is a `ResolvedCall::Function`
   whose target declaration has generic parameters. Its concrete type arguments
   are substituted with the enclosing instance environment. Identical demands are
   cached by symbol (deduplication).
3. **Concrete validation.** `validate_type` rejects any `Type::Parameter`,
   `Type::SelfType`, `Type::Variable` or `Type::Error` in a concrete type
   argument, substituted signature, binding or instruction type. Named structure
   and choice instantiations are checked for exact arity and every declared bound
   is checked with `implemented_contract` (built-in and user-defined contracts).
   The same validation covers structure/case construction and method receiver
   types.
4. **Local body requirement.** A demanded generic function must have a local AST
   body in the module being compiled. An imported generic function has only an
   interface signature and is rejected with `E0318` rather than emitting a call
   to an unavailable body.
5. **Expansion control.** Depth is limited by `MAX_INSTANCE_DEPTH = 64` and the
   number of distinct instances by `MAX_INSTANCES = 4096`. Exceeding either limit
   produces `E0319` with the offending instance and a bounded instantiation
   chain. Ordinary recursion whose type arguments converge is cached and
   terminates normally.
6. **Deterministic output.** `MonoProgram.instances` is sorted by symbol.
   `symbol_for(canonical, arguments)` resolves lowering call targets without any
   worklist or demand mutation during lowering.

### Symbol encoding

`monomorphized_symbol(canonical, arguments)` emits `__sushi_mono__` followed by
length/tag-prefixed hexadecimal structural encodings of the canonical function
name, type-argument count and each concrete type. It is injective for distinct
`(canonical, arguments)` pairs and contains only ASCII alphanumerics and `_`.

The LLVM emitter's `mangle_symbol` is also injective: `__s` prefix, ASCII
alphanumerics copied, `_` escaped as `__`, and every other byte as `_hh`
(hex). This prevents punctuation/underscore collisions and guarantees distinct
Sushi symbols remain distinct in LLVM IR and at link time.

## 3. Lowering and verification

- `sushi-lower::lower_module` takes `MonoProgram` as an explicit argument. It
  lowers concrete functions first, then each `MonoProgram` instance in sorted
  order with substituted parameter/result types, and resolves generic call
  targets through `symbol_for`.
- Recursive drop-glue collection walks concrete types reachable from lowered
  functions plus non-generic recursive declarations; unresolved templates are
  skipped and never emitted as concrete SIR functions.
- `sushi-ir::verify_module` rejects unresolved types (`Parameter`, `SelfType`,
  `Variable`, `Error`) in function signatures, parameters, instruction types,
  call results, conversion targets, field types and defined values. Layout
  templates (`structs`/`enums`) may contain `Type::Parameter` only for names
  declared in their generic parameter list; named type arities are validated.
- SIR/LLVM cannot observe an unresolved generic parameter: the verifier and
  lowering both fail closed instead of silently substituting a placeholder.

## 4. Per-instance ownership

`check_ownership_instance(module, interface, catalog, typed, canonical,
substitutions)` constructs a synthetic single-declaration module, a cloned
interface with the target signature substituted, and substituted typed side
tables. The ordinary CFG/ownership checker then checks the generic body using the
concrete type's Copy/move/borrow semantics. This catches errors such as moving a
non-Copy `T` twice or moving out of a borrowed `T`, which a template-only check
with an unresolved parameter could miss. Call argument handling in the ownership
checker also substitutes `type_arguments` into parameter types.

## 5. Diagnostics

| Code | Meaning |
| --- | --- |
| `E0305` | Concrete type argument does not implement a required contract bound. |
| `E0306` | Concrete type argument is unresolved/ambiguous (including payload-free generic choice values without an expected type). |
| `E0318` | Invalid instantiation: wrong generic arity, malformed concrete type, or a generic function body unavailable for native monomorphization (e.g. imported generic). |
| `E0319` | Expanding generic instantiation (depth/instance cap exceeded; bounded instantiation chain reported). |
| `E0201` | Duplicate declaration (including duplicated generic function declarations). |

## 6. Tests and evidence

- `sushi-mono/tests/monomorphize.rs` (7): dedup/sort/determinism, convergent
  recursion, user bounds, missing bounds, unresolved parameters, wrong arity,
  expanding recursion diagnostic chain, imported generic rejection, injective
  symbol encoding.
- `sushi-lower`/`sushi-driver/tests/generics_native.rs` (9): generic functions,
  structures, choices, nested options, recursion, contract bounds (built-in and
  user), generic cleanup/box ownership, recursive generic choice cleanup,
  payload-free generic choice expected-type inference, deterministic LLVM IR,
  diagnostics/no-panic cases, imported generic rejection, `examples/generics`.
- `sushi-ownership/tests/generic_instances.rs` (2): concrete Copy vs non-Copy
  move behavior and borrowed parameter rejection.
- `sushi-ir/tests/concrete_types.rs` (2): verifier rejects unresolved types and
  validates template parameters/arity.
- `sushi-llvm/tests/mangling.rs` (1): injective, safe, deterministic mangling.

## 7. Known limitations

- Sushi has no explicit call-site generic argument syntax; instantiation is
  inferred from arguments and the expected type/return context. A generic call
  whose type variables cannot be determined is `E0306`.
- Native monomorphization requires a local generic body. Imported generic
  functions can be type-checked through interfaces but are rejected natively with
  `E0318` until cross-module instance generation is implemented.
- Generic methods, generic user implementations and trait objects remain outside
  v0.1; closures are not natively lowered yet (Milestone 19).
- Templates are type-checked/inferred once and their bodies are ownership-checked
  per concrete instance; an error only present for some concrete ownership type
  is reported when that instance is demanded.
- Code size grows with the number of concrete instances (bounded by
  `MAX_INSTANCES`); there is no shared generic/erasure representation yet.
