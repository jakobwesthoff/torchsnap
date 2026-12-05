---
title: "Keep the console timestamp on one line"
kind: bug
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# Keep the console timestamp on one line

Jakob reported it on 2026-11-16 from the Developer Tools window of the bundle built from gpui-rewrite 73c83442 (dark appearance, about 259 records after a start, two screenshots in the chat; the files were temporary screen captures and are not kept). Every row shows a single digit on a second line below the time (`14:50:31.55` then `2`); Jakob asked what that digit is.

## Problem

Read in the code and computed (2026-11-16): it is the last millisecond digit wrapping. `clock` in `console/rows.rs` formats `%H:%M:%S%.3f` (12 characters, `14:50:31.552`); the row sets Menlo (`MONO_FONT_FAMILY`) at 12 px, about 7.22 px per character, so the text needs about 86.7 px, while the time cell is `.w(px(84.))`. The Tauri row used 11 px in an 85 px cell (`LogItemRow.tsx`, `w-[85px] text-[11px] tabular-nums`). Every row is therefore two lines tall, which also doubles the list's height.

## Suggested fix

Size the time cell from the font (measure the widest clock string, or `whitespace_nowrap` with a width computed from the character advance) instead of a constant; a test that lays out a row with `23:59:59.999` and asserts the time cell is one line high. Check the other fixed cells (level 44 px, source 96 px with ellipsis, host tag 32 px) the same way. Also decide the font size: the Tauri console used 11 px for rows.

## Relations

- Part of: [Bring the GPUI developer console up to the Tauri console](01M7JC04HEW5G7ZAZSX0EDRFJH-bring-the-gpui-developer-console-up-to-the-tauri-console.md)
