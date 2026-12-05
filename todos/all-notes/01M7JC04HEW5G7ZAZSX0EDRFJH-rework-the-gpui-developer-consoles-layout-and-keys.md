---
title: "Rework the GPUI developer console's layout and keys"
kind: plan
component: ui
impact: high
horizon: next
origin: request
tags: [gpui-rewrite, ux, logging]
---
# Rework the GPUI developer console's layout and keys

Jakob reported it on 2026-11-16 from the Developer Tools window of the bundle built from gpui-rewrite 73c83442 (dark appearance, about 259 records after a start, two screenshots in the chat; the files were temporary screen captures and are not kept). He listed four problems he saw at a glance and said "that is only what i quickly saw": the level filter buttons lost their level colours, a single digit sits below every timestamp, the table cannot be resized, and text is cut off on the right instead of wrapping in its field. He added that the Copy button looks out of place and covers the rendered text, and that the arrow keys should first bring an off-screen selection back into view. This plan collects the fixes; the console lives in `crates/torchsnap-app/src/windows/console/` (`mod.rs` toolbar and window, `rows.rs` record rows, `keys.rs`, `model.rs`). The Tauri console it is measured against is `src/devtools/console/` on `main` (`ConsoleToolbar.tsx`, `LogItemRow.tsx`, `TreeLogList.tsx`).

## Decisions

- 2026-11-16, Jakob (asqr 01M7JC4ZFP2XWC8Z8BFEFJT4M8): parity with the Tauri console is not the goal; the console was rebuilt because the old one was not very useful. Free hand, as long as the result is stable, sensible and at least as usable as before, preferably better. Tauri is a reference for what existed, not a spec.
- 2026-11-16, Jakob: column widths must not be constants tuned to one font ("das wirkt fragil"); they come from the content.
- 2026-11-16, Jakob (asqr 01M7JCYVE967VP2PWKBEGNEGWW): only the Source column resizes; a dragged width lives only while the console window is open; a header click does not sort or filter; field keys and values use existing palette tones.

## Steps

Done: the Page key caps (`PgUp`/`PgDn`), the level pill colours and the content-sized columns (timestamp on one line). Open: "Wrap long console messages and fields inside the message column" and "Show the console's copy action as an icon in its own slot", then "Bring an off-screen console selection into view before the arrow keys move it" (Page keys then page by the rows in view) and "Let the console's columns be resized" (a generic column layer in `torchsnap-ui`). "Compare the GPUI console with the Tauri console feature by feature" finds what Jakob did not get to; its findings become further steps.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
