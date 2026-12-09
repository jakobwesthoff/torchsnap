---
title: "SettingsWatch::get panics on type-mismatched or deleted setting values"
kind: bug
component: backend
---
# SettingsWatch::get panics on type-mismatched or deleted setting values

`SettingsWatch<T>::get` in `crates/torchsnap-base/src/settings/notifier.rs` panics when the value in its channel does not deserialize into `T`. Wrong-typed or deleted setting values reach that channel, so long-lived background subscribers can stop reacting to settings or stop working altogether. Read in the code, not reproduced (checked again 2026-11-17).

## Problem
`SettingsWatch<T>::get` unconditionally expects the stored JSON
value to deserialize into `T`
(`crates/torchsnap-base/src/settings/notifier.rs`):

```rust
pub fn get(&self) -> T {
    let value = self.rx.borrow();
    serde_json::from_value(value.clone()).expect("settings watch value deserializes to T")
}
```

The docstring argues this should not happen if defaults were
initialized correctly via `SettingsInit`, but `SettingsInit::ensure`
(`crates/torchsnap-base/src/settings/mod.rs`) only fills *missing*
keys once at startup. The claim holds for the startup defaults and
for nothing after them.

Values reach the watch channels afterwards through
`crates/torchsnap-gadget-host/src/settings_dispatch.rs` (around line 52)
(`notifier.notify(key, value.clone())`). That value comes from
`FileSettingsStore::announce` in
`crates/torchsnap-base/src/settings/store.rs`,
which announces `entries.get(key).cloned().unwrap_or(Value::Null)`. A key that is
gone is therefore announced as `Null`, and a key holding a value of
the wrong type is announced as that value. The old
`unwrap_or(Null)` in `dispatch.rs` no longer exists, but the `Null`
now comes from the store's `notify`.

Either value makes every later `get()` panic. `changed()` and
`blocking_changed()` (`notifier.rs:56-70`) call `get()`, so they
panic too. This happens when:

- a writer stores a value of the wrong type under the key (nothing
  validates types on write),
- a writer *deletes* the key, so subscribers receive `Null`: the
  Settings window's writer `CoreSettings::write`
  (`crates/torchsnap-app/src/adapters/settings.rs`) deletes every key
  it is handed a `null` for, then notifies it,
- a user hand-edits `settings.json` on disk to a wrong type and the
  key later gets notified.

## Impact
Subscribers of `SettingsWatch` are long-lived background
consumers: `FrecencyStore` (`frecency.enabled`, `crates/torchsnap-gadget-services/src/host_api/frecency/mod.rs`), the control
server (`control_channel.enabled`, `crates/torchsnap-control/src/lib.rs`), the console's enabled flag
(`crates/torchsnap-base/src/settings/console_start.rs`) and the website
metadata service, whose TTL watcher is a plain thread on
`blocking_changed` (`WebsiteMetadataService::new` in
`crates/torchsnap-gadget-services/src/network/website_metadata/mod.rs`). A panic inside
`changed().await` unwinds the owning tokio task; a panic inside
`blocking_changed()` kills the dedicated background thread (e.g.
a retention-cleanup loop). Either way the subsystem silently
stops reacting to settings, or stops working entirely, based
on a store write the backend never validated.

One subscriber already works around the panic: `follow_file_level`
in `crates/torchsnap-app/src/adapters/console.rs` and the level watch in
`crates/torchsnap-base/src/settings/console_start.rs` watch
`log_file.level` as plain `serde_json::Value` because "a typed watch
panics on a value that is no level".

## Suggested fix
Make `get()` fall back instead of panicking: return
`Option<T>`/`Result<T>` or keep the last good value (e.g. store
the deserialized `T` in the channel instead of raw
`serde_json::Value`, validating at `notify()` time and dropping
invalid updates with a warning log). Validating at one place on the
way into the notifier is cheaper than trusting every subscriber.
Related: `GadgetSettings::get`
(`crates/torchsnap-base/src/settings/mod.rs`) takes the opposite
approach and silently returns `None` on the same condition. The two
read paths should agree on a failure philosophy.
