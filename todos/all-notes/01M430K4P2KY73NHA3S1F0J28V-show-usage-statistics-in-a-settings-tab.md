---
title: "Show usage statistics in a settings tab"
kind: feature
component: backend
status: needs-discussion
origin: idea
tags: [ux, privacy]
---
# Show usage statistics in a settings tab

The user raised this on 2026-10-04: a statistics store and a settings
tab that shows how often the launcher was called, how often per day,
what was executed, and similar numbers. It is an idea worth looking at;
nothing is decided yet.

## Today

- The frecency store records one row per executed item:
  `frecency_events (gadget_id, item_id, timestamp)`
  (`crates/torchsnap-gadget-services/src/host_api/frecency/schema.rs`). `FrecencyStore::stats`
  (`crates/torchsnap-gadget-services/src/host_api/frecency/mod.rs`) already returns totals, unique
  items, events per gadget and the oldest event, and
  the Frecency page of Settings (`frecency()` in
  `crates/torchsnap-app/src/windows/settings/pages/host_pages.rs`) shows them
  as a statistics block with a "Clear history" action.
- Frecency events are deleted after 90 days (`MAX_AGE_MS`,
  `crates/torchsnap-gadget-services/src/host_api/frecency/mod.rs`; the age sweep runs at the start and then every 30 minutes) and only exist while frecency is
  enabled. Statistics over a longer time, or with frecency switched off,
  need storage of their own.
- Nothing records that the launcher window was opened. Calls per day
  need a new event, written where the launcher window is shown
  (`crates/torchsnap-app/src/windows/launcher/`), whether the hotkey or the
  tray asked for it.

## Open questions

- Which numbers: calls per day, executions per gadget, top items, time
  of day, mascots seen?
- Raw events or daily aggregates? Aggregates keep the store small and
  hold less detail about what was searched.
- Retention, an off switch, and a button that clears the data, like
  the one frecency has.
- A new Settings page (a host page next to Appearance, Frecency and Website Metadata), or an extension of the Frecency page?

The data stays on the machine like everything else Torchsnap stores,
since the project promises no telemetry.

## Relations

- Relates to: [Show the five most used items per gadget with readable names in frecency stats](01KMWN7V7VH7M50J3A7R745YGP-show-the-five-most-used-items-per-gadget-with-readable-names-in.md), the top items of the frecency page, one of the numbers asked for here
