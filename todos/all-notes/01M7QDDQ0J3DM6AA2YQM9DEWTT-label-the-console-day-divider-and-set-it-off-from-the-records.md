---
title: "Label the console day divider and set it off from the records"
kind: improvement
component: ui
origin: request
tags: [gpui-rewrite, ux]
---
# Label the console day divider and set it off from the records

Jakob's decision (asqr 2026-11-18): the developer console's divider where the day changes keeps the ISO date ("2026-11-18"), gets a label before it such as "Date changed:" so a reader understands what it marks, and a slightly different background so it stands out from normal log rows.

## Current state

`crates/torchsnap-app/src/windows/console/rows.rs`, `day_divider` (around line 385), draws a centred date only; tests in `console/tests.rs` around 2511-2545; reference `console-midnight-{light,dark}.png`.

## Done when

The divider reads "Date changed: <date>" (exact wording settled in the plan, shown to Jakob with the screenshot), has its own background token with text contrast of at least 4.5:1 on it in both themes, keeps its accessible group name, and the references are re-recorded.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
