---
title: "Keep the text beside an image in a horizontal stack readable"
kind: bug
component: ui
horizon: next
origin: request
tags: [gpui-rewrite, ux]
---
# Keep the text beside an image in a horizontal stack readable

In a gadget view, an image next to a text in a horizontal stack takes the whole row, so the text gets almost no width and runs down the right edge one letter per line. Seen on 2026-11-23 in a one-off render of a view with an image node and a text node in an `hstack`, pending and decoded alike. Jakob, the same day: "hier der text plötzlich in einer spalte runter läuft. das ergibt überhaupt keinen sinn".

## Problem

`image` in `crates/torchsnap-app/src/shared/gadget_view/content.rs` gives every image box `w_full()`, `aspect_ratio(4/3)` and `max_h(room)`, whatever its parent. In a column that is the column's width, which is right. In a row the box asks for the row's full width as a flex item, and the text sibling shrinks to its minimum.

## How it should look

Lead's definition, to be shown to Jakob in reference images before the merge:

- In a vertical stack, an image keeps the column's width with a 4:3 box up to the room's height, as today.
- In a horizontal stack, an image takes at most a third of the row and at most 240 pt, unless the node gives a size of its own (check what the model allows). Its siblings share the rest; a text wraps normally in its share.
- Image and text in a row are top-aligned, spaced by the stack's gap.
- The pending box (the shimmering loading block) and the failed box take the same box as the picture.

## Done when

Layout tests pin the image width in a row (a third, capped) and that a text beside it keeps its width and wraps by words; reference images of an image-and-text row, pending and decoded, light and dark; Jakob approves the look.
