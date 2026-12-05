---
title: "Make SettingsInit::apply write only changed keys"
kind: refactor
component: backend
impact: low
---
# Make SettingsInit::apply write only changed keys

`SettingsInit::apply` in `crates/torchsnap-core/src/settings/mod.rs` writes every entry it holds to the store, although its comment says it only writes keys that are missing or changed. Each startup replays change events for keys that did not change (checked against the code 2026-11-17).

## Problem
`SettingsInit::apply` (`crates/torchsnap-core/src/settings/mod.rs:109-128`)
calls `store.set(&full_key, value)` for every entry it holds, all
keys loaded by `from_store` plus any defaults added by `ensure`
(lines 110-118), without checking whether the value changed.

The comment at lines 112-116 describes a filter ("only write keys
that don't already exist or whose value changed") that the code does
not implement: `store.set` runs unconditionally for every entry.

`store.set` fires change listeners per call, so every startup
replays a change notification for every existing key of every
gadget namespace that goes through a `SettingsInit` cycle. Any
subscriber of those changes sees a burst of no-op "changes" at
startup.

## Impact
No data corruption: values written equal values read. The cost is
misleading documentation (the next reader assumes diffing exists
and may rely on it) and a startup burst of spurious store-change
events.

## Proposal
Make code and comment agree. The cheapest correct version is to
actually diff: track which keys `ensure`/`remove` touched and
write only those. That also removes the spurious change-event
burst. Migrations via `remove` + `ensure` can produce new values
that need writing, so the diff has to count those as changed.
