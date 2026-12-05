---
title: "Give a view's hint text the launcher's spacing and type"
kind: bug
component: ui
impact: high
origin: request
tags: [gpui-rewrite, ux]
---
# Give a view's hint text the launcher's spacing and type

The calculator's view behind `=` shows the hint "Type a math expression, such as 2 + 3 * 4 or sqrt(144)" glued to the top-left corner of the list area: no side padding (the text starts at the window edge, left of the rows' icons), no space above or below, and a size and weight that match nothing else in the launcher. Jakob, 2026-11-21, with a screenshot: "einfach da oben links in die Ecke geklatscht, da stimmt das Spacing nicht, der Font stimmt nicht richtig, die Größe stimmt nicht."

## Where it comes from

`gadgets/calculator/src/lib.rs`, `view()` (rw-u5core at 8599ca44, about line 431): `ui::text(..).caption().muted()` as a display node above the history list in a `ui::vstack().gap(Small)`. The launcher draws display nodes above a list without the row inset the list uses, so any gadget's text above a list has the same fault.

## What it should be

Display nodes above a list in a launcher view take the list's horizontal inset (aligned with the rows' content, or with the icon column), a vertical rhythm that matches the section headers, and a type size and colour from the launcher's scale (a caption or secondary text as used for section headers or subtitles). Decide whether the fix is in the host (the room's layout for display nodes) or in the model crate's vocabulary, so every gadget gets it, not only the calculator. Show Jakob a before/after screenshot of the `=` view, light and dark.
