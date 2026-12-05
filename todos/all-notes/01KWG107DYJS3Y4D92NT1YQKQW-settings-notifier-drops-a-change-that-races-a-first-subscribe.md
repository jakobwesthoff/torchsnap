---
title: "Settings notifier drops a change that races a first subscribe"
kind: bug
component: backend
impact: low
---
# Settings notifier drops a change that races a first subscribe

`SettingsNotifier::notify` in `crates/torchsnap-core/src/settings/notifier.rs` drops an update for a key that has no channel yet. A settings change that lands between a subscriber's store read and its channel creation is then lost, and the subscriber stays on its pre-change value until the setting changes again. Read in the code, not reproduced (checked again 2026-11-17).

## Problem
`SettingsNotifier::notify` ignores keys that have no channel yet
(`crates/torchsnap-core/src/settings/notifier.rs:145-154`):

```rust
pub fn notify(&self, key: &str, value: Value) {
    let channels = self.channels.lock().expect("channels not poisoned");
    if let Some(tx) = channels.get(key) {
        let _ = tx.send(value);
    }
}
```

Subscribers create the channel via `watch_with_initial(key,
initial)` where `initial` is a value the *caller* read from the
store beforehand (`crates/torchsnap-core/src/settings/notifier.rs:121-140`).
The function creates the channel under the lock. Between the caller's
store read and that channel insertion, a concurrent change can fire
`notify()`, which finds no channel and drops the update. The
subscriber then starts with the stale pre-change value and, because
`watch` only wakes on the *next* send, stays stale until the setting
changes again.

The same shape exists for two subscribers: the second caller's
`initial` is ignored when the channel exists, which is fine, but the
first-subscription race window is real and invisible.

## Impact
A settings change written exactly while a subscriber wires up is
lost, and the subsystem runs with the old value until the next
change. The subscribers in the GPUI app (`FrecencyStore`, the
control server, the website metadata service, the console's
followers in `crates/torchsnap-core/src/console/start.rs` and
`crates/torchsnap-app/src/adapters/console.rs`) are created during
app start, before a window can write a setting, so no writer is
known to hit the window today. Any later subscriber, or a writer
that runs during start, would. The failure leaves no trace.

## Suggested fix
Have `watch_with_initial` take the store (or a value-provider
closure) and perform the read *inside* the channels lock, so the
initial value and channel creation are atomic with respect to
`notify()`. Alternatively re-read the store immediately after
inserting the channel and `send()` if the value differs from
`initial`.
