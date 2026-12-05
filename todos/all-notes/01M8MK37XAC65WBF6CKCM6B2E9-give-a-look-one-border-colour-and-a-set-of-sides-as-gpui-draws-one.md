---
title: "Give a look one border colour and a set of sides, as GPUI draws one colour per element"
kind: refactor
component: gadget-sdk
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, api-design]
---
# Give a look one border colour and a set of sides, as GPUI draws one colour per element

The wire lets a `div`'s look name a colour per border side
(`border: Edges<Option<Color>>`), but GPUI draws one border colour per
element. The renderer takes the first side's colour for all of them, and
the spec documents that rule. So the wire can say something the host
cannot draw and silently draws something else. No component and no
bundled gadget sets two different side colours. A type with one colour
and a set of sides says exactly what is drawn.

## Finding

- `gadgets/ui-kit/src/tokens.rs` line 356: `pub border:
  crate::Edges<Option<Color>>` on `Style`, with `border_width` for all
  sides.
- `crates/torchsnap-ui/src/primitive/style.rs` lines 277 to 306: each
  side with `Some` gets the width, and the colour of the first `Some` in
  top, right, bottom, left order goes to `border_color`.
- `crates/torchsnap-ui/src/primitive/look.rs` lines 101 to 114: `merged`
  combines base and state deviation side by side, so a state can change
  one side's colour, which the drawing then applies to every side. A
  hover deviation goes through GPUI's `group_hover` refinement
  (`refinement`, lines 129 to 141), which sets one `border_color` for the
  element.
- Spec "Divs": "GPUI draws one border colour per element, so sides with
  different border tokens all take the colour of the first side that has
  one, in the order top, right, bottom, left."
- Every user sets one colour: `components/controls.rs` line 134
  (`Edges::all(Some(border))`), `frames.rs` lines 79 to 91 (left only,
  `Clear` then accent), line 117 (all sides `Border`),
  `list_with_detail.rs` line 115 (left `Divider`),
  `gadgets/emoji-picker/src/lib.rs` lines 703 to 709 (one side).
- The decode pre-scan's bound counts the worst node with "a step colour
  on every border side" in the base and all five states
  (`gadgets/gadget-ui-host/src/decode.rs` line 30, `MAX_OBJECTS_PER_NODE =
  67`).

## Why it is worth less than it costs

The case served is a gadget author who wants a red top and a blue left
border. GPUI cannot draw it, so that author gets one colour anyway,
without an error. This is the pattern ADR 106 (send the gadget UI tree as strict JSON) rules out for trees ("the
host repairs nothing"): a value the host reinterprets instead of
refusing.

## Proposal

- `Style { border: Option<Color>, sides: Sides, border_width, .. }` where
  `Sides` is the set of sides (four bools, or `all`/`left`/... helpers);
  `sides` defaults to all when a colour is set. A state deviation then
  overrides the colour and, if it names them, the sides.
- Alternative with no type change: the host check refuses a look whose
  sides name different colours, as `BadValue`. Keeps the wire, removes
  the silent rule, costs a check and a test.
- Drop the spec's first-side sentence either way; lower
  `MAX_OBJECTS_PER_NODE` with the type change.

What is lost: per-side colours, which nobody can see today. If GPUI
gains per-side colours later, the type grows back.

## Effort and risk

Small. Five component and gadget sites, the renderer's `apply_style` and
`merged`, the pre-scan bound and its pinning test, `components/tests.rs`
assertions on `border.left`. Pixels stay the same.

## To assess

- Type change or refusal?
- Does a state deviation need to change which sides have a border (the
  selection edge keeps its side and changes only its colour from
  `Clear`), or only the colour?

Found by Opus in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small. Take the type change, not the refusal: it makes the impossible value unwritable.
- Holds (the emoji picker sets all four sides, not one; still no user sets two colours). Lower `MAX_OBJECTS_PER_NODE` with it. Batch with the other tree wire changes.
