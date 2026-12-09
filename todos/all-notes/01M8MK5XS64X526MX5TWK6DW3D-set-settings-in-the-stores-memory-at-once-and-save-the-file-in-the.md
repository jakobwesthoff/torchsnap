---
title: "Set settings in the store's memory at once and save the file in the background, instead of drains that may be lost"
kind: refactor
component: backend
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, concurrency]
---
# Set settings in the store's memory at once and save the file in the background, instead of drains that may be lost

`SettingsModel` (`crates/torchsnap-app/src/models/settings.rs`, 859
lines, tests 1 998 lines) hands batches of changes to a background job
that sets them in the store and saves the file in one blocking
`SettingsPort::write`. Because the values only reach the store inside
that job, the model has to know at every moment whether a batch is
queued, in flight, written, saved, failed, lost to a cancelled task or
lost to a panic inside the write, and quit has to reconcile all of it
against the store's current values. Setting a value in the store's
memory is a map insert under a short lock; only the file save is slow.
Setting synchronously and saving in the background removes most of the
states.

## Finding

- `crates/torchsnap-app/src/adapters/settings.rs` lines 42 to 62:
  `write` does `store.set` per key, then `store.save()`, then
  `notify_as` per key. `crates/torchsnap-base/src/settings/store.rs` lines
  351 to 356: `set` is an insert under the `entries` mutex; `write_file`
  (lines 204 to 230) holds `entries` only to serialise and does the file
  work under its own `saving` lock.
- What the model keeps because the set happens in the job:
  - `Sent { before, carried }` (lines 129 to 146): the store's value
    when a drain was handed out, and whether the value was carried over
    from a lost drain;
  - `JobOutcome` (lines 149 to 164) with `NotRun`, `Writing`, `Saved`,
    `SaveFailed`, and `WriteState { order, job_drain, job }` (lines 166
    to 182) behind a mutex whose poisoning is tolerated (lines 184 to
    192). The doc of `job_drain` says "No current path reaches this ...
    The guard keeps a later change to that ordering from silently
    dropping a drain's values";
  - `in_flight`, `in_flight_tag`, `drain_count`, `unsent` (lines 200 to
    235);
  - `flush_blocking` (lines 360 to 480): for each job outcome a
    different rule about which values quit writes again, comparing
    carried values with the store "while the store holds what it held
    when the drain was handed out, or the value itself";
  - `drain_finished` (lines 649 to 728) and `keep_unsent` (lines 731 to
    746) for a drain whose job was cancelled or panicked.
- The module doc (lines 20 to 53) spends seven paragraphs on these
  cases, ending with the races it still does not catch ("A write from
  elsewhere that restores exactly the remembered value goes unnoticed,
  and so does one that lands between a drain's hand-out and its job's
  write ...").

## Why it is worth less than it costs

The cases served: a drain task cancelled or a write job that panics
inside `port.write`, and a write from another component (the gadget
host's enable flags, `torchsnap-gadget-host/src/lib.rs` lines 866 and
1533) landing in the few milliseconds between a drain's hand-out and its
write, or between quit's read and its write. A panic in a map insert or
a JSON serialisation of `serde_json::Value` is not a realistic event;
the other component's race is a window of milliseconds on a key the user
is unlikely to be editing at that moment. Against that stand about 400
lines of model and a large share of the 2 000 test lines, and a quit
path that is hard to reason about.

## Proposal

- Split the port: `set(changes)` puts the values into the store's
  memory on the main thread at once (the mirror and the store agree
  from then on), and `save()` writes the file, run in the background
  after the quiet period and synchronously at quit. Gadget and host
  announcements (`notify_as`) go out with the save, or on their own
  debounce, so a slider drag still reaches a gadget once.
- Keep: the quiet period, the latest-value queue for announcements, the
  save failure state with Retry and the re-alert interval, the echo tags
  (an announcement of an older value must not flash the mirror back).
- Drop: `Sent::before` and `carried`, `JobOutcome`, `WriteState`,
  `in_flight`, `unsent`, the lost-drain paths in `drain_finished`, and
  `flush_blocking`'s case analysis, which becomes "save if anything is
  unsaved or the last save failed".
- A write job that panics in `save()` then loses nothing: the values are
  in the store's memory, the failure shows, the next save writes them.

What is lost: nothing a user sees, as far as I can tell. The
main thread takes the `entries` lock for an insert; a save holds it only
while it serialises the map, not during file I/O.

## Effort and risk

Medium. The model, the port trait and its fakes
(`crates/torchsnap-app/src/test_support/`), and a rewrite of much of
`settings_tests.rs`. The architecture text it cites (section 5.3)
changes. Concurrency-sensitive, so the remaining tests (echo, quit,
failure and Retry) must stay.

## To assess

- Does any caller rely on the store not seeing a value before it is
  saved (a reader of the store that must only see saved values)?
- Should announcements to gadgets follow the in-memory set (debounced)
  or the save? Today they follow the save.
- Is the serialisation in `write_file` short enough to hold `entries`
  against a main-thread insert for a store of the size settings reach?

Found by Opus in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: medium, concurrency-sensitive.
- Holds. Keep `write`'s handling of `Null` as `store.delete` in the new `set`. Keep the echo, quit, failure and Retry tests.
- Relates to 01M8MK2HFY (same store's change stream); either order works, but not in parallel.

## Found in the check of 2026-11-29 (verify batch 02)

`adapters/settings.rs` `write` maps a `Null` value to `store.delete`; the proposed `set(changes)` must keep that.
