---
title: "Draw the host's badges, progress bars, buttons and dialogs with the kit components they duplicate"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, ux]
---
# Draw the host's badges, progress bars, buttons and dialogs with the kit components they duplicate

ADR 35 (build gadget UI from layout primitives) and the spec say host and gadgets "look the same through the same
code". For four components that holds only inside a gadget tree:
`torchsnap-ui` keeps its own GPUI `Badge`, `ProgressBar`, `Button` and
`Modal` beside the kit's `badge`, `progress`, `button` and `dialog`, with
other sizes, other colour rules and other animations. The launcher shows
both in one window: the busy bar over a view is the host's 2 point
sliding bar (`9523f4c8d`, `697bd6a2f`), a gadget's progress inside the view
is the kit's 4 point sliding bar.

## Finding

| Kit (`gadgets/ui-kit/src/components/`) | Host twin (`crates/torchsnap-ui/src/`) | How they differ |
|---|---|---|
| `badge` (`badge.rs`, 45 lines): step 3 of a `Scale`, label colour per scale | `controls/badge.rs` (197 lines, tests, 16 reference pictures per platform): `Tone` with `palette.x.opacity(0.15)` tints, an `Outlined` look and a `Compact` look | other fill rule; `outlined()` has no product caller (only `badge_tests.rs` and the stories) |
| `progress` (`feedback.rs` lines 46 to 95): 4 pt track in `Border`, accent step 9, indeterminate = `animate` `slide` | `controls/progress_bar.rs`: 6 pt track (2 pt with `slim()`), `Fraction`, `Pulsing` and `Sliding` modes; `Sliding` (`697bd6a2f`) runs a segment across the track like the kit's slide, `Pulsing` is an opacity pulse with its own `PULSE_PERIOD` | the launcher's busy bar already uses `Sliding` at 2 pt (`9523f4c8d`); the update window still uses `Pulsing` at 6 pt; track colour (`palette.track`) and the heights still differ |
| `button` (`controls.rs` lines 20 to 176): `ButtonKind`, `ButtonSize`, focus ring from `look.focus_ring` | `controls/button.rs`: takes the kit's `ButtonKind` and `ButtonSize`, own hover and pressed fills (`style::tint` of the danger fill at 0.9 and 0.8) | same kinds, other colour sources |
| `dialog` (`controls.rs` lines 253 to 398) drawn by `primitive/overlay.rs` | `overlay/modal.rs` (317 lines) with `FocusTrap` | two dialog frames and two button rows; the overlay already borrows `modal::frame` and `modal::scrim` |

Host users of the twins: `Badge` in `windows/settings/pages/gadgets.rs`
line 610 and `layout/permission_list.rs` line 188; `ProgressBar` in
`windows/update/body.rs` lines 100 to 115 and
`windows/launcher/view_panel.rs` line 151 (the view's busy bar);
`Button` in the welcome and update windows; `Modal` in
`windows/settings/install/modal.rs` line 98.

The naming survey (finding 3, `design/naming-refactor/plan.md`) already
merged the twin enums (`ButtonVariant` into `ButtonKind`, `ControlSize`
into `ButtonSize`, the two `PULSE_PERIOD`s) and the colour roles.
This todo is about the components themselves: after that rename there
are still two implementations of each look.

## Why it is worth less than it costs

The case served is a host window that wants a GPUI element with a click
handler and no tree owner. For `Badge` and `ProgressBar` that does not
apply: both are display only, so `TreeElement::inert`, whose owner
keeps the `TreeOwner` defaults, draws the kit's version with no
callbacks. What the twins cost: about 900 lines with tests (before the sliding mode), about 40
reference pictures per platform (badge 16, button 18, progress 4,
modal 6), and a look that drifts: the work on ADR 52 (take the colours from the Radix scales) moving the kit's
badge to scale steps does not reach the settings page's badge.

## Proposal

1. Display-only first: the settings page's source badge, the permission
   tags and both progress bars draw the kit component through
   `TreeElement::new(..).no_stops()`. Delete `controls/badge.rs` and
   `controls/progress_bar.rs`. The compact badge of the permission list
   becomes the kit's badge or a `text` with a fill, a visual call.
2. Buttons and the install review's modal: decide whether host windows
   take the kit's look through the renderer (an owner per window that
   runs a `Handler` by path), or whether the host `Button` is kept and
   its colours come from the same `style::colour` resolution as the
   kit's, so the two cannot drift. The first removes a component, the
   second keeps the GPUI ergonomics of `.on_click`.

What is lost: the host badge's `Outlined` and `Compact` looks unless the
kit gets them; the update window's 6 point bar becomes 4 points, and its pulse becomes the slide.

## Effort and risk

Step 1 small to medium: four call sites, references of the settings,
update and launcher windows change. Step 2 medium to large and a design
decision. Check the accessibility of each: the host `ProgressBar` sets
`aria_numeric_value`, which the kit's `progress` would need to carry.

## To assess

- Is "host windows use the kit where a kit component exists" the rule,
  or only for the launcher (where it is today)?
- Which look wins where they differ: the 6 point bar of the update window or the kit's 4 points, and the pulse or the slide for indeterminate progress (the launcher already slides)?
- Does the kit's `progress` need an accessibility value first?

Found by Opus in the review of 2026-11-29 (rendering).

## Also found by Fable

I see the same twins and agree they should not stay as two looks. I weigh the direction differently for the host's own windows.

Drawing a single badge or bar through `TreeElement` costs more than it looks. Each `TreeElement` builds a tree, an `Rc<dyn TreeOwner>`, a `Context` per node and a path string per node in every frame, and the renderer gives a text no accessibility node of its own (`shared/launcher_parts/result_row.rs`, `accessible`: "The renderer gives the entry's texts no accessibility node, so the label spells out both lines"). The launcher's result list shows where that leads: eight one-entry trees with eight owners per page (todo `01M8MJRXH62MK9KF5P6TZDMYJQ`). A settings page with a tree per badge, per bar and per button would repeat that in every window.

So I would split the rule by size:

- A region that is a whole piece of gadget-style UI (a list, a detail, a dialog, the stats of a settings page) is a tree, and the kit draws it.
- A single control inside a host layout stays a GPUI element. To keep it from drifting, the element takes its numbers from the kit: `Badge` reads `BADGE_HEIGHT` and resolves `Scale` steps through `primitive::style::colour` instead of `palette.x.opacity(0.15)`, the bar takes the kit's height and track colour. One function per look in `torchsnap-ui` that both the renderer's style and the host element call would be the shared code ADR 35 asks for.

For the one concrete mismatch a user sees today, the launcher's busy bar over a view against a gadget's progress inside it, I would change the host bar to the kit's look (4 points, slide) and keep it a GPUI element.

What my variant loses against Opus's step 1: two implementations of the element remain, and only their numbers and colours are shared, so a change of structure (an icon in a badge) still has to be made twice.

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: medium.
- Holds (button has 16 references, not 18). The views: Opus draws badges and bars through `TreeElement`; Fable keeps single controls as GPUI elements that take the kit's numbers and colour resolution, and uses trees for whole regions. Fable's is stronger: a tree per badge repeats the eight-trees-per-page cost of the result list, and the renderer gives texts no accessibility node.
- Do now (done, slide `697bd6a2f`, 2 pt `9523f4c8d`): the launcher's busy bar takes the kit's look. Order after naming steps N2 and N1c, which move the colour roles and button kinds these controls use.
