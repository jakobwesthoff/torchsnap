---
title: "The welcome's last page asks for a shortcut that does not work"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, ux]
---
# The welcome's last page asks for a shortcut that does not work

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S2-7, at `542da996`). The last welcome page always says "Press <keys> now to open the launcher." from the stored combination, without checking that the shortcut works. A shortcut the system refused, or none at all, still gets that instruction.

## Problem

`crates/torchsnap-app/src/windows/welcome/mod.rs`, `done_page` (around lines 432-488), builds `ShortcutKeys::new(self.shortcut_caps(cx))` only and never reads `ShortcutsModel::problem` for the launcher shortcut. `shortcut_caps` (around lines 194-205) returns an empty list while no shortcut is stored, which renders "Press  now". Page 2 shows the problem sentence (`ShortcutSection::shown_problem`), but Next has no guard (`model.rs` `forward`). The finish rule that waits for the launcher shortcut can then never fire. Read in the code (2026-11-17).

## Impact

A first-run user whose default combination is taken (Spotlight or Raycast on Option+Space) clicks through, presses the key, Spotlight opens, and the welcome never finishes. The first screen the product shows looks broken; the only way on is the small "Open the launcher" button.

## Suggested fix

On the Done page, when the launcher shortcut has a problem or no keys, show the problem sentence and a way back ("Go back to choose another shortcut") instead of the instruction, and keep "Open the launcher".

## Test

Welcome test with a `FakeShortcuts` problem `Rejected` for the global shortcut: on the Done page the problem text shows and "Press" does not. With the key unset, no "Press  now".
## Decisions

- 2026-11-17, Jakob (asqr 01M7MW23TDSZK6C3JAMVJR3XS7): no skip link; the last page keeps its "Open the launcher" link, which the GPUI welcome already has, and the window cannot be closed before. The fix only stops promising a shortcut that does not work.

