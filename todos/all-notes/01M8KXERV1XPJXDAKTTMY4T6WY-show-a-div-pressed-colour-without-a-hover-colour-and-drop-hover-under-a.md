---
title: "Show a div pressed colour without a hover colour and drop hover under a disabled actionable"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, ux]
---
# Show a div pressed colour without a hover colour and drop hover under a disabled actionable

Found while building fix step 4b of the primitives review (2026-11-29,
`30bbbd8b`), from reading GPUI; not reproduced in a test. A `div` can
carry its own look for pointer states (`Look` with `hover` and
`pressed`). Two of them misbehave:

1. A `div` whose look has a `pressed` colour but no hover colour and no
   handler never shows the pressed colour: GPUI registers a press only on
   an element with a hitbox, and such a `div` has none.
2. A `div` with a hover look inside a disabled `actionable` still lights
   up under the pointer, as if the button could be clicked.

Text, time and icons got their pointer colours in step 4b with both
cases handled (`with_pointer_colours` in
`crates/torchsnap-ui/src/primitive/look.rs`: a leaf with a pressed colour
gets an id and a no-op `on_mouse_down`; disabled skips both colours).
The `div` look path has neither. No kit component sets `div` pointer
looks yet, so nothing visible is affected today.

## Decided fix (Jakob, 2026-11-29, asqr round 83 "regeln")

- A `pressed` look only makes sense where something can be pressed: the
  host's check refuses a `div` with a `pressed` look outside an
  `actionable`. Inside one, the `div`'s pressed look follows the
  actionable's press (as text and icons do since step 4b), with or
  without a hover look.
- Under a disabled `actionable`, the renderer ignores the hover and
  pressed looks of every `div` inside it.
- A hover look stays allowed on any `div`.

Test first with draw tests as step 4b's colour tests do (headless
captures), and a check test for the refusal. The kit's `button` already
derives its hover and pressed fills from its colour scale (step 9 to 10)
and sets none when disabled, so it is not affected.

## Decisions

- Jakob, 2026-11-29 (asqr round 81): file it. Round 82: asked whether buttons are divs or components (both: an `actionable` around a styled `div`, built by the kit's `button`) and whether pressed needs hover (yes, today). Round 83: the two rules above; build it right after step 5a.
