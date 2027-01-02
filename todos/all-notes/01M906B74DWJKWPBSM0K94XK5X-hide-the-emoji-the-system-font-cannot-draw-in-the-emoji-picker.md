---
title: "Hide the emoji the system font cannot draw in the Emoji Picker"
kind: bug
component: gadget-host
origin: discussion
tags: [rendering, macos, capabilities, api-design, gpui-rewrite]
---
# Hide the emoji the system font cannot draw in the Emoji Picker

The Emoji Picker lists every emoji of its bundled emojibase data, including ones the system's emoji font does not have yet. Such a cell shows the font's "?" box. Found in the docs picture `gadget-emoji-picker` (rendered on macOS 27.0.1, 2026-12-04): the second cell of the second row is "cracking face" (Emoji 18, emojibase order 12), which Apple Color Emoji on that system lacks. It shows again for `:smile` (2026-12-14): hit 59 is "leftwards thumb sign" (U+1FAF9, Emoji 18).

## Decision

The host checks the system's emoji font, and the picker leaves out what the font cannot draw (decided 2026-12-14). Rejected: a fixed newest emoji version in the gadget, and shipping data no newer than the oldest supported macOS.

## Facts

- Apple Color Emoji on macOS 27.0.1 has no glyph for 9 of the 17 entries of Emoji 17 and 18 in the data (checked against the font's cmap, 2026-12-14): U+1FAEB, U+1FAF9, U+1FAFA, U+1FACC, U+1FADD, U+1F6D9, U+1FA8B, U+1FA8C, U+1FA8D. Noto Color Emoji on Linux draws them.
- The data carries an emoji version per entry (`gadgets/app-torchsnap-emoji-picker/src/emojibase/data.json`, field `version`). The newest entries: Emoji 15 (21), 15.1 (28), 16 (8), 17 (8), 18 (9).
- The gadget is a WASM component; it cannot ask the system's fonts. What it learns about the font comes from the host.
- The saluting face that looked cut off in the same picture is drawn correctly: that is how the Apple glyph looks. No work there.

## Suggested approach

On macOS CoreText says whether a font has glyphs for a string (`CTFontGetGlyphsForCharacters` for single code points; for a ZWJ sequence, whether a line lays it out as one glyph). A host call takes the gadget's emoji strings once per session and answers which ones the system draws; the picker drops the others from its catalogue. Windows needs the same check against its emoji font. Linux needs none, since the app draws emoji there from the font it ships, "Torchsnap Emoji" (ADR 0065), unless it prefers an installed font one day.

The shape of the call (a capability with its permission, or part of the gadget's environment) is settled with the implementation.
