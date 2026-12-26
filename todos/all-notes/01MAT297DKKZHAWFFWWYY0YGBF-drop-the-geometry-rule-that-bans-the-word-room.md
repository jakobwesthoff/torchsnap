---
title: "Drop the geometry rule that bans the word room"
kind: refactor
component: project
status: needs-discussion
impact: low
origin: review
tags: [cleanup, simplification, testing]
---
# Drop the geometry rule that bans the word room

From the cleanup review of 2026-12-26, found by one reviewer and read in the code. Rule G2 in `crates/torchsnap-architecture/tests/architecture/geometry.rs` refuses every identifier with the word `room` in four source directories.

## Changes a decision

ADR 0049 (Let the layout engine size everything drawn inside the window).

- **What it says.** "G2: no identifier that names a `room`."
- **What it wanted.** To keep one bug from coming back: the launcher computed a height, handed it down as a "room", and the clipboard detail lost its last rows.
- **What it costs today.** Three of the ten entries in `ALLOWED` belong to G2, and none is such a case. One is "not geometry: the room a log stack has for another file" (`file_log.rs`), one a design token (`BOTTOM_ROOM` in `sidebar.rs`), one the placement of a popover, which the ADR allows.
- **Why change it.** The rule matches a name. The same mistake under the name `available` passes.
- **What would be lost.** G3 to G5 do not see a height that is only passed on as a parameter. If somebody again calls it `room`, no test says so. The screenshot tests of the views remain.
- **The amending ADR would say:** "Rule G2 is dropped. It matched a name. G3, G4 and G5 look at the arithmetic and at measured values written back, and stay. The allowlist's group of names that only look like geometry goes with it."

## Work

Remove `names_a_room`, `scan_tokens` and `visit_ident`, which only G2 uses, the three entries and the planted `g2_` tests. `visit_macro` still has to read macro bodies as expressions for G3 to G5. `an_entry_covers_by_rule_file_and_function_or_name` uses G2 as its example and needs another rule. About 70 lines.

## To decide

Drop it or keep it. I recommend dropping it. It is a small gain, so do it together with another change of the architecture test.

Effort: small.
