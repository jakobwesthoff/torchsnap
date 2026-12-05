---
title: "Set the symbols in key caps in Inter so they look alike on every platform"
kind: improvement
component: ui
horizon: next
origin: review
tags: [rendering, gpui-rewrite]
---
# Set the symbols in key caps in Inter so they look alike on every platform

Key caps (`crates/torchsnap-ui/src/controls/key_cap.rs`) are set in Geist Mono (`MONO_FONT_FAMILY`). Geist Mono has no ⌘ (U+2318), ⌥ (U+2325) or ⌃ (U+2303), checked in the font's character table on 2026-12-01, so each platform draws them from its own fallback font (Linux: Noto Sans; the Mac: one of its system fonts). Found in the review of the macOS references on 2026-12-01: the caps differ between the platforms, about 3 px wider on Linux, enough to push the footer hints onto a third line in the `hint-bar-wrapped` story.

## Decided

Jakob, 2026-12-01 (asqr rounds 103 and 117, after comparison pictures, [⌘⇧R in Linux today, Linux with Inter and Mac today](_assets/01M8RTS7TAXABM4HAFQ8HBE3BZ-set-the-symbols-in-key-caps-in-inter-so-they-look-alike-on-every/cmd-shift-r-dark.png)): set every cap whose text is a symbol (not ASCII: ⌘ ⌥ ⌃ ⇧ ↵ ⌫ ⇥ and the arrows) in Inter, the app's own UI font, which has them all; letters, digits and names (`C`, `Esc`) stay in Geist Mono. His note: "inter sieht hier sogar hübscher aus finde ich". All symbols, not only the three missing ones, so a group like ⌘⇧R does not mix two fonts.

What the pictures showed, so nobody expects otherwise: Inter does not reproduce the Mac's look. Its ⌘ is larger and heavier, the caps do not get narrower (⌘ 22 pt in Inter, 20 pt on the Mac today), ⇧ gets 2 pt wider, ↵ and ⌫ larger. The gain is the same look everywhere.

## What to build

- The prototype's rule (`cap_font` in `key_cap.rs`: Inter for a cap with a non-ASCII text, Geist Mono otherwise) with a test per case; the prototype diff is [keycaps-prototype.diff](_assets/01M8RTS7TAXABM4HAFQ8HBE3BZ-set-the-symbols-in-key-caps-in-inter-so-they-look-alike-on-every/keycaps-prototype.diff) (against `c79732e5`).
- Update the Linux references with caps (launcher scenes with a hint bar, `shortcut-keys-*`, `key-cap-*`, `hint-bar-*`, shortcut recorder, welcome); macOS ones at the next Mac run. A CHANGELOG entry under Changed.
- The footer layout (todo `01M8FAHTW7…`) measures the hints' widths; build this first or together, so its widths are measured with the final font.
