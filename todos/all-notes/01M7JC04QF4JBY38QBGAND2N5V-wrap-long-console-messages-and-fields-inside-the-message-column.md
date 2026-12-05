---
title: "Wrap long console messages and fields inside the message column"
kind: bug
component: ui
impact: high
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# Wrap long console messages and fields inside the message column

Jakob reported it on 2026-11-16 from the Developer Tools window of the bundle built from gpui-rewrite 73c83442 (dark appearance, about 259 records after a start, two screenshots in the chat; the files were temporary screen captures and are not kept). The fields line under a message (`version=0.1.0 source=System path=/Users/jakob/Developme…`, `time=2026-11-16T14:50:31.568278+01:00 pool=all-year sha…`) runs past the right edge of the window and is cut off; Jakob: "why is everything cut off on the right instead of wrapping in its field properly?" The operation id (`#5`, `#4`, orange) stands alone on a third line of the row.

## Problem

Read in the code (2026-11-16), `record_row` in `console/rows.rs`: the fields are one string (`fields_text`) as the only text child of a `flex_row().flex_wrap()` div; that div has no `min_w_0`/`w_full`, and a value without spaces (a path) has a min-content width wider than the column, so the row's body grows past the window instead of wrapping. Because the body is wider than the column, the 56 px copy slot at the end of the row lands over the text (see the copy icon todo). The op id is a second flex item of the same wrapping row and moves to its own line whenever the fields string fills the width.

The Tauri row (`src/devtools/console/LogItemRow.tsx`) wrapped the message with `break-words` in a `flex-1 min-w-0` column, showed the fields only when the row was expanded (a chevron in a fixed 16 px slot, `hasMetadata` rows clickable), and drew each field as its own wrapping item (`flex flex-wrap gap-x-4 gap-y-0.5`, key violet-400, `=` muted, value secondary, 10 px mono).

## Suggested fix

Constrain the body (`min_w_0`, `w_full`, `overflow_hidden` on the column) and let long values break inside a word when needed; draw each field as its own item with key and value colours like Tauri; put the op id next to the duration in the head line or at the start of the fields. Decide with Jakob whether fields stay always visible (GPUI today) or collapse behind a chevron (Tauri). Test: a record with a 300-character path at a 600 px window lays out inside the list's width and the copy slot does not overlap the message bounds.

## Relations

- Part of: [Bring the GPUI developer console up to the Tauri console](01M7JC04HEW5G7ZAZSX0EDRFJH-bring-the-gpui-developer-console-up-to-the-tauri-console.md)
