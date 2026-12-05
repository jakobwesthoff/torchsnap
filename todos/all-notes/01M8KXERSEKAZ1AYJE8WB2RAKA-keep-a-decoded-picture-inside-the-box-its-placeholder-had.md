---
title: "Keep a decoded picture inside the box its placeholder had"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, ux]
---
# Keep a decoded picture inside the box its placeholder had

Found while building fix step 4b of the primitives review (2026-11-29,
`30bbbd8b`); not yet reproduced in a test of its own. An `image`
primitive fills the box its parent gives it (`contain` or `cover`) and
has no size of its own. But once its picture is decoded, GPUI gives the
`img` element an automatic minimum size from the picture's own aspect,
so a picture whose aspect differs from the box makes the box larger: an
8×8 picture in an 80×60 cell lays out as 80×80. While the picture loads,
the placeholder has no such minimum and the box is 80×60. The box
therefore changes size when the picture arrives.

## Where

`crates/torchsnap-ui/src/primitive/image.rs`, `render`:
`img(image).size_full().object_fit(fit)`. Step 4b's late-picture redraw
(`LateRedraws` in `crates/torchsnap-app/src/windows/launcher/view_owner.rs`)
had looped on this until it was limited to one redraw per path and
request; its tests use 8×6 pictures to stay clear of it.

## Suggested fix

Give the `img` no automatic minimum (`min_w_0` and `min_h_0`, or the
equivalent), so the picture always fits the box its parent gives it. Test
first: an 8×8 picture in an 80×60 box keeps the box at 80×60 after it is
decoded, for `contain` and for `cover`.

## Decisions

- Jakob, 2026-11-29 (asqr round 81): file it. He asked in the same round
  whether `div`'s `aspect` sizing is needed at all; that is a separate
  question (round 82) and not part of this bug: the `image` primitive
  has no aspect of its own.
