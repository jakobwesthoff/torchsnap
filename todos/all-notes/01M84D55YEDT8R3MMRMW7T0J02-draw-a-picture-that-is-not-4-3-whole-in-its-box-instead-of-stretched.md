---
title: "Draw a picture that is not 4:3 whole in its box instead of stretched"
kind: bug
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# Draw a picture that is not 4:3 whole in its box instead of stretched

A picture whose shape is not 4:3, such as a portrait photo, may be drawn stretched to fill its 4:3 image box in a gadget view instead of whole and centred. Seen on 2026-11-23 in a one-off render of a portrait picture in a view; not confirmed yet, since the test picture there was a hand-made `RenderImage`, which may be the cause.

## Problem

`image` in `crates/torchsnap-app/src/shared/gadget_view/content.rs` draws a decoded picture with `img(...).size_full().object_fit(ObjectFit::Contain)` inside a box of `w_full`, `aspect_ratio(4/3)`. With Contain, a 3:4 picture should stand centred in the box with empty margins. The render showed it edge to edge. First confirm with a picture decoded the way the host decodes one (a real portrait PNG through the image pool, `decode_box` with `Fit::Contain`), then find which step stretches it: the decode into the box size, GPUI's `object_fit` for a `RenderImage`, or the test's picture.

## How it should look

A picture is drawn whole, centred in its box, with the box's tinted inset colour in the margins. `ImageFit::Cover` still fills the box and crops.

## Done when

A test with a portrait picture decoded the host's way pins that it is letterboxed and centred (or shows the claim is wrong, then this todo is closed with that finding); reference images of a portrait and a landscape picture in a view.

## Relations

- Relates to: [Keep the text beside an image in a horizontal stack readable](01M84D4TWK4CJ439G8PVYM2W6W-keep-the-text-beside-an-image-in-a-horizontal-stack-readable.md)
