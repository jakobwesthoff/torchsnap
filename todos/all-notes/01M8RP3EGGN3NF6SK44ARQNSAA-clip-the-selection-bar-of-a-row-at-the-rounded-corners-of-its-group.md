---
title: "Clip the selection bar of a row at the rounded corners of its group"
kind: bug
component: ui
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

## What the effort study found (2026-12-01, read-only, checked by the lead)

- GPUI cannot clip to a rounded rectangle. `ContentMask` holds only `bounds` and its doc comment says "only rectangular content masks are supported" (`gpui/src/window.rs`, Zed rev `faf8f0b`); every shader clips against that rectangle. Zed says so in its own code ("GPUI can't clip children to rounded corners", `agent_ui/src/entry_view_state.rs`) and gives children per-corner radii in its lists instead.
- `Style::overflow_mask` already insets the mask by the border widths, so the clip is the padding box: square corners where the inner border curve has radius `outer - border`.
- Options weighed: a GPUI fork with a rounded mask (about 400-700 lines over three shader backends, rebased at every GPUI bump); a rule in our `div` renderer (about 300-450 lines with tests); the group drawing the bar (fixes only the bar); rows inset by 2-3 pt (changes the look, helps only `group`).
- Reach today: the kit `group` (gadget content) for certain; the bottom corners of the launcher `Card` when its last row is selected probably (inferred, not checked in the app).
- The corner fringe (todo below) has another cause: GPUI paints fill and border as two quads that both antialias the same curve. None of the options fixes it, and the renderer rule adds rounded corners with fill and border where it can show.
- Full findings with file:line evidence: logbook `design/clip-corners/findings.md` (2026-12-01).

## Decided (Jakob, asqr round 125, 2026-12-01)

- Build the rule in the `div` renderer (`crates/torchsnap-ui/src/primitive/div.rs`): the first and last child that reach a rounded box's corner (stretch alignment, no padding, no wrap) get the inner radius `outer - border` on their outer corners, through the render `Context`. That covers the selection bar, the selected and hover fill, the focus ring, images (with a small hook in `image.rs`) and gadget content; no GPUI fork, no change to the gadget interface. An ADR.
- First a probe with pictures: set the top-left and bottom-left radius of the group story's rows by hand (about 5 lines, throwaway), render on Linux light and dark, and show Jakob how the 2 px bar runs out along the curve. Then the build plan goes to him as a structured asqr round, step by step.
- The corner fringe stays its own todo, for later (not right after this one).

## Evidence

- [R15, the bar outside the curve](_assets/01M8RP3EGGN3NF6SK44ARQNSAA-clip-the-selection-bar-of-a-row-at-the-rounded-corners-of-its-group/R15.png) and [the whole picture](_assets/01M8RP3EGGN3NF6SK44ARQNSAA-clip-the-selection-bar-of-a-row-at-the-rounded-corners-of-its-group/R15-full.png) (`components-group-dark.png`).

## Relations

- Relates to: [Keep the fill of a rounded div with a border inside the border at the corners](01M8RM6Y6VDWATEB92MB87QGAR-keep-the-fill-of-a-rounded-div-with-a-border-inside-the-border-at-the.md)

## Decisions

- 2026-12-01, Jakob, asqr round 106: file it (Todo anlegen). His note: "ja sollte eigentlich abgeschnitten sein, aber ich hätte gerne eine asqr session dazu wie aufwendig es wird das umzusetzen"
- 2026-12-01, Jakob, asqr round 125: the renderer rule, probe pictures first, the fringe separate and later.
- 2026-12-01, Jakob, asqr rounds 129 and 130: the probe look approved; the build plan approved (rule, five new internal names, limits, steps; logbook `design/clip-corners/plan.md`).
