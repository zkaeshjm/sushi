# Native collections (M18)

This note describes the native collection source API, runtime, ownership model,
and supported limits. M18 is complete for this documented native subset.

## Runtime representation

`list of T` and `map from K to V` are pointer-sized native values. The runtime
allocates a header and a separately allocated element or entry buffer through the
same `sushi_alloc_box` allocator used by boxes. The list header stores data, length,
capacity, element size and alignment. Element stride rounds the size up to the
element alignment. Zero-sized elements use no data buffer while length and
capacity remain tracked.

The map uses open addressing with power-of-two capacity, cached hashes, linear
probing and tombstone slots. Its entry layout records aligned key and value offsets
and an aligned stride. Key hashing, key equality, key destruction and value
destruction are callback parameters to the runtime ABI. Capacity arithmetic is
checked; allocation or arithmetic failure aborts with a `runtime error:` message.
Allocation failure is process-aborting because the existing native allocator has
no recoverable allocation error channel. List destruction drops elements from
index zero upward. Map destruction visits table slots in increasing slot order and
drops each occupied value before its key.

## Source operations currently lowered

Lists support `new_list()` and `new_list(initial_capacity)` with an expected type,
list literals, `length`, `capacity`, `is_empty`, `push`, `get`, `pop`, `insert_at`, `remove_at`, indexed read and
replacement, and `clear`. `get` returns an optional borrowed element. `pop`
returns an optional owned element, and `remove_at` returns an owned element. List
indexes are signed whole numbers at the source level; invalid runtime indexes
passed to checked pointer/removal operations trap. `insert_at` accepts indexes
from zero through the current length. A zero initial capacity allocates no element
buffer; a positive reserve request may round to the runtime's geometric minimum
capacity. The query reports actual allocated element slots. Removal and `clear`
retain capacity. List iteration supports borrowed, changing
and moving modes; moving iteration removes from the front and therefore has
quadratic shifting cost.

Maps support `new_map()` with an expected type, map literals, `length`,
`is_empty`, `insert`, `get`, `contains`, `remove`, `clear` and immutable or
changing-value iteration. Native callbacks
support built-in primitive keys and concrete local `Hashable`/`Equal`
implementations. `insert` returns the previous value when replacing a key;
`get` returns a borrowed optional value; `remove` returns an owned optional value.
Map iteration visits occupied slots in the current hash-table storage order. That
order is unspecified and may change after insertion, removal or resizing. Keys are
immutable views for non-Copy key types; values are immutable views unless the loop
uses `changing value`. The map is borrowed for the full loop, so insertion, removal
and other structural changes are rejected while an iterator is active. Changing a
value does not change its hash slot and is allowed. Moving map iteration consumes
the map, moves each occupied key/value pair to owned loop bindings, and tombstones
the slot. Early exit destroys current bindings and the consumed map's still-occupied
entries exactly once.

`Hashable` extends `Equal`. Built-in native key callbacks satisfy equality/hash
consistency. User implementations must preserve `a == b => hash(a) == hash(b)`;
the compiler checks that the contracts exist but cannot prove arbitrary method
laws. Native lowering supports primitive built-in key types and concrete local
`Hashable`/`Equal` implementations.

## Ownership and limits

The list insertion SIR operation represents an owned element transfer, and the
runtime moves its bytes into initialized storage only after capacity is secured.
List and map access through `get` is represented as a borrowed view. The ownership
CFG keeps the receiver borrow alive when the `option of borrowed T` result is stored
in a local, so a subsequent structural mutation is rejected while that local is in
scope. List/map local drops
now lower to runtime destruction with concrete element/key/value callbacks, which
recursively run existing cleanup glue. Native tests cover a stored user value,
nested collection cleanup, map iteration, changing map values, moving iteration
with break/return, and rejected list/map mutation while a borrowed `get` result
remains live. Changing Map iteration is also rejected while a saved immutable Map
lookup is live. A runtime callback-counter test verifies that a taken Map pair
and all unvisited occupied pairs receive exactly one key and value drop callback.
Borrow lifetimes currently end
at local scope exit rather than at last use, so safe mutations may be rejected
longer than necessary. Allocation failure aborts with the runtime error policy;
there is no recoverable allocation result. Representative benchmark results are
recorded in `benchmarks/README.md`; allocation counts are not measured.

Borrow-return checking follows borrowed collection receivers and borrowed helper
arguments. A helper cannot return an element borrow sourced from an owned
collection parameter, while returning through a borrowed List parameter is
supported and keeps the caller's receiver borrow live.

The current CFG ownership checker has scoped borrow-token storage but no local
liveness analysis that inserts `EndBorrow` at the last use across joins and loops.
Retaining a borrow to scope exit is conservative; releasing it earlier without that
analysis could accept a mutation while an alias is still live. Last-use release is
therefore deferred to a CFG liveness change with branch/loop dataflow tests.

The compiler's M18 acceptance evidence is tracked in
[`master-implementation-status.md`](master-implementation-status.md).
