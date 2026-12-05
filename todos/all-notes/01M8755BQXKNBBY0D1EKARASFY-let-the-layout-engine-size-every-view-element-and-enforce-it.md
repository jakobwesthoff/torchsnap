---
title: "Let the layout engine size every view element and enforce it"
kind: improvement
component: ui
origin: discussion
tags: [gpui-rewrite, ux]
---
# Let the layout engine size every view element and enforce it

Rule (Jakob, 2026-11-24): the UI does not compute layout geometry that the
layout engine can produce. The only accepted number is the virtual list's
window: the host must know which entries to ask a gadget for before it
renders. Every other exception is documented with its reason. The rule
applies now, must be documented in the repository and enforced.

## Why

On 2026-11-24 the clipboard detail cut its last rows: the code block took
a computed room (the launcher's `view_room()`, a page of rows, minus
constants for borders, padding, gap and the facts) and `detail.rs` read
`list_width` as the whole split's width while the launcher passed the
list pane's width, so the facts were estimated in one column and the room
came out 50 pt short. Tests passed a synthetic room and did not see it.
Fixed by a layout fill and a width contract (commits 7931d1eb, 078eadd8 on
rw-codefill), but the pattern remains elsewhere.

## Known sites (2026-11-24)

- `shared/gadget_view/detail.rs` ~258: detail room = room minus constants;
  still feeds the image cap.
- `shared/gadget_view/detail.rs` ~130: detail width derived from the list
  width by the share (correct now, but derived).
- `shared/gadget_view/mod.rs` ~806-813: the split's "above" part capped at
  room minus a row.
- `shared/gadget_view/content.rs` ~469, ~1020: images capped by
  room x 4:3 and `max_h(room)`.
- `shared/gadget_view/content.rs` ~758: scroll areas `fit_content(room)`.
- Unknown others: part of this todo is finding them (search for px
  arithmetic on room, width, height constants in torchsnap-app and
  torchsnap-ui).

## To do

- Document the rule (ADR) and the accepted exception.
- Enforce it: a check in `crates/torchsnap-app/tests/architecture.rs` or a
  lint that flags geometry arithmetic outside an allow-list; how exactly
  is open.
- Convert each site to layout (flex, `min_h_full`/`max_h_full`,
  `aspect_ratio`), each with a test on the real launcher geometry and
  content larger than the space; the conversions may reveal reusable
  components.
- GPUI note from the fix: a flex-grown box is no definite height for a
  child's percent height (a virtual list then gets 0); an absolute
  `size_full` child of the grown box works.

## Findings (architecture review, 2026-11-24)

- Result: of 384 candidate lines, most are allowed (design tokens, text measurement, bounds reads for hit tests, scroll and paint, list windowing). 18 violations form three chains: the gadget detail (room minus constants, derived width, facts height), the split's above cap, and the launcher card (room from a sum of constants, passed down as a fixed height). All five known sites of this todo are still present at moved lines.
- Recommendation: fix the detail and split chains first (M each), then the image and scroll caps (M), then the launcher card (L). Decide first whether the window size may come from row counts.
- Effort: about L overall.
- Enforcement: new geometry rules in crates/torchsnap-app/tests/architecture.rs (ban fit_content, ban the room name outside a windowing allowlist, ban heights summed from HEIGHT tokens, ban px arithmetic in size calls outside an allowlist), each with a planted test. Effort S for the rules.
- Open for Jakob: Q1 window size as an exception (recommend yes). Q2 name-based rule now, typed window later (recommend so). Q3 gallery screenshot harness allowlisted (recommend yes). Q4 emblem zoom, after reading emblem.rs near line 300.

Full report: [Layout review 2026-11-24](_assets/01M8755BQXKNBBY0D1EKARASFY-let-the-layout-engine-size-every-view-element-and-enforce-it/layout-review-2026-11-24.md)

## Decisions

- 2026-11-24, Jakob: the window size may be computed in code, as the one documented exception; everything drawn inside the window is laid out by flex. Fix the layout in the next round.
- 2026-11-24, lead: enforce the rule by name patterns first, with the screenshot harness on the allowlist; a typed list window may follow later. Paging keeps its row count but reads the list's height after layout.
- 2026-11-24, Jakob: after the implementation, at least an opus review against written criteria: the layout engine sizes everything, nothing got more complicated than before just to remove a number, and any refactoring of a surrounding component or structure that makes the parts fall into place cleanly is done, not avoided. The implementation brief names the same criteria; no initial multi-model plan review.
- 2026-11-24, Jakob: in the same round, split the launcher's render side into panels with props (`LauncherRoot`, `ResultsPanel`, `NoticeBar`, `ViewPanel`), split `ViewSurface::render` (22 props, 272 lines), and move `gadget_view` under `windows/launcher/` in separate files. `ViewPanel` loses its `room` prop in the layout chain, so both are done together (size review of the launcher, asset of the plan todo).

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
