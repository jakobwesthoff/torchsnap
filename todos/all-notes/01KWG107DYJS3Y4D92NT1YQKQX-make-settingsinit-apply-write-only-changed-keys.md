---
title: "Make SettingsInit::apply write only changed keys"
kind: refactor
component: backend
impact: low
---
# Make SettingsInit::apply write only changed keys

`SettingsInit::apply` in `crates/torchsnap-settings/src/lib.rs` writes every entry it holds to the store, although its comment says it only writes keys that are missing or changed (checked against the code 2026-11-17 and again 2026-12-05). The change-event burst this todo first named is gone: `SettingsStore::set` no longer announces, so only the misleading comment and the redundant writes remain.

## Problem
`SettingsInit::apply` (`crates/torchsnap-settings/src/lib.rs`, around lines 131-150)
calls `store.set(&full_key, value)` for every entry it holds, all
keys loaded by `from_store` plus any defaults added by `ensure`,
without checking whether the value changed.

The comment in the loop describes a filter ("only write keys
that don't already exist or whose value changed") that the code does
not implement: `store.set` runs unconditionally for every entry.

`store.set` is a plain insert into the entries map (`FileSettingsStore::set`
in `crates/torchsnap-settings/src/store.rs`); announcing to subscribers is
a separate call (`announce`), so no spurious change event goes out. Every
entry is inserted again, and `apply` ends with one `store.save()`.

## Impact
No data corruption: values written equal values read. The cost is
misleading documentation (the next reader assumes diffing exists
and may rely on it) and a few redundant in-memory inserts per gadget
start.

## Proposal
Make code and comment agree. The cheapest correct version is to
actually diff: track which keys `ensure`/`remove` touched and
write only those. Migrations via `remove` + `ensure` can produce new values
that need writing, so the diff has to count those as changed.
