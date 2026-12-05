---
title: "Bring the GPUI developer console up to the Tauri console"
kind: plan
component: ui
impact: high
horizon: next
origin: request
tags: [gpui-rewrite, ux, logging]
---
# Bring the GPUI developer console up to the Tauri console

Jakob reported it on 2026-11-16 from the Developer Tools window of the bundle built from gpui-rewrite 73c83442 (dark appearance, about 259 records after a start, two screenshots in the chat; the files were temporary screen captures and are not kept). He listed four problems he saw at a glance and said "that is only what i quickly saw": the level filter buttons lost their level colours, a single digit sits below every timestamp, the table cannot be resized, and text is cut off on the right instead of wrapping in its field. He added that the Copy button looks out of place and covers the rendered text, and that the arrow keys should first bring an off-screen selection back into view. This plan collects the fixes; the console lives in `crates/torchsnap-app/src/windows/console/` (`mod.rs` toolbar and window, `rows.rs` record rows, `keys.rs`, `model.rs`). The Tauri console it is measured against is `src/devtools/console/` on `main` (`ConsoleToolbar.tsx`, `LogItemRow.tsx`, `TreeLogList.tsx`).

## Steps

The four layout bugs come first, in any order: "Colour the console's level filter pills by level", "Keep the console timestamp on one line", "Wrap long console messages and fields inside the message column" and "Show the console's copy action as an icon in its own slot". Then "Bring an off-screen console selection into view before the arrow keys move it". "Let the console's columns be resized" is a new feature (the Tauri console had fixed columns too). "Compare the GPUI console with the Tauri console feature by feature" finds what Jakob did not get to; its findings become further steps.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
