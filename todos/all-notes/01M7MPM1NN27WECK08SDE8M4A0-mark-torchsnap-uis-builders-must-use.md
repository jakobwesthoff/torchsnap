---
title: "Mark torchsnap-ui's builders must_use"
kind: chore
component: ui
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, api-design]
---
# Mark torchsnap-ui's builders must_use

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S1-4, at `542da996`). No by-value builder in torchsnap-ui carries `#[must_use]`, and the crate does not enable `clippy::return_self_not_must_use`, so a dropped builder result compiles silently. No discarded builder exists today; this is a guard.

## Scope

`rg must_use crates/torchsnap-ui/src` finds one hit, an allow in `released.rs` (around line 27), across about 79 public types with `mut self -> Self` builders, for example `Accessible::valued/described/in_set/modal/hidden` (`a11y.rs`, around lines 63-100), `Button::disabled/variant` (`button.rs`, around lines 124-135), `Slider::step/format`. `Accessible` is a plain struct, not an element, so `a.hidden();` as a statement loses a screen-reader setting with no warning.

## Done when

`return_self_not_must_use = "warn"` (a pedantic lint, so named explicitly) is in the ui crate's clippy lints, every builder it reports carries `#[must_use]` (Accessible first), and `just lint` is green.
