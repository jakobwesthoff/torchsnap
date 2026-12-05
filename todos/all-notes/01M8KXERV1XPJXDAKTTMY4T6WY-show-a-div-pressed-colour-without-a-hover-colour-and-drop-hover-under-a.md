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

## Suggested fix

Apply the same two rules to the `div` look: a `pressed` look gives the
`div` an id and a hitbox (a no-op mouse-down listener), and a disabled
actionable drops the hover and pressed looks of the `div`s inside it.
Test first with draw tests as step 4b's colour tests do (headless
captures).

## Decisions

- Jakob, 2026-11-29 (asqr round 81): file it.
