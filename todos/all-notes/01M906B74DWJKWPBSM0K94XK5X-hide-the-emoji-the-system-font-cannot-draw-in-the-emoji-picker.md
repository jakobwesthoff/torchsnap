---
title: "Hide the emoji the system font cannot draw in the Emoji Picker"
kind: bug
component: gadgets
status: needs-discussion
origin: discussion
tags: [rendering, macos, capabilities, gpui-rewrite]
---
# Hide the emoji the system font cannot draw in the Emoji Picker

The Emoji Picker lists every emoji of its bundled emojibase data, including ones the system's emoji font does not have yet. Such a cell shows the font's "?" box. Found in the docs picture `gadget-emoji-picker` (rendered on macOS 27.0.1, 2026-12-04): the second cell of the second row is "cracking face" (Emoji 18, emojibase order 12), which Apple Color Emoji on that system lacks.

Jakob decided in asqr round 196 (2026-12-04) to fix this before the release, after a discussion of the approach once the current work is through. His question: can we find out at all whether the system has an emoji, or can we not know?

## Facts

- The data carries an emoji version per entry (`gadgets/emoji-picker/src/emojibase/data.json`, field `version`). The newest entries on 2026-12-04: Emoji 15 (21), 15.1 (28), 16 (8), 17 (8), 18 (9).
- The gadget is a WASM component; it cannot ask the system's fonts. Anything it learns about the font has to come from the host.
- The saluting face that looked cut off in the same picture is drawn correctly: that is how the Apple glyph looks (Jakob, round 196). No work there.

## Options to discuss

1. **The host probes the font per emoji.** On macOS CoreText can say whether a font has glyphs for a string (`CTFontGetGlyphsForCharacters` for single code points; for ZWJ sequences, whether a line lays the sequence out as one glyph). Exact, but the gadget would have to hand the host its strings, or the host would filter the gadget's grid, which crosses the line between host and gadget view.
2. **The host reports the newest emoji version the system draws**, and the gadget leaves out entries with a newer `version`. The host can find the version by probing one known code point per emoji version once at start (or from a table of OS releases). One small value through the host API (a capability or a field of the gadget's environment); coarse, as a system can lack single emoji of an older version.
3. **Ship data no newer than the oldest supported macOS draws** (macOS 12 since ADR 65, `packaging/macos/min-macos`). Simplest, but users of current systems lose the newest emoji.

Linux and Windows fonts differ again; whichever way is chosen needs a rule there too.
