---
title: "Wrap the mascot info text over several lines and cover the search row"
kind: bug
component: ui
origin: request
tags: [gpui-rewrite]
---
# Wrap the mascot info text over several lines and cover the search row

Found by Jakob on 2026-11-16 in the GPUI build: the mascot info overlay (a double click on the launcher mascot shows the variant's alt text for three seconds) no longer wraps a long text over several lines, and the search input still shows below it. In the Tauri build the text wrapped and the overlay covered the search row.

## Problem

`crates/torchsnap-app/src/shared/launcher_parts/mascot_info_overlay.rs` draws the overlay inside the launcher card. Reported from use, not yet traced in the code: the text stays on one line, and the overlay does not take the room of the search row.

## Suggested fix

Compare with the Tauri overlay (main checkout, the launcher mascot overlay component in `src/`) for size, padding and what it covers; let the text wrap within the card's width and cover the search row while the overlay shows; a screenshot test for a long alt text.
