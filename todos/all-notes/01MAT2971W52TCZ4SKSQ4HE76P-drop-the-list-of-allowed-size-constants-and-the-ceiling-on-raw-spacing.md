---
title: "Drop the list of allowed size constants and the ceiling on raw spacing"
kind: refactor
component: project
status: needs-discussion
origin: review
tags: [cleanup, simplification, testing]
---
# Drop the list of allowed size constants and the ceiling on raw spacing

From the cleanup review of 2026-12-26, found by one reviewer and checked in the code and in git. Two rules in `crates/torchsnap-architecture/tests/architecture/sizes.rs` record the present state and rarely change what anybody writes.

## Changes a decision

ADR 0033 (Build the UI in GPUI and split the host into crates with a fixed layering), last paragraph of "The ui crate".

- **What it says.** "`torchsnap-ui` and `torchsnap-app` keep no constant named for a radius, a height or a size that holds a number, except the listed ones, each with a reason. Their `px(<number>)` gaps, paddings and margins have a ceiling, `MAX_RAW_SPACING_SITES`, that may only go down."
- **What it wanted.** Sizes that come from one scale.
- **What it costs today.**
  - `ALLOWED_SIZE_CONSTANTS` started with 34 entries (`1a61aa5f7`) and has 41. 16 reasons read "which no control step states". Four entries came with the falling snow, for the height of drawn snow and the like. `PAGE_SIZE`, a count of rows, is listed too. A component with a height of its own always needs an entry, so the rule asks for a sentence and refuses nothing.
  - The ceiling is 117 and practically reached. The way around it is `Metrics::space(steps: f32)`, which is `px(steps * 4.0)` for any number: `space(2.75)` passes where `px(11.)` fails.
- **Why change it.** `Metrics` has a real scale for text sizes and corner radii. It has none for component heights and only a factor for spacing.
- **What would be lost.** New code may write `px(7.)` as a gap. The ceiling did fall once, from 135 to 117 (`d20c1a8ec`).
- **The amending ADR would say:**

  > Text sizes and corner radii come from `Metrics`. The architecture test refuses a raw number in `text_size` and `rounded`, and a constant named `*TEXT_SIZE` or `*RADIUS` that holds one. The height of a component is a constant of that component, with its reason in its own comment. Gaps and paddings are free; the screenshot tests show what a change to them does.

## Work

- Delete `MAX_RAW_SPACING_SITES`, `SPACING_METHODS`, `gaps_paddings_and_margins_in_ui_and_app_do_not_grow` and its planted test.
- Set `SIZE_NAMES` to `RADIUS` and `TEXT_SIZE`. Of the 41 entries, only `CORNER_RADIUS` of the window chrome remains. Adapt the planted tests.
- Where a deleted entry says more than the constant's own comment, such as "measured from a real window", move it there.
- `docs/development.md`, "The architecture rules", has a bullet on both rules.

About 250 lines go. No product code changes. The two rules that stand at zero, raw text sizes and raw radii, stay.

## To decide

1. Both go. I recommend it.
2. Only the list goes and the ceiling stays. It still stops nobody from writing `space(2.75)`.
3. Leave both.

Best argument against it: a failing test makes one think about whether a new number is needed. The entries of the last weeks show that the answer was always yes.

Effort: small.

## Relations

- Relates to: [Name the gap between the icon and the text of an item on a console record's field line](01M8VNX7V9T1J7K1PCTWZKJ02D-name-the-gap-between-the-icon-and-the-text-of-an-item-on-a-console.md), which came up because of the ceiling and lowers it when done
- Relates to: [Make the type-scale rule see text sizes from parameters and variables](01M8907WNWH012FPP5S6KT3AK0-make-the-type-scale-rule-see-text-sizes-from-parameters-and-variables.md), which strengthens a rule that stays
