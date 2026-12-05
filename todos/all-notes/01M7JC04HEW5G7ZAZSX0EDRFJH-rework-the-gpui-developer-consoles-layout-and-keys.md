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

Done: the Page key caps (`PgUp`/`PgDn`), the level pill colours, the content-sized columns (timestamp on one line), the wrapping of messages and fields, the copy icon, the resizable Source column with its header, the reveal of an off-screen selection (Page keys page by the rows in view), the closed source filter ("All sources", the one name or "N sources"), the key hint strip (whole hints wrap onto a second line), a colour dot per gadget and the row separation. Jakob decided on 2026-11-16: the dot's colour comes from a stable hash of the gadget id with probing to the next free colour over the sorted loaded gadgets (18:22, replacing a position rule), 16 colours, the host gets a neutral dot; rows get a hover fill and a hairline between them, no zebra stripes. The feature-by-feature comparison with the Tauri console is done (its table is in the rewrite logbook, `plans/rw-console-log.md`); its findings became steps and are fixed. The dot colours are done: each gadget gets a colour from an FNV-1a hash of its id, probing to the next free one over the sorted loaded gadgets, recomputed when the list changes. Open: keyboard resizing of the Source column ("Let the console columns be resized from the keyboard").

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
