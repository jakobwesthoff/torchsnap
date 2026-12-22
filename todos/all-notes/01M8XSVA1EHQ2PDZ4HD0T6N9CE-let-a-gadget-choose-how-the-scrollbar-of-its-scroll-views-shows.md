---
title: "Let a gadget choose how the scrollbar of its scroll views shows"
kind: feature
component: gadget-sdk
status: needs-discussion
horizon: someday
origin: discussion
tags: [api-design, ux, gpui-rewrite]
---
# Let a gadget choose how the scrollbar of its scroll views shows

A gadget cannot say how the scrollbar of a scrolling `div`, a list or a grid in its view shows, beyond what `overflow` gives it today. Jakob decided on 2026-12-03 (asqr round 181) not to add a kit field now, and wants the shape discussed before anything is built: he is not sure the field proposed below is the right answer.

## Where it stands

- A gadget sends its view as a tree of kit primitives (JSON, `gadgets/ui-kit/src/primitives.rs`), not as a WIT record. A new choice is a kit field, checked by the host (`gadgets/gadget-ui-host/src/primitive_check.rs`), drawn by the renderer (`crates/torchsnap-ui/src/primitive/`), documented on the docs site (https://docs.torchsnap.app/development/ui-kit/div/). It is no WIT change.
- What a gadget can choose today: a scrolling `div` with `overflow: auto` follows the window's rule, with `overflow: scroll` its bar always shows. Lists and grids always follow the window's rule.
- The window's rule (rounds 179 to 181, the package that follows them): the bar has a visibility of `FollowSystem`, `OnHover`, `Always` or `Never` in `torchsnap-ui`. The launcher draws its own lists and the gadget views in it with `OnHover`; Settings, the console and the update window follow macOS (`FollowSystem`). `Never` exists, but no window uses it yet.
- What a gadget cannot say: "never a bar", for example for a row of chips that scrolls sideways, or anything else per scroll view.

## The proposal of round 181 (not decided)

A field `scrollbar` on a scrolling `div`, a list and a grid with two values: `window` (the default, the window's rule) or `never`. `on-hover` and `always` stay out on purpose, so the windows look the same whatever the author picks (`always` exists already through `overflow: scroll`).

Points to discuss:

- Whether a separate field is the right shape at all, next to `overflow`, which already carries part of the choice (`auto` against `scroll`). One alternative is a third `overflow` value for "scrolls, no bar".
- Which values a gadget should get: only `never`, all four, or none.
- Whether `overflow: scroll` should keep forcing a bar in the launcher, where every other bar shows on hover.

## Constraints

An optional field with a default does not break older gadgets: they do not send it and get the default. So this can wait until a gadget needs it. No bundled gadget needs it on 2026-12-03.

## Revisit when

A gadget needs a scroll view without a bar, or the kit's scroll primitives are reworked.
