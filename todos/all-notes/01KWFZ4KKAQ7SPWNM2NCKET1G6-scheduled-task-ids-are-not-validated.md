---
title: "Scheduled task ids are not validated"
kind: improvement
component: gadget-host
impact: low
---
# Scheduled task ids are not validated

`validate_task_definitions` checks task ids for uniqueness and cron validity, but it accepts any string as the id, including empty, whitespace-only, or very long values. The id goes back to the guest as the `scheduled` event of `gadget-events.update` (since step R3, branch `rw-r3async`; before that `tasks::run-task(task-id)`), so any code that keys on it (logs, metrics, storage) inherits a degenerate value.

## Problem
`validate_task_definitions` (`crates/torchsnap-core/src/wasm/manifest/tasks.rs`; unchanged on R3's branch, 2026-11-20) checks uniqueness and cron validity but accepts any string as the task `id`. Compare `validate_gadget_id` (`crates/torchsnap-core/src/wasm/manifest/mod.rs`), which enforces a strict charset for the analogous gadget identifier.

## Impact
`id = ""` loads successfully today. Any downstream code that keys logs, metrics, or storage on the task id inherits the degenerate value. Cosmetic until something keys on it.

## Proposal
Reuse the gadget-id charset rule (lowercase alphanumeric plus hyphen, non-empty) for task ids. Enforce it in `validate_task_definitions`, with a test for the empty-string case.
