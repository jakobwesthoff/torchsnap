---
title: "Drop the Primary and Destructive button kinds that Filled already spells"
kind: refactor
component: gadget-sdk
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, api-design]
---
# Drop the Primary and Destructive button kinds that Filled already spells

The kit's `ButtonKind` has five variants, and two of them are other spellings of a third: its own doc says "`Filled(Accent)` looks as `Primary`, `Filled(Danger)` as `Destructive`". The naming refactor (finding 3 of the naming survey) merges the host's `ButtonVariant` into this enum and so keeps the double spelling; this todo is the part it does not cover.

## Finding

`gadgets/ui-kit/src/components/controls.rs`:

- `ButtonKind::{Primary, Destructive, Quiet, Outline, Filled(Scale)}` (lines 22 to 38).
- `button` maps `Primary` to `filled(Scale::Accent)`, `Destructive` to `filled(Scale::Danger)` and `Filled(scale)` to `filled(scale)` (three arms calling one closure).
- The dialog uses `Filled(tone)` for its confirm button so the button follows the dialog's tone.

## Why it is worth less than it costs

Two names for one look mean an author picks between `Primary` and `Filled(Accent)` without a difference, tests compare kinds that draw the same and are unequal, and the host twin's `Destructive` (the naming survey's "third spelling of destructive") gets a fourth.

## Proposal

Either keep the names and drop the general form (`Primary`, `Destructive`, `Quiet`, `Outline`, and the dialog maps its tone to one of them, losing warning, success and info buttons), or keep the general form and drop the names: `Filled(Scale)`, `Quiet`, `Outline`, with `Button::primary(..)` and `Button::destructive(..)` as constructors that set `Filled(Accent)` and `Filled(Danger)`. I prefer the second: the dialog needs the scale, and the constructors keep the readable call.

What it loses: `ButtonKind::Primary` as a value an author can match on.

## Effort and risk

Small. Do it with the naming refactor's merge of `ButtonVariant`, so the 62 host lines change once.

## To assess

- Does the host need "primary" as a meaning apart from its colour (the default button of a window, which Return presses)? Then that is a flag of the button, not a kind of fill.

Found by Fable in the review of 2026-11-29 (rendering).

## Decision

Jakob, 2026-11-29 night: done with step N1c of the naming plan
(logbook `design/naming-refactor/plan.md`), as an obvious case of the
renaming and doubled names that plan handles.

## Lead's pre-assessment (2026-11-30)

- Verdict: planned. Folded into naming plan step N1c (Decision on the todo). Not counted again here.
