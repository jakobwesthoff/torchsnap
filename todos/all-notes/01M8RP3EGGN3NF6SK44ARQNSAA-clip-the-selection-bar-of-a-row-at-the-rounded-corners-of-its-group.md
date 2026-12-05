---
title: "Clip the selection bar of a row at the rounded corners of its group"
kind: bug
component: ui
status: needs-discussion
horizon: next
origin: review
tags: [rendering, gpui-rewrite]
---
# Clip the selection bar of a row at the rounded corners of its group

In `components-group-dark` (the light twin shows the same tick) the orange selection bar of the selected row of a group is not clipped by the card's rounded corner: at the bottom left it keeps its square end and sticks out past the curved border as a visible orange edge. The story is a card with two rows, the second selected. Severity: fault, sure. Not compared on Linux.

It resembles the corner fringe of the todo `01M8RM6Y6VDWATEB92MB87QGAR-keep-the-fill-of-a-rounded-div-with-a-border-inside-the-border-at-the.md` (a fill peeking out of a rounded border) and both are about how a box clips or draws its content at rounded corners, but here it is a visible orange edge of a child, not an antialiasing fringe.

Found in the picture review of the macOS references on 2026-12-01 (one agent looked at every reference picture on its own for render faults and implausible content; the lead verified this finding on the crop) and decided in asqr round 106 the same day.

## What the code shows (read 2026-12-01, not reproduced beyond the reference)

- `group` in `gadgets/ui-kit/src/components/frames.rs` builds a body with `overflow` hidden on both axes, `Radius::Lg` and a border. A selected row's accent bar comes from `selection_edge()` (a 2 px left border in accent step 9) on the row inside the body.
- The `div` renderer applies the clip with `overflow_hidden()` / `overflow_x_hidden()` in `crates/torchsnap-ui/src/primitive/div.rs`. GPUI's content mask is a rectangle, which is why the mascot overlay rounds its own corners ("The card's corners; its clip is a rectangle", `crates/torchsnap-app/src/shared/launcher_parts/mascot_info_overlay.rs`). A child that reaches the corner is therefore cut square at the box, not at the curve.
- The story is `group_story` in `crates/torchsnap-ui/tests/visual/stories/components.rs`.

## What Jakob wants

The content should be clipped at the rounding, as he writes. But before it is built he wants an asqr session on how much work that is: whether GPUI can clip to a rounded rectangle at all (a corner-radius content mask), the cost of the alternatives (the child rows take the group's radius at the first and last position, an inner radius of `radius - border`, drawing the bar as part of the group's border), and what each costs per box and in how many places. Prepare that estimate with pictures, then decide. Check the corner fringe todo's findings together with it.

## Evidence

- [R15, the bar outside the curve](_assets/01M8RP3EGGN3NF6SK44ARQNSAA-clip-the-selection-bar-of-a-row-at-the-rounded-corners-of-its-group/R15.png) and [the whole picture](_assets/01M8RP3EGGN3NF6SK44ARQNSAA-clip-the-selection-bar-of-a-row-at-the-rounded-corners-of-its-group/R15-full.png) (`components-group-dark.png`).

## Relations

- Relates to: [Keep the fill of a rounded div with a border inside the border at the corners](01M8RM6Y6VDWATEB92MB87QGAR-keep-the-fill-of-a-rounded-div-with-a-border-inside-the-border-at-the.md)

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen). His note: "ja sollte eigentlich abgeschnitten sein, aber ich hätte gerne eine asqr session dazu wie aufwendig es wird das umzusetzen"
