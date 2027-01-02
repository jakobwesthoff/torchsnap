---
title: "Consider rendering HTML and rich-text clipboard entries in the detail"
kind: feature
component: gadgets
horizon: someday
origin: request
tags: [gpui-rewrite, ux]
---
# Consider rendering HTML and rich-text clipboard entries in the detail

The clipboard history view shows an entry that holds only HTML or RTF, with no plain text, as its markup in a code block in the detail pane. Releases up to 0.16 showed an empty pane. Decided 2026-11-21: the code display is accepted, and a real renderer for such entries is to be thought about later.

## Open question

What would render HTML or rich text in the detail pane: a converter to the gadget UI's markdown (headings, emphasis, links, lists, losing layout), a sandboxed web view (privacy and cost), or a native attributed-text view? Each needs a look at what clipboard HTML usually holds (copied web snippets, mail, office documents) and what the gadget model can draw safely.

## Revisit when

No trigger known; reconsider at the next sweep.
