# Concurrency model

**Status:** Normative for Sushi 0.1-draft. Concurrency is thread-based with compile-
time transfer checks, locks and channels. There are no data races in safe code.

## 1. Threads

```
use module threads

define main giving nothing
    attempt threads.start(taking giving compute(21)) as handle
    otherwise problem
        show "could not start thread: " joined with problem.message
        give back
    end
    show threads.join(handle)
end
```

### 1.1 Module `threads` interfaces

```
threads.start of T with work as function from () to T
    giving result of ThreadHandle of T or Problem

threads.join with handle as ThreadHandle of T giving T    (* consumes handle *)

threads.sleep with milliseconds as natural number giving nothing
```

- `T` MUST be `Sendable`. `work` MUST be a closure/function with no parameters. When
  it is a closure, every captured binding is captured by value (`ownership.md` §6);
  all captured types MUST be `Sendable`. (Function items with no captures are allowed
  if their type matches.)
- `threads.start` moves `work` and its captures to the new thread on success. On
  failure (OS error), `failure(problem)` is returned and the closure (with its
  captures) is dropped in the caller as part of evaluating the result. `problem`
  describes the OS failure.
- The spawned thread executes `work` once. If it returns a value, the value is stored
  in the handle's slot. If it traps, the whole process aborts (traps are not catchable
  and not confined to a thread).
- `threads.join(handle)` blocks until the thread finishes, then returns its result.
  Joining the current thread or itself is impossible by ownership (a handle cannot be
  duplicated; `ThreadHandle` is not `Cloneable` or Copy). Detached threads are not in
  v0.1: dropping a handle detaches? **Rule:** dropping a `ThreadHandle` without
  joining detaches the thread; its result is dropped when the thread finishes. The
  thread keeps running. (Implementation: handle drop marks the slot detached; the
  thread's completion drops the result and releases the slot.) `ThreadHandle` is not
  `Sendable` or `Shareable` in v0.1.
- Thread stack size is implementation-defined (default at least 2 MiB).

### 1.2 Thread-local values

Each thread has its own stack, locals and scratch regions. Global heap allocations are
process-wide and may be freed by a different thread than the one that allocated them
(the runtime allocator MUST be thread-safe). `Cleanup.clean_up` may run on any thread
that drops the value; destructors MUST NOT rely on thread-local storage they did not
create themselves unless documented.

## 2. `Sendable` and `Shareable`

These are structural compile-time properties (no user-defined `unsafe impl` in v0.1).

### 2.1 Sendable

A type `T` is **Sendable** if values of `T` may be moved to another thread:

- `whole number`, `natural number`, `small whole number`, `byte`, `decimal`, `truth`,
  `nothing`, `Handle of U`: yes.
- `text`, `list of U`, `map from K to V`, `array of U with N`, `box of U`,
  `option of U`, `result of U or E`, `Arena of U`, user structures/choices: yes iff
  all contained types (`U`, `K`, `V`, `E`, fields/payloads) are Sendable.
- `shared U`: yes iff `U` is Shareable.
- `Lock of U`: yes iff `U` is Sendable.
- `ChannelSender of U`, `ChannelReceiver of U`, `ChannelPair of U`: yes iff `U` is
  Sendable.
- `ThreadHandle of U`: no.
- `function from (...) to R`: yes iff all captured value types are Sendable and all
  parameter types and `R` are Sendable. (Function types themselves do not list
  captures; the compiler computes the capture set from the closure expression. A
  function item with no captures is Sendable if its parameter/return types are.)
- `raw pointer to U`, `borrowed U`, `changing U`, `Self` (unresolved): no.
- `Cleanup` types are Sendable iff their fields are Sendable and they do not contain
  non-Sendable handle types (only the listed types exist; so this is covered by the
  structural rule).

### 2.2 Shareable

A type `T` is **Shareable** if it is Sendable and has no interior mutability reachable
through safe operations:

- scalars, `truth`, `nothing`, `text`, `Handle of U` (regardless of `U`): yes;
- `list of U`, `map from K to V`, `array of U with N`, `box of U`, `option of U`,
  `result of U or E`, user structures/choices, `Arena of U`? Arena has mutation through
  `changing` so it is NOT shareable; same for `Lock`? `Lock of U` is a special case:
  a `Lock` value IS Shareable (its synchronization design guarantees safe access) and
  its handle is cheaply cloneable; `shared Lock of U` is allowed. Channels: a
  `ChannelSender of U` is Shareable; `ChannelReceiver of U` is not; `ChannelPair` is
  not. `ThreadHandle` is not Shareable. Functions: shareable iff captures are
  Shareable and params/return Sendable? Function values may be called concurrently if
  their captures are shareable and they do not mutate captures (captures are
  read-only), so functions with Shareable captures and Sendable signature are
  Shareable. `Arena of U` is Sendable but not Shareable. `list`, `map`, `box`, user
  structures are Shareable iff their contained types are Shareable (their contents
  are immutable through `shared`).
- `shared U` where `U` is Shareable is Shareable (cloning a shared handle may
  increment atomic count and transfer to another thread).
- `Lock of U` is Sendable and Shareable iff `U` is Sendable. (`Lock` provides
  controlled mutability; its methods take a `changing` view of the protected data
  only inside `with_lock`.)
- `ChannelSender of U` is Sendable and Shareable iff `U` is Sendable. `ChannelReceiver`
  is Sendable but not Shareable.

### 2.3 Static checks at boundaries

- `threads.start` requires `T` Sendable and every closure capture Sendable.
- `channels.new_channel` requires the message type Sendable; `send` requires a
  Sendable value (already enforced by the type).
- `share(e)` requires `e`'s type Shareable. A `shared T` handle may be sent to a thread
  only if `T` is Shareable.
- Storing a non-Sendable value into a `shared`/channel/thread is a compile error.

## 3. Locks

Module `synchronization`:

```
new_lock of T with value as T giving Lock of T      (* T must be Sendable *)

with_lock of T, R with lock as borrowed Lock of T
    and action as function from (changing T) to R
    giving R                                        (* T Sendable *)
```

- `Lock of T` is a built-in shareable synchronization handle. `new_lock(value)` moves
  `value` into a new lock (reference-counted handle with count 1). `clone(lock)` (the
  `Cloneable` implementation) produces another handle to the same lock and may be
  captured by closures/moved to threads because `Lock of T` is Shareable when `T` is
  Sendable.
- `with_lock(lock, action)`:
  1. acquires the lock's OS mutex (blocking if another thread holds it);
  2. calls `action` with a `changing T` view of the protected value;
  3. releases the mutex when `action` returns;
  4. returns `action`'s result.
- The closure `action` receives the `changing` view as its parameter; it cannot store
  the view or move out of it (static rules), so no reference to the protected data
  survives the call. Its `R` type is unconstrained by `with_lock` itself, but `R`
  returned to another thread must be Sendable to be sent.
- `Lock` is not poisoned: if `action` traps, the process aborts. Deadlock is possible
  if closures acquire multiple locks in inconsistent order or re-acquire the same lock
  (unless the platform mutex is recursive; Sushi locks are NOT recursive: acquiring
  the same lock inside `with_lock` deadlocks).
- While `with_lock` is running, the calling thread holds an exclusive borrow of the
  lock handle? `lock` is borrowed immutably for the call (multiple threads can call
  `with_lock` concurrently on handles); the runtime serializes access.

## 4. Channels

Module `channels`:

```
new_channel of T giving ChannelPair of T                      (* T Sendable *)

structure ChannelPair of T
    sender is ChannelSender of T
    receiver is ChannelReceiver of T
end

ChannelSender of T:
    send with value as T giving truth        (* moves value; true if enqueued *)
    clone(borrowed this) giving ChannelSender of T

ChannelReceiver of T:
    receive giving option of T               (* blocks; none when closed and empty *)
```

- `new_channel()` creates an unbounded FIFO channel. The pair is destructured by
  moving its fields: `sender` (possibly cloned into multiple senders) and `receiver`
  (single consumer; not Cloneable).
- `send(value)` moves `value` into the channel buffer and returns `true`. If all
  receivers have been dropped, the value is dropped and `send` returns `false`
  immediately (no block). Sending never blocks on buffer capacity (unbounded queue);
  allocation failure traps.
- `receive()` blocks until a message is available or the channel is closed. The
  channel is closed when all `ChannelSender` handles (clones and originals) have been
  dropped. It returns `some(value)` for each queued message in FIFO order, and `none`
  once closed and the queue is empty. Dropping all receivers causes future sends to
  return `false`; queued messages are dropped with the channel when the last handle
  (sender or receiver) drops.
- `ChannelSender`, `ChannelReceiver`, `ChannelPair` are built-in generic types in the
  `channels` module; methods are compiler-known (v0.1).

## 5. Memory ordering and happens-before

- `threads.start` creates a happens-before edge from the start call to the first
  action of the new thread (the closure and its captures are safely published).
- `threads.join` creates a happens-before edge from the thread's completion (including
  writes to its result) to the join return.
- `mutex` lock/unlock edges are the platform's acquire/release semantics.
- A `send(value)` that returns `true` happens-before the matching `receive()` that
  returns `some(value)` for that message (release/acquire), including all writes made
  before the send by the sending thread that are reachable through the moved value.
- Dropping the last `shared` handle has release semantics before destroying the
  value; cloning a handle observes the initialized value with acquire/release
  synchronization.
- No other ordering guarantees exist. User-level data races are impossible because
  shared mutable data cannot be named outside `Lock`; data protected by a `Lock` must
  only be accessed inside `with_lock` (enforced by the type of `Lock` exposing no
  direct fields).

## 6. Atomics and asynchronous programming (v0.1 limits)

- Raw atomic load/store/compare-exchange operations on integers are **not** exposed in
  v0.1; safe synchronization uses `Lock` and channels. (A future ADR will add atomic
  wrapper types with explicit memory orderings.)
- There is no `async`/`await`, no event loop and no lightweight task runtime in v0.1.
  Asynchronous I/O patterns are expressed with OS threads and blocking calls, or with
  non-blocking configuration where a module provides it. The type system and runtime
  are designed so an async state-machine lowering can be added later without changing
  the memory model (a task must own or share its captures under the same Sendable
  rules).
- Embedded/no-std targets are not supported in v0.1; the concurrency runtime assumes
  OS threads, mutexes and condition variables. A future portability layer may define a
  single-threaded mode where `threads.start` is unavailable.

## 7. Safety summary

Guaranteed in safe code: no data races; no use-after-free/shared cycles; no mutation of
data while another thread accesses it without synchronization; safe publication of
values moved to threads; deterministic destruction of thread results.

Not guaranteed: deadlock freedom, fairness, liveness (a thread may loop forever),
bounded memory use (unbounded channels and messages), or any property of `external`
code called from multiple threads.
