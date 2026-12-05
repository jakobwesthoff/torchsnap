---
title: "Task schedules read the weekday field with Quartz numbering instead of POSIX"
kind: bug
component: gadget-host
impact: low
---
# Task schedules read the weekday field with Quartz numbering instead of POSIX

Scheduled task cron expressions are documented as 5-field POSIX cron, but the parser hands the weekday field to the `cron` crate unchanged, and that crate numbers weekdays the Quartz way. A gadget author's `0 9 * * 1` ("every Monday 09:00") fires on Sunday, `0` (POSIX Sunday) is refused, and `7` (Sunday in many crons) means Saturday. Read in the code at b55ef0de (2026-11-24), not reproduced. No gadget in the repository uses a numeric weekday (calculator `*/30 * * * *`, template `*/5 * * * *`), so nothing fires wrong today.

## Problem

`parse_cron_schedule` (`gadgets/gadget-manifest/src/schedules.rs`, around line 77) documents the gadget-facing syntax as "5-field POSIX cron" and converts it by wrapping. A gadget declares the expression in its manifest as the `cron` key of a `[schedules.<id>]` table. The wrap at `schedules.rs:102`:

```rust
let normalized = format!("0 {schedule} *");
cron::Schedule::from_str(&normalized)
```

The wrapping fixes the field count but not the field meaning. `cron` 0.17.0 (the version in `Cargo.lock`) numbers weekdays 1 to 7 with 1 = Sunday: `DaysOfWeek::inclusive_min` is 1, `inclusive_max` is 7, the name map has `sun` = 1 and `sat` = 7 (`src/time_unit/days_of_week.rs`), and the schedule matches against `weekday().number_from_sunday()` (`src/schedule.rs`). POSIX numbers them 0 to 6 with 0 = Sunday, and many crons accept 7 as Sunday. Names (`MON`, `SUN`) mean the same in both.

`WasmGadgetBridge::new` (`crates/torchsnap-gadget-runtime/src/bridge.rs`) repeats the same wrapping, so a fix has to land in both places (see the related todo on sharing the normalization).

## Impact

A scheduled task with a numeric weekday fires one day early, or fails to load with `0`. The manifest docs promise POSIX (torchsnap-docs `src/content/docs/development/manifest.mdx`, the `[schedules.<id>]` table; `docs/api/gadget-development.md`), so the code is what is wrong.

## Suggested fix

Remap the weekday field during normalization: each number n in a value, list or range becomes n + 1, with 0 and 7 both becoming 1 (Sunday); names pass through. A range that ends in 7 (`5-7`, Friday to Sunday in POSIX) would become `6-1`; whether the crate accepts a wrapping range is not checked, so splitting it (`6-7,1`) is the safe form. Do it once, in `parse_cron_schedule`, after the bridge calls that function instead of its own copy.

Tests: `0 9 * * 1` has its next fire on a Monday from a fixed date; `0 9 * * 0` and `0 9 * * 7` both fire on a Sunday; `0 9 * * 1-5` covers Monday to Friday; `0 9 * * MON` and `0 9 * * 1` agree.
