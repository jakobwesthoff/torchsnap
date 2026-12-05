---
title: "Show dates across midnight and hide a dead hint in the developer console"
kind: improvement
component: ui
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, ux]
---
# Show dates across midnight and hide a dead hint in the developer console

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S2-9, at `542da996`). Two small console papercuts.

## Problem

- The Time column formats `%H:%M:%S%.3f` without a date (`crates/torchsnap-app/src/windows/console/rows.rs`, `ClockZone::format`), so a session that crosses midnight shows records that look out of order. Only the copied line carries the full date (`view.rs` `copy_line`).
- The "Only this operation" hint (key O) shows for any selected record (`console/keys.rs` hints filter only on `needs_record`), but the filter does nothing when the record has no operation, so the hint advertises a dead key on most records.

## Proposal

Show the date on a day change (a separator row or a tooltip). Show the hint only when the selected record has an operation.

## Test

Unit test of the hints for a selected record with and without an operation; a rows test with records on both sides of midnight.

## Decisions

- 2026-11-17, Jakob (asqr 01M7MW23TDSZK6C3JAMVJR3XS7): a divider row with the date where the day changes between two records (his suggestion), not a date in every timestamp.

## Relations

- Relates to: [Rework the GPUI developer console's layout and keys](01M7JC04HEW5G7ZAZSX0EDRFJH-rework-the-gpui-developer-consoles-layout-and-keys.md), same window
