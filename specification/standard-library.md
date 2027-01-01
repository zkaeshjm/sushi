# Standard library

**Status:** Normative interfaces for Sushi 0.1-draft. The library is specified before
it is implemented; sources will live in `standard-library/` with runtime primitives in
`runtime/`. Signatures below are the required public surface for v0.1; additional
functions may be provided by implementations only if they do not change specified
programs, and will be added to this chapter when standardized.

## 1. Prelude (implicitly available in every module)

### 1.1 Core types and constructors

Primitive types (`whole number`, `natural number`, `small whole number`, `byte`,
`decimal`, `truth`, `text`, `nothing`), built-in generic types (`list`, `map`, `array`,
`box`, `option`, `result`, `shared`), and `Problem` are always in scope.

- `Problem` is a built-in structure with one field: `message is text`. It implements
  `Displayable` (text is `message`), `Cloneable`, and `Equal` (message equality).
- `some(e)`, `none`, `success(e)`, `failure(e)`, `nothing`, `box(e)` and
  `unbox(e)` are built-in expression forms; `box(p)` is a pattern. `unbox(e)`
  consumes a `box of T` and produces the owned `T` (see `memory-model.md` §5).
- `new_list of T giving list of T` — creates an empty list; `T` is inferred from the
  expected type (`remember xs as list of whole number = new_list()`).
- `new_map of K following Hashable, V giving map from K to V` — creates an empty map;
  inferred from the expected type.
- `clone of T following Cloneable with value as borrowed T giving T` — equivalent to
  `value.clone()`; auto-borrows its argument.
- `share of T with value as T giving shared T` — requires `T` Shareable; moves `value`
  into a new reference-counted allocation (see `concurrency.md` §2).

### 1.2 Core contracts

All method signatures below use the implicit borrowed receiver unless a receiver
parameter is written. `Self` is the implementing type.

```
define contract Cloneable
    define clone giving Self
end

define contract Equal
    define equals with other as borrowed Self giving truth
end

define contract Ordered following Equal
    define compare with other as borrowed Self giving whole number
end

define contract Addable
    define add with other as borrowed Self giving Self
end

define contract Subtractable
    define subtract with other as borrowed Self giving Self
end

define contract Multipliable
    define multiply with other as borrowed Self giving Self
end

define contract Dividable
    define divide with other as borrowed Self giving Self
end

define contract Remainderable
    define remainder with other as borrowed Self giving Self
end

define contract Negatable
    define negate giving Self
end

define contract BitwiseNot
    define invert giving Self
end

define contract Displayable
    define to_text giving text
end

define contract Cleanup
    define clean_up with changing this giving nothing
end

define contract Hashable following Equal
    define hash giving natural number
end
```

Built-in implementations required:

- **Cloneable:** all Copy types; `text` (deep copy); `list of T` if `T Cloneable`;
  `map from K to V` if `K, V Cloneable` (and Hashable for K); `array`, `box`,
  `option`, `result` of Cloneable types; `shared T` (clones the handle, any `T`);
  `Lock of T` (clones the handle, any Sendable `T`); `ChannelSender of T` (clones the
  sender handle); `Problem` (deep-clones its Text message); `Handle of T` (Copy).
  User structures/choices do NOT get automatic Cloneable; implement it explicitly.
- **Equal:** all integer types, `byte`, `truth`, `text`, `nothing`, `Problem`,
  `Handle of T` (index+generation equality), `option of T` if `T Equal`,
  `result of T or E` if `T,E Equal`. User types implement explicitly. (`decimal` uses
  IEEE comparisons directly; `Ordered` is not implemented for `decimal` or `truth`
  unless a user wrapper implements it.)
- **Ordered:** integers, `byte`, `text` (Unicode scalar lexicographic order). `compare`
  returns a negative value, zero, or a positive value of type `whole number`; built-in
  implementations return -1, 0, or 1.
- **Addable / Subtractable / Multipliable / Dividable / Remainderable:** integer types
  and `decimal` (decimal Division follows IEEE-754). User types may implement.
- **Negatable / BitwiseNot:** integer types; decimal implements Negatable only.
- **Displayable:** integers (`convert ... to text`), `decimal`, `truth`, `text`
  (returns a copy), `nothing` (`"nothing"`), `Problem` (message),
  `option of T` / `result of T or E` if payloads Displayable (formats
  `some(...)`, `none`, `success(...)`, `failure(...)`), `list of T` if `T` Displayable
  (formats `[a, b, c]`), `array of T with N` similarly, `Handle of T` (decimal
  `index:generation`). User types implement explicitly.
- **Hashable:** integer types, `byte`, `truth`, `text`, `Handle of T`. Equality must be
  consistent with hashing for map correctness.
- **Cleanup:** no built-in types; users implement for resource types.

`show E` evaluates `E`, converts it to text via `Displayable` (auto-borrowing and
auto-dereferencing `box`/`shared`), writes the text followed by LF to standard output,
and flushes. Failure to write traps. `show` takes an expression without moving it
(borrows non-Copy values).

### 1.3 Expressions and statements (see grammar)

`remember`, `set`, `show`, `give back`, `when`, `repeat`, `inspect`, `attempt`,
`within scratch region`, `unsafe`, `stop repeating`, `continue repeating`, `store`.
Operator contracts and primitive operations are in `type-system.md` §3/§6.4.

## 2. Built-in collection / aggregate methods

These methods are available without imports when the receiver has the given type.
Method names on built-ins belong to compiler-known contracts; they cannot be
overridden by user implementations for built-in types.

### 2.1 `list of T`

| Method | Receiver | Signature |
| --- | --- | --- |
| `length` | borrowed | `define length giving natural number` |
| `capacity` | borrowed | `define capacity giving natural number` (allocated element slots) |
| `is_empty` | borrowed | `define is_empty giving truth` |
| `push` | changing | `define push with changing this and value as T giving nothing` |
| `pop` | changing | `define pop with changing this giving option of T` |
| `get` | borrowed | `define get with index as whole number giving option of borrowed T` (none if index < 0 or ≥ length) |
| `insert_at` | changing | `define insert_at with changing this and index as whole number and value as T giving nothing` (traps if index < 0 or > length) |
| `remove_at` | changing | `define remove_at with changing this and index as whole number giving T` (traps if out of range) |
| `clear` | changing | `define clear with changing this giving nothing` |
| `clone` | borrowed | `define clone giving list of T` (requires `T Cloneable`) |

- `[]` indexing: `xs[i]` where `i` has any integer type; evaluates to the element place
  for reads/writes. A negative index or index ≥ length **traps**. Copy elements copy;
  non-Copy reads through `xs[i]` borrow (`xs[i]` is not movable; use `pop`/`remove_at`/
  `get`+`clone` or a moving loop).
- List literals `[e1, e2, ...]` evaluate left-to-right and move/copy elements into a
  new list (or inline array when the expected type is `array of T with N`, in which
  case the length MUST equal `N`).
- `new_list()` starts with zero capacity. `new_list(n)` requests capacity for at least
  `n` elements; zero is valid. The allocator may round positive requests according to
  its growth policy, and `capacity()` returns the actual allocated element slots.
  `clear` and removals retain the current capacity. Allocation/layout overflow and
  allocation failure use the runtime's explicit abort policy.
- `repeat for each x in xs` borrows; `changing` and `moving` forms are described in
  `type-system.md` §9 and `ownership.md` §4.

### 2.2 `array of T with N`

| Method | Receiver | Signature |
| --- | --- | --- |
| `length` | borrowed | `define length giving natural number` (constant N) |
| `get` | borrowed | `define get with index as whole number giving option of borrowed T` |

- Inline storage, Copy iff `T` Copy. `[]` indexing checks bounds and traps. Array
  literals `[a, b, c]` require expected type `array of T with 3`.
- Iteration like lists (borrowing, `changing`, `moving`).

### 2.3 `map from K to V`

`K` must implement `Hashable` (which includes `Equal`).

| Method | Receiver | Signature |
| --- | --- | --- |
| `length` | borrowed | `define length giving natural number` |
| `is_empty` | borrowed | `define is_empty giving truth` |
| `insert` | changing | `define insert with changing this and key as K and value as V giving option of V` (returns replaced value, dropping nothing automatically: the returned old value is moved to caller; `none` if inserted) |
| `get` | borrowed | `define get with key as borrowed K giving option of borrowed V` (returned borrow tied to receiver) |
| `contains` | borrowed | `define contains with key as borrowed K giving truth` |
| `remove` | changing | `define remove with changing this and key as borrowed K giving option of V` |
| `clear` | changing | `define clear with changing this giving nothing` |
| `clone` | borrowed | `define clone giving map from K to V` (requires `K, V Cloneable`) |

- Map literals have entries `key : value` inside `[...]` and require a known map type
  from context; `new_map()` creates an empty map. Entries are evaluated left to right;
  a later duplicate key replaces the earlier value (the old value is dropped).
- Immutable iteration uses `repeat for each key k and value v in m`; `changing value`
  permits mutation of the value without structural changes. Moving iteration uses
  `repeat for each key k and value v in moving m` and transfers owned keys/values.
  Empty and tombstone slots are skipped. Iteration order is unspecified. Early exit
  drops the current pair and all entries not yet yielded exactly once.

### 2.4 `text` and aggregates

- `text` has no methods in v0.1; use the `strings` module (§3.2), `joined with`, and
  comparisons. Text is not indexable by `[]`.
- `option of T` / `result of T or E` are matched with `inspect`/`case` or `attempt`
  (for results). No implicit unwrap helpers are guaranteed except the following prelude
  functions:
  - `option_or of T with value as option of T and default as T giving T` — returns the
    payload or `default` (if both are non-Copy, exactly one is moved/dropped as
    appropriate).
  - `result_or of T, E with value as result of T or E and default as T giving T`.
  - (Helpers that trap, such as `expect_some`, are intentionally not in v0.1; handle
    with `inspect`/`attempt`.)

## 3. Standard modules

Modules are imported with `use module NAME` (standard library, no `from` clause).

### 3.1 `mathematics`

```
absolute_whole with value as whole number giving whole number
absolute_decimal with value as decimal giving decimal
minimum_whole with a as whole number and b as whole number giving whole number
maximum_whole with a as whole number and b as whole number giving whole number
minimum_natural with a as natural number and b as natural number giving natural number
maximum_natural with a as natural number and b as natural number giving natural number
minimum_decimal with a as decimal and b as decimal giving decimal
maximum_decimal with a as decimal and b as decimal giving decimal
square_root with value as decimal giving decimal          (* negative -> NaN *)
power with base as decimal and exponent as whole number giving decimal
floor_decimal with value as decimal giving whole number   (* traps if out of range/NaN *)
ceil_decimal with value as decimal giving whole number
round_decimal with value as decimal giving whole number
parse_whole_number with text_value as borrowed text giving result of whole number or Problem
parse_natural_number with text_value as borrowed text giving result of natural number or Problem
parse_decimal with text_value as borrowed text giving result of decimal or Problem
checked_add_whole with a as whole number and b as whole number giving option of whole number
checked_subtract_whole with a as whole number and b as whole number giving option of whole number
checked_multiply_whole with a as whole number and b as whole number giving option of whole number
```

- Integer parse accepts optional leading `+`/`-` (unsigned: `+` only), decimal digits
  with optional `_` separators between digits, no whitespace; overflow is a failure
  `Problem`.
- Decimal parse accepts decimal/scientific notation of finite decimals; overflow to
  infinity or NaN/infinity spellings are failure `Problem`.
- `floor_decimal`/`ceil_decimal`/`round_decimal` trap on NaN/infinity/out-of-range;
  `round_decimal` rounds halfway away from zero.

### 3.2 `strings`

```
length_in_bytes with value as borrowed text giving natural number
length_in_characters with value as borrowed text giving natural number
is_empty with value as borrowed text giving truth
contains with value as borrowed text and part as borrowed text giving truth
starts_with with value as borrowed text and prefix as borrowed text giving truth
ends_with with value as borrowed text and suffix as borrowed text giving truth
trimmed with value as borrowed text giving text
to_uppercase with value as borrowed text giving text
to_lowercase with value as borrowed text giving text
split_by with value as borrowed text and separator as borrowed text giving list of text
replace_all with value as borrowed text and target as borrowed text and replacement as borrowed text giving text
characters with value as borrowed text giving list of text   (* each element one Unicode scalar value *)
```

- Splitting by an empty separator `""` returns a list of single-scalar strings (not
  including empty boundary pieces); splitting non-empty: standard semantics with
  empty pieces at leading/trailing/consecutive separators preserved.
- Text is valid UTF-8 at all times; all functions preserve validity.
- Text is length-aware; embedded NUL bytes are ordinary content and are preserved by
  length, comparison, hashing, concatenation and display. No implicit C-string
  terminator semantics apply.

### 3.3 `filesystem`

```
read_text with path as borrowed text giving result of text or Problem
write_text with path as borrowed text and content as borrowed text giving result of nothing or Problem
append_text with path as borrowed text and content as borrowed text giving result of nothing or Problem
file_exists with path as borrowed text giving truth
directory_exists with path as borrowed text giving truth
remove_file with path as borrowed text giving result of nothing or Problem
rename_file with old_path as borrowed text and new_path as borrowed text giving result of nothing or Problem
list_directory with path as borrowed text giving result of list of text or Problem
create_directory with path as borrowed text giving result of nothing or Problem
current_directory giving result of text or Problem
```

- `write_text` creates/truncates and writes all bytes; `append_text` creates if absent.
- `read_text` reads the whole file and validates UTF-8; invalid UTF-8 is `failure`.
- Paths are UTF-8 text; OS-specific encoding failures produce `failure`.
- Errors include an actionable message (file path, OS reason). Directories may be
  listed in unspecified order. No file descriptors are exposed in v0.1, so a read or
  write operation completes atomically with respect to handle lifetime (the runtime
  opens/closes internally); there is no `File` handle type in v0.1.

### 3.4 `networking`

```
connect with host as borrowed text and port as natural number giving result of TcpStream or Problem
listen with port as natural number giving result of TcpListener or Problem
```

`TcpStream` (must be imported/visible from module; owned, Sendable):

```
define send_all with changing this and data as borrowed text giving result of nothing or Problem
define read_to_end with changing this giving result of text or Problem
define close with owning this giving nothing
```

- `send_all` writes all UTF-8 bytes of `data`; partial writes are handled internally.
- `read_to_end` reads until orderly shutdown by the peer and returns the decoded UTF-8
  text; invalid UTF-8 is `failure`. It blocks; there is no timeout in v0.1.
- `close` consumes the stream and closes it; dropping a stream also closes it
  (best-effort, errors ignored).
- `TcpListener`:

```
define accept with changing this giving result of TcpStream or Problem
define local_port giving natural number          (* actual bound port; useful with port 0 *)
define close with owning this giving nothing
```

- `connect` resolves host names (IPv4/IPv6) and attempts a connection; `listen(0)`
  binds an ephemeral port. Errors are `failure(Problem)` with actionable messages.
- TLS, UDP, timeouts, non-blocking I/O and address types are not in v0.1.

### 3.5 `threads`, `synchronization`, `channels`

Defined in `concurrency.md` §1, §3, §4. `threads` also provides `sleep`. `Lock`,
`ChannelPair`, senders/receivers are generic built-in types in these modules;
`new_lock`, `with_lock`, `new_channel` are module functions. `clone` works on `Lock`
and `ChannelSender` handles.

### 3.6 `arenas`

```
Arena of T            (* built-in generic type in module arenas *)
Handle of T           (* built-in Copy handle type in module arenas *)

new_arena of T giving Arena of T
add of T with arena as changing Arena of T and value as T giving Handle of T
get of T with arena as borrowed Arena of T and handle as Handle of T giving option of borrowed T
with_value of T with arena as changing Arena of T and handle as Handle of T
    and action as function from (changing T) to nothing
    giving truth
remove of T with arena as changing Arena of T and handle as Handle of T giving option of T
```

- `new_arena()` is generic with its type parameter determined by the expected type
  (`remember nodes as arenas.Arena of Node = arenas.new_arena()`).
- Semantics and generation rules are in `memory-model.md` §7. `Arena of T` is Sendable
  when `T` is Sendable but never Shareable.

## 4. FFI and runtime entry points

```
external "c_symbol" function name with param as FFIType and ... giving FFIType
```

FFI-safe types in v0.1: `byte`, `small whole number`, `whole number`, `natural number`,
`decimal`, `truth`, `nothing`, `raw pointer to T` (T FFI-safe or `nothing`). Booleans
are one byte; `truth` arguments are 0 or 1, nonzero results convert to `true`.
`external` calls require an `unsafe` block; see `undefined-behavior.md` §5. Linking C
libraries is a compiler/driver option; the standard C library is linked by default.

## 5. Formatting guarantees

- `convert decimal to text`: shortest decimal representation that round-trips to the
  same binary64 value; integral values omit a trailing `.0`; exponent notation `e`
  (with sign for negative exponents) is used for magnitudes < 1e-6 or >= 1e21; `NaN`,
  `infinity`, `-infinity` for non-finite values. Negative zero formats as `-0`? v0.1:
  `0` (sign of negative zero not shown).
- `convert integer to text`: decimal, optional leading `-` for negative values.
- `join` etc. produce valid UTF-8.
- Line endings written by `show` are LF (`\n`) on all platforms.
