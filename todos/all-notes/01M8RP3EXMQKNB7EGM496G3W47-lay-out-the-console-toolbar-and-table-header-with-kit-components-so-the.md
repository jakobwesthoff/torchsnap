---
title: "Lay out the console toolbar and table header with kit components so the controls match"
kind: improvement
component: ui
status: needs-discussion
origin: review
tags: [rendering, gpui-rewrite, ux]
---
# Lay out the console toolbar and table header with kit components so the controls match

Two findings in `console-light`:

- The filter field "Filter records" has no border or fill, and its placeholder is set larger than the "All sources" select next to it, which has a border and smaller text. The filter reads as loose text and not as an input, and the two controls of one toolbar row differ in size and style. (Severity: polish, likely. Linux shows the same, checked by the lead.)
- In the table header the labels "Level" and "Source" sit next to each other with a gap of about one space, while "Time" and "Message" have wide gaps, and the "Source" header does not line up with the dot that starts each source value. (Severity: polish, unsure. Not compared on Linux.)

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified both findings on the crops) and decided in asqr round 106 the same day.

## What the code shows (read 2026-12-01)

All in `crates/torchsnap-app/src/windows/console/mod.rs`:

- The filter is `TextField::new("console-filter", "Filter records", window, cx)` with `set_placeholder("Filter records", cx)` (around line 199); the source select is built around line 926 (`SelectOption::new(ALL_SOURCES, "All sources")`).
- The header columns are `ColumnSpec::new("time" ...)`, `"level"` with `Resize::Fixed` and `"source"` with `Resize::Drag` (around line 178). The widths are measured in `measure_columns` (around line 877): level from the semibold level labels or the mono "Level", source from the source labels plus `rows::SOURCE_DOT` and `rows::SOURCE_DOT_GAP` (in `rows.rs`) or the mono "Source". So the header cell is as wide as its text, with no allowance, while the value cells add the dot; that explains a header label that starts left of the dot and sits close to its neighbour.

## What Jakob wants

He wants it discussed how, and the end result built from clean components: the toolbar and header laid out by kit components (a text field with the same look and size as the select, a header cell that shares its column's inset), not "just made to look finished" by tuning values in this window. Bring options to the discussion: use the kit's text field and select with a shared control height in one toolbar component; build the header from one header component that takes the column's padding and the dot indent.

## Evidence

- [R23, the toolbar](_assets/01M8RP3EXMQKNB7EGM496G3W47-lay-out-the-console-toolbar-and-table-header-with-kit-components-so-the/R23.png) and [the whole picture](_assets/01M8RP3EXMQKNB7EGM496G3W47-lay-out-the-console-toolbar-and-table-header-with-kit-components-so-the/R23-full.png) (`console-light.png`).
- [R24, the table header](_assets/01M8RP3EXMQKNB7EGM496G3W47-lay-out-the-console-toolbar-and-table-header-with-kit-components-so-the/R24.png) and [the whole picture](_assets/01M8RP3EXMQKNB7EGM496G3W47-lay-out-the-console-toolbar-and-table-header-with-kit-components-so-the/R24-full.png) (`console-light.png`).

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen). His note: "ja aber auch hier will ich diskutieren wie. das soll am ende durch saubere komponenten gelayoutet werden und nicht "einfach nur fertig gemacht" werden"
