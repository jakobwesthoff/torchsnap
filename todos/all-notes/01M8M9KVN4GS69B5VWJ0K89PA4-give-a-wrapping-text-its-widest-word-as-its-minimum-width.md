---
title: "Give a wrapping text its widest word as its minimum width"
kind: improvement
component: ui
status: needs-discussion
origin: discussion
tags: [gpui-rewrite, performance]
---
# Give a wrapping text its widest word as its minimum width

A wrapping `text` primitive in a row has a minimum width of nothing
(`min_w_0` in `crates/torchsnap-ui/src/primitive/text.rs`), so it shrinks
into the room its neighbours leave and wraps there. The cost: a short
label beside a long text breaks mid-word unless the gadget puts it in a
`div` with `shrink: 0`. CSS gives a text the width of its widest word as
its minimum instead, so a label stays whole on its own. This todo is that
variant ("variant 3" of round 47 on 2026-11-27); round 47 chose the
minimum of nothing for now ("variant 2") and this todo for later.

## Why the text needs a minimum at all

GPUI measures a text's smallest width (the min-content probe in
`gpui/src/elements/text.rs`, `request_layout` at `faf8f0b6`, `measure` at `2ef6b6b4`) on one unwrapped line: it
uses a wrap width only for a definite available width. Without a minimum
of its own, flexbox's automatic minimum keeps a wrapping text in a row at
its whole line, so it runs past the row's edge. The kit's components set
their widths themselves (the list entry's text column and the facts'
value have a minimum of 0, the facts' label does not shrink, each half of
a split has a minimum of 0), so none of their pictures changed with
either variant; a gadget that lays a text beside something else in a row
without the components meets it.

## What variant 3 would be

In the renderer's text element, `primitive/text.rs`: for a wrapping
text, shape each word through `window.text_system().shape_line` and set
the widest one, rounded up to a whole pixel (taffy rounds layout to whole
pixels), as the text's minimum width. A trial of it on 2026-11-27
changed none of the references but the story "text in a row".

## Effort, as estimated and not measured

About 30 lines. Every wrapping text shapes each of its words once to find
the widest; GPUI caches shaped lines between frames, so the cost falls
mostly on the first frame of a long text. A text may hold up to 128 000
characters (`MAX_BLOCK_CHARS`), a few thousand words. Nothing of this has been measured.

## Decisions

- Round 47, 2026-11-27: variant 2 (the minimum of nothing) now, and this
  todo for variant 3. The code effort and the layout time are to be
  measured and discussed before variant 3 is built.

## Open questions

- What does variant 3 cost in code, and what in layout time on the first
  frame of a long text and on later frames, measured on the real text
  system?
