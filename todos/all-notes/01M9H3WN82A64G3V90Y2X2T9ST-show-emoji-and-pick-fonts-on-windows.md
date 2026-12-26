---
title: "Show emoji and pick fonts on Windows"
kind: investigation
component: ui
horizon: someday
origin: discussion
tags: [windows, rendering]
---
# Show emoji and pick fonts on Windows

Inter and the mono face are embedded and registered by `crates/torchsnap-ui/src/assets.rs`, so text does not depend on system fonts. Emoji do on macOS. On Linux the app ships its own bitmap font, "Torchsnap Emoji", because GPUI draws no COLRv1 glyphs (ADR 0065). The emoji picker lists every emoji of its emojibase data, and the todo about hiding what the system font cannot draw covers Windows too. Whether GPUI's Windows backend draws colour emoji is not known.

## Questions

- Does GPUI on Windows draw colour emoji, and from which font?
- Does Windows use the emoji font the app ships for Linux?
- Which rule keeps the picker from showing a missing-glyph box for an emoji the Windows font lacks?

## Revisit when

When Windows support starts.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
