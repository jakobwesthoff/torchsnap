---
title: "Show the console's copy action as an icon in its own slot"
kind: bug
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# Show the console's copy action as an icon in its own slot

Jakob reported it on 2026-11-16 from the Developer Tools window of the bundle built from gpui-rewrite 73c83442 (dark appearance, about 259 records after a start, two screenshots in the chat; the files were temporary screen captures and are not kept). Under the pointer, a row shows a text button "Copy" with a raised background that lies over the record's text at the right edge; Jakob: "the copy button looks horrible out of place, is overlayed on the rendered output and well ideally should just be a well placed nicely styled copy icon maybe?"

## Problem

Read in the code (2026-11-16): `record_row` in `console/rows.rs` puts `CopyButton::new(.., "Copy", "Copied").size(ButtonSize::Small)` into a 56 px `flex_none` slot at the end of the row, shown only under the pointer or on the selected row. The slot overlaps the text because the body overflows (see the wrapping todo), and a labelled button is heavier than the rest of the row. The Tauri row (`LogItemRow.tsx`) had a Heroicons `clipboard-document` icon at 14 px in its own slot after the duration and the chevron, transparent until the row was hovered, muted colour turning primary on hover, title "Copy to clipboard".

## Suggested fix

An icon button (clipboard-document, 14 px, the app's Heroicons set) in a fixed slot inside the message line, with a tooltip "Copy" and a short "Copied" state (check icon); keep the hover-or-selected rule and the `c` key. Keep its accessible name. Update the console references.

## Relations

- Part of: [Bring the GPUI developer console up to the Tauri console](01M7JC04HEW5G7ZAZSX0EDRFJH-bring-the-gpui-developer-console-up-to-the-tauri-console.md)
