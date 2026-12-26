---
title: "Make spin a field of the icon primitive instead of an animate only an icon may stand in"
kind: refactor
component: gadget-sdk
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, api-design]
---
# Make spin a field of the icon primitive instead of an animate only an icon may stand in

The `animate` primitive has three animations, and one of them, `spin`, is not an animation of its child in general: GPUI rotates only SVG, so a spin is allowed only directly around an `icon`, the host check refuses it anywhere else, and the renderer does not animate anything in `animate` for it but passes a flag down to the icon, which turns itself. A `spin` field on the icon says the same without the wrapper, the rule and the flag.

## Finding

- Wire: `Animation::{Pulse, Slide, Spin}` (`gadgets/ui-kit/src/tokens.rs`, `Animation` (around line 530)), with the comment "GPUI rotates only SVG, so only an icon may spin".
- Check: `gadgets/gadget-ui-host/src/primitive_check.rs:375-385` refuses a spin whose child is not an icon ("a spin turns only an icon"), as `MisplacedKind`.
- Renderer: `crates/torchsnap-ui/src/primitive/animate.rs` (around line 49) draws no element for a spin and sets `Context::spin` to the animation's id; `Context::spin` (`primitive/mod.rs:454-457`) is reset by every actionable (`actionable.rs:55`); `icon.rs:51-70` reads it and applies the rotation, for a Heroicon only. An emoji or a picture icon inside a spin stands still without a word.
- Layout: the spec needs a sentence for it in the sizing rules ("A `spin` and a tabgroup draw no element of their own"), and `sizing_of` (`primitive/mod.rs:695`) passes through a spin to the child's sizing.
- One user: the kit's `spinner` (`gadgets/ui-kit/src/components/feedback.rs:98`). Likewise `slide` has one user (`progress`, line 61) and `pulse` one (the placeholders, line 117).

## Why it is worth less than it costs

The wrapper form promises "animate turns its child" and then takes most of it back: only an icon, only directly, only a Heroicon. The promise costs a refusal rule with its test, a context flag threaded through every node, and a silent no-op for two of three icon kinds. Nobody builds a spin except through `spinner`.

## Proposal

`IconProps` gets `spin: bool` (default false, left out on the wire when false). `Animation::Spin`, the check's rule, `Context::spin` and the pass-through in `sizing_of` go. `icon.rs` reads its own prop. A spin on an emoji or a picture is refused by `IconProps::check` ("only a Heroicon spins"), so the no-op becomes an error with a path.

A further step to weigh, not part of this proposal: `pulse` and `slide` also have one component each and their own layout rules (a pulse takes over its child's sizing and waits 150 ms, a slide fills its parent and takes only the child's grid placement). If no author is expected to animate anything else, `placeholder` and `progress` could be what the wire names, and `animate` would go. That removes the two layout special cases from the spec but makes the wire less general; I would not do it without a look at what third-party views want.

What it loses: nothing that works today. An author who wrote `animate(spin, icon)` by hand writes `icon { spin: true }`.

## Effort and risk

Small in code. The gadget API is released (0.17.0, `gadgets/released-api/`), so this changes the tree of a released API: decide whether it needs a new minor version (`gadgets/released-api/README.md`, "Changing the gadget API"). Check `wire_tests.rs`, the spinner's pixels (unchanged), the spec's primitives table and https://docs.torchsnap.app/development/ui-kit/icons-and-images/.

## To assess

- Should the pressed colour of a spinning icon work (the `TODO` in `icon.rs:57-60`)? Independent of this, but the same file.
- Keep `animate` for pulse and slide, or name the two components on the wire?

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Leave `animate` for pulse and slide as the todo says. Do with 01M8MKKEHN, which needs the same decision about a spinning icon's pressed colour.
