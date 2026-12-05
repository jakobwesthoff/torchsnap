---
title: "Give the note under a settings row space above it instead of a divider"
kind: bug
component: ui
horizon: next
origin: request
tags: [ux, rendering, gpui-rewrite]
---
# Give the note under a settings row space above it instead of a divider

Jakob, 2026-12-01, on the Mac: on the App Launcher settings page, the rescan result "Found 170 applications" under the "Rescan applications" row has no space above it. It sits directly under a divider line, with 10 pt below it. Find out why, discuss it with Jakob in asqr with pictures, then fix it.

## Cause (read in the code, 2026-12-01)

- A settings item adds its row and, when there is something to say, a note under it (`item_elements` in `crates/torchsnap-app/src/windows/settings/page_view.rs`): an action's message (`message_note`, ~line 1137), an action's error and a field's refusal (`note_under`, a `RowNote` from `crates/torchsnap-ui/src/layout/row_note.rs`), and a view item's message.
- Both note kinds are built to hang under their row: 16 pt at the sides, 10 pt below (`RowNote::PADDING_BELOW`), nothing above, the row's own bottom padding standing in for it. `RowNote`'s doc: "a line of small text under a row".
- But `Section` (`crates/torchsnap-ui/src/layout/section.rs`, `render`) draws a hairline between every two children, and the page hands it the row and the note as two children. So a hairline separates the note from its row, and the note starts right at the hairline.
- It shows wherever a note appears: the rescan buttons of the App Launcher and System Settings gadgets, every action message and error, field refusals, the view item's message. The reference `settings-gadget-page-view-item-message-{dark,light}.png` shows it too ("Compacted 42 notes").
- The same placement gap is behind the unpadded statistics (todo `01M8RJCZ0Z…`): the section takes every element it gets as a row of its own.

## Options to discuss

1. The note belongs to its row: the page groups a row with its notes as one section child, so no hairline falls between them, and the note keeps its current padding (it then reads as part of the row, under the description).
2. Keep the hairline, give the note the vertical padding of a row (a small row of its own under the divider).
3. Show the message in the row itself, in place of the description, while it is shown.

## Evidence

- [Jakob's screenshot](_assets/01M8RMK5VAHEY51WSRTTH7VANE-give-the-note-under-a-settings-row-space-above-it-instead-of-a-divider/rescan-mac.png), App Launcher settings, dark, Mac.

## Relations

- Relates to: [Find out why the statistics on a settings page sit without padding and in the wrong fonts](01M8RJCZ0ZKC2597X0SDG8XS55-find-out-why-the-statistics-on-a-settings-page-sit-without-padding-and.md)

## Decisions

- Jakob, 2026-12-01 (chat): file it, then discuss it in asqr as with the statistics.
- Jakob, 2026-12-01 (asqr round 105): option 2, without pictures first. The hairline stays; every note under a settings row (`RowNote` and the action and view-item messages in `page_view.rs`) gets the vertical padding of a row, `Row::PADDING_Y` (10 pt) above and below, so it reads as a small row of its own. Update the references that show a note (`settings-gadget-page-view-item-message-*`, `settings-save-failed-*` and any other), Linux only while no Mac is available.
