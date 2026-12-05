---
title: "Give the slider PageUp and PageDown and align Disclosure's toggle handler"
kind: improvement
component: ui
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, accessibility, api-design]
---
# Give the slider PageUp and PageDown and align Disclosure's toggle handler

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding S1-3, at `542da996`). Two small gaps in torchsnap-ui's controls.

## Goal

- `crates/torchsnap-ui/src/controls/slider.rs`, `key_target` (around lines 80-100), handles Home, End and the arrows only. The ARIA slider pattern also lists PageUp and PageDown for a coarse step; keyboard users on a 0 to 100 slider have none.
- `controls/disclosure.rs` `on_toggle` (around line 58) takes `Fn(bool, ..)`, while `on_change` of Switch (`switch.rs` around line 125), Checkbox, FilterPill and Slider take a reference (`&bool`, `&f64`). Cheapest to align before a second consumer of the crate exists.

## Proposal

PageUp and PageDown move a tenth of the range, or ten steps on a grid. `on_toggle` takes `&bool`.

## Test

New rows in the `key_target` table test; the existing disclosure tests adapt.
