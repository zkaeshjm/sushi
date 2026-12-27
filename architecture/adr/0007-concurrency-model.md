# ADR-0007: Concurrency through sendable transfer, locks and channels; no async in v0.1

- **Status:** Accepted for Phase 1
- **Date:** 2026-12-27

## Context

Sushi must prevent data races in safe code and support threads, atomics,
synchronization and asynchronous programming. The memory model already forbids shared
mutable ownership; concurrency features must fit those rules and be implementable.

## Decision

1. **Threads** are OS threads started with `threads.start(closure)` where the closure
   must be zero-parameter, capture only owned values by value, and all captures and
   the return type must be `sendable`. `threads.start` returns
   `result of ThreadHandle of T or Problem`; `threads.join(handle)` consumes the
   handle and returns `T`.
2. **Sendable** is a structural compile-time property: scalars, owned containers and
   aggregates of sendable data, `shared T` where `T` is shareable, built-in `Lock of T`
   and channel handles where payloads are sendable, `Handle of T`; never borrowed or
   changing views, raw pointers, or `Cleanup`? (Cleanup types are sendable if their
   fields are sendable and they do not hold thread-affine handles). `Shareable` is
   sendable + immutable (no interior mutability reachable in safe code).
3. **Shared immutable data:** `shared T` has reference counts; counts are atomic when
   the value is sent to a thread. Reading is immutable. `share(value)` creates one;
   `clone` adds a handle.
4. **Locks:** `synchronization.Lock of T` is a built-in shareable handle whose only
   access is `synchronization.with_lock(lock, action)` where `action` receives
   `changing T`; the runtime holds an OS mutex for the call. No raw pointer to unlocked
   data exists in the type system.
5. **Channels:** `channels.new_channel()` creates a typed pair (sender/receiver);
   `sender.send(value)` moves a sendable value; `receiver.receive()` blocks and returns
   `option of T` (`none` once all senders are gone and the queue is empty).
6. **Atomics:** a small set of integer atomic types/functions is planned for v0.2
   (`AtomicWholeNumber` etc.) with explicit ordering; v0.1 exposes locks/channels as
   the safe synchronization mechanisms. Ordinary arithmetic is not atomic.
7. **No async/await in v0.1.** "Asynchronous programming" is supported through OS
   threads, non-blocking I/O flags/APIs in networking as they are added, and channels;
   an async runtime and state-machine lowering are deferred until after 1.0.
8. Data-race freedom follows from: no shared mutable access in safe code except through
   built-in synchronization types whose invariants are upheld by the runtime.

## Alternatives considered

- Go-style shared memory without static restrictions — rejected: data races in safe
  code would violate the safety goal.
- Rust-style `Send`/`Sync` with many generic abstractions — adopted in spirit but
  simplified to structural properties and built-in sync types; no user `unsafe impl`.
- Async-first with `Future`/poll and an executor — deferred; large compiler and runtime
  effort, not required to prove the core language.
- Actor model only — channels cover message passing, but a shared immutable cache and
  locks are still needed; keep these primitives.

## Consequences

- Positive: straightforward thread-per-task model; race freedom is checkable;
  channels/locks suffice for the brief's examples and benchmarks.
- Negative: no lightweight tasks; blocking calls consume OS threads; no atomics as
  first-class values initially; lock deadlocks remain possible (safe but not
  guaranteed to terminate).
- Generation/sendability of thread handles and closure captures must be tested with TSan
  in Phase 5/8.

## References

`specification/concurrency.md`, `specification/memory-model.md` §6–7.
