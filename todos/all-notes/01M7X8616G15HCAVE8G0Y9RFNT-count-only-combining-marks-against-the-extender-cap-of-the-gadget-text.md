---
title: "Count only combining marks against the extender cap of the gadget text cleaning"
kind: bug
component: gadget-sdk
origin: review
tags: [gpui-rewrite, rewrite-review]
---
# Count only combining marks against the extender cap of the gadget text cleaning

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (finding F5, step U1). The text cleaning of the gadget UI model crate cuts every grapheme cluster to 9 code points, which breaks valid emoji ZWJ sequences.

## Problem

`gadgets/gadget-ui/src/text.rs`: `MAX_EXTENDERS = 8` (line 10), and `limit_extenders` (around 98-106) keeps the first code point of each grapheme cluster and at most 8 more. "Kiss: person, person, light skin tone, dark skin tone" (U+1F9D1 U+1F3FB U+200D U+2764 U+FE0F U+200D U+1F48B U+200D U+1F9D1 U+1F3FF) is one cluster of 10 code points, so cleaning drops U+1F3FF and the second person loses the skin tone. The rule follows design 9.3 literally ("at most 8 extending code points per grapheme"; `plans/gadget-ui2/architecture.md` in the rewrite logbook), whose aim is zalgo text. Read in the code, 2026-11-20.

Today the only caller is the prefix check (`crates/torchsnap-core/src/wasm/manifest/prefix_rules.rs` around 74), where the cut shows as `ChangedByCleaning`.

## Impact

Once U3 cleans row titles, the emoji picker would show and copy a different emoji than the one the user picked.

## Suggested fix

Only combining marks (General_Category Mn and Me) count against the cap of 8. ZWJ, VS15 and VS16, the emoji modifiers U+1F3FB to U+1F3FF, tag characters and the pictographs a ZWJ joins pass. The wording of design 9.3 goes onto the rewrite lead's list of architecture corrections.

## Test

In `text.rs`: the two-skin-tone kiss survives cleaning unchanged (red today); a letter with 20 combining accents is still cut to 8; a ZWJ chain carrying 20 combining marks is still cut.
