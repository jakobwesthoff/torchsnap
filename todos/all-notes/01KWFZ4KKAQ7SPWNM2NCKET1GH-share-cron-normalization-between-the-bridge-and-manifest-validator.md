---
title: "Share cron normalization between the bridge and manifest validator"
kind: refactor
component: gadget-host
impact: low
---
# Share cron normalization between the bridge and manifest validator

`WasmGadgetBridge::new` repeats the cron wrapping that the manifest validator already does. The two copies have to stay in sync, and a fix that lands in only one of them makes a schedule validate one way and fire another way.

## Problem
`WasmGadgetBridge::new` re-parses each schedule with its own inline
normalization (`crates/torchsnap-gadget-runtime/src/bridge.rs:905`, checked
at b55ef0de on 2026-11-24). The bridge stores the parsed values in
`parsed_tasks` (`bridge.rs:117`):

```rust
let normalized = format!("0 {} *", definition.cron);
```

This duplicates `parse_cron_schedule`
(`gadgets/gadget-manifest/src/schedules.rs:77`), which performs the
identical wrapping plus the friendly field-count pre-check
(`ScheduleError::FieldCount`). The two copies
must stay in sync. Any fix to the normalization, such as the
POSIX/Quartz weekday remap (see the Relations section), has to
land in both, and missing one produces schedules that validate
one way at parse time and fire another way at runtime.

## Impact
Pure drift risk today; becomes a live bug the first time the
normalization logic changes.

## Proposal
`parse_cron_schedule` is `pub(crate)` inside the `gadget-manifest`
crate, so `torchsnap-gadget-runtime` cannot call it as it stands. To make it
callable from the bridge, either change its visibility to `pub` and
call it from `WasmGadgetBridge::new` instead of re-implementing the
wrap, or parse once at manifest load and carry the `cron::Schedule`
values to the bridge, which removes the second parse entirely.

## Relations

- Relates to: [Task schedules read the weekday field with Quartz numbering instead of POSIX](01KWFZ4KKAQ7SPWNM2NCKET1G5-task-schedules-read-the-weekday-field-with-quartz-numbering-instead-of.md), the weekday remap would have to land in both copies
