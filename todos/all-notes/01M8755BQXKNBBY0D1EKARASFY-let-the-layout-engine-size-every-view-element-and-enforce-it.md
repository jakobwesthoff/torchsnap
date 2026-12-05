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

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
