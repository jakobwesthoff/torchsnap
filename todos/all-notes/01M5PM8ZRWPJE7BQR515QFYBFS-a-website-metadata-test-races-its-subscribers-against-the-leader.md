---
title: "A website metadata test races its subscribers against the leader"
kind: bug
component: backend
impact: low
origin: implementation
tags: [testing, concurrency]
---
# A website metadata test races its subscribers against the leader

`network::website_metadata::service_tests::leader_panic_unblocks_subscribers_with_unreachable` failed once in a `just fullcycle` on macOS on 2026-10-24: subscriber a got a `JoinError::Panic` instead of `Unreachable`. A rerun passed. The test orders its tasks with a fixed sleep, so a loaded machine can still break it in one of two orders.

## Problem

Read in the code, not reproduced (checked 2026-11-20). The test (`crates/torchsnap-core/src/network/website_metadata/service_tests.rs`, around line 356) arms an induced panic 100 ms into the fetch of `boom.test` with `set_test_panic_after`, starts the leader's blocking lookup, sleeps 20 ms and starts two subscriber lookups:

```rust
// Wait for the leader to register before launching subscribers.
tokio::time::sleep(std::time::Duration::from_millis(20)).await;
```

Two orders break the intent:

1. A subscriber arrives after the leader has unwound, finds no leader and fetches itself. `4343202e` handled this one: the induced panic is armed for one fetch only (the fetch path `remove`s it), the assertion accepts `ReachableNoData` beside `Unreachable`, and `a_lookup_that_starts_after_the_leader_panicked_does_not_panic_too` pins it.
2. The leader's `spawn_blocking` task has not registered its in-flight slot within the 20 ms. Subscriber a then becomes the leader, consumes the armed panic and fails with `JoinError::Panic`, while the original leader's task returns normally and `leader_outcome.is_err()` fails. This order is still open.

## Suggested fix

Start the subscribers only after the leader has registered: wait on a signal from the in-flight registration (a test hook, a channel or a barrier) instead of the sleep, as the project's rules ask for tests of ordering. Run it several times before it counts as green.
