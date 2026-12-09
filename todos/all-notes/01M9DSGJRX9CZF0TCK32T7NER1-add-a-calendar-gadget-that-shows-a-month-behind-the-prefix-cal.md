---
title: "Add a calendar gadget that shows a month behind the prefix cal"
kind: feature
component: gadgets
origin: request
tags: [ux, api-design]
---
# Add a calendar gadget that shows a month behind the prefix cal

Jakob's idea of 2026-12-09: a small WASM gadget that shows a month as a
calendar grid, so one can look up which weekday a date is, the ISO week
number and today's date without leaving the launcher. It talks to no
system calendar and lists no events. Every point below was decided by
Jakob in two design rounds on 2026-12-09; a prototype exists on the
private branch `calendar-proto` (3d539b5f4, not for merging as is).

## Decisions

- **Prefix** `cal ` (with the space), like the Dictionary's `dict `.
  The view opens with an empty query.
- **Navigation by query only:** empty is the current month, `3` is March
  of the current year, `2027-02` a month, `+1` and `-12` months relative
  to the current one. No buttons, no Left/Right paging (a view gets no
  keys), no month names in the query.
- **Today from a new host function, cut as gadget API 0.15 now.** The
  guest only has a UTC clock (`gadgets/gadget-sdk/src/time.rs`), and the
  WASI context has no `TZ`. The host already knows the offset
  (`chrono::Local`, `crates/torchsnap-ui/src/text/time_format.rs`).
  Suggested shape: `local-now() -> record { unix-seconds,
  utc-offset-seconds }` in the `platform` interface. A new minor is a
  hard cut for third-party gadgets (`gadgets/released-api/README.md`,
  "Changing the gadget API"), which Jakob accepted.
- **Design "banner-36"** of the prototype: a title band with today's
  date ("Mittwoch, 9. Dezember 2026"), a "KW 50" badge and "Tag 343";
  under it month and year, then a grid of square 36 pt cells, centred.
  Week starts Monday, ISO 8601 week numbers in a muted first column,
  weekday header semibold in text colour, Sunday red. Days of the
  neighbouring months much fainter (`Neutral(6)` in the prototype).
  Today is a ring, its week a band. No chevrons or neighbour month
  names, since nothing is clickable.
- **Height:** the grid shows only the weeks the month has, so the view
  is 264, 300 or 336 pt high (4, 5 or 6 weeks) and the card follows
  (ADR 71).
- **Language** is a gadget setting, German or English (two small name
  tables, no locale feature). English: "Wednesday, 9 December 2026",
  "CW 50", "Day 343", "Mo Tu We Th Fr Sa Su".
- **Date arithmetic with `chrono`** 0.4.45, `default-features = false,
  features = ["std"]` (MIT OR Apache-2.0, adds about 57 KB to the
  gadget, no time zone database). Check the licence again for the
  version that lands.
- The view keeps the paged month only while the launcher is open; on
  open it shows the current month. Midnight while the launcher is open
  is accepted.
- No actions on days (no copying a date).
- Bundled (`gadgets/bundled.toml`) and shown in the Development Guide as
  a second short example next to the Calculator.

## Not in this todo

Public holidays (phase 2). Jakob wants a detailed research round on
holiday data sources, licences and international coverage first. Known
so far: `holiday_de` 0.1.2 computes the holidays of all 16 German
states from 1995 with rule changes by year, Apache-2.0 AND MIT, about
29 KB, one maintainer, last release 2024-12.

## Kit gaps seen in the prototype

The prototype worked around these, none blocks the design above: no
text larger than 28 pt, no cell markers, no unequal grid tracks.
