---
title: "Show emoji and pick fonts on Windows"
kind: investigation
component: ui
horizon: someday
origin: discussion
tags: [windows, rendering]
---
# Show emoji and pick fonts on Windows

Inter and the mono face are embedded and registered by `crates/torchsnap-ui/src/assets.rs`, so text does not depend on system fonts. Emoji do: the emoji picker lists every emoji of its emojibase data, and the todo about hiding what the system font cannot draw says that "Linux and Windows fonts differ again; whichever way is chosen needs a rule there too". On Linux, GPUI draws no COLRv1 glyphs, which has its own todo; whether GPUI's Windows backend draws colour emoji is not known.

## Questions

- Does GPUI on Windows draw colour emoji, and from which font?
- Which rule keeps the picker from showing a missing-glyph box for an emoji the Windows font lacks?

## Revisit when

When Windows support starts.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
