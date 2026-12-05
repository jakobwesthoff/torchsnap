---
title: "Refuse a gadget whose settings stats or action items lack the export they call"
kind: bug
component: gadget-host
origin: review
tags: [gpui-rewrite, rewrite-review, api-design]
---
# Refuse a gadget whose settings stats or action items lack the export they call

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (finding F2, steps U1 and R2). The enable refuses a gadget whose manifest declares a feature its component does not export, but the check skips the settings page's `stats` and `action` items.

## Problem

`crates/torchsnap-core/src/wasm/runtime/exports.rs`, `GadgetExports::check_manifest` (around lines 137-148), refuses `[[tasks]]` without `tasks`, `[shortcuts]` without `shortcuts` and prefixes without `search`. R2 routes settings `stats` and `action` items through `handle-message` (SDK `adapter.rs` around 147-155, `STATS_CALL` and `ACTION_CALL`), and `WasmGadgetInstance::handle_message` (`runtime/instance.rs` around 431) fails every such call with `missing_export("messaging")`. Read in the code, 2026-11-20.

## Impact

A gadget built on the raw WIT (the SDK's `define_gadget!` always exports every interface) that declares a stats block or an action button but no `messaging` export enables, and its Settings page then shows "the gadget does not export torchsnap:gadget/messaging@0.4.0" on every open and every press. That is the "fails on every use" the doc comment of `check_manifest` gives as the reason for its three checks.

## Suggested fix

`check_manifest` refuses when `manifest.settings_page` holds an `Item::Stats` or `Item::Action` and the export their route needs is absent, with the context "the manifest declares settings page stats or action items". Extend the changelog sentence that names tasks, shortcuts and prefixes (`CHANGELOG.md` around 256-258).

R3 (merged after the reviewed range) moved stats and actions to `gadget-events`: check which export the route needs in the current code and name that one.

## Test

A bridge test beside those of `7b702843`: a lifecycle-only fixture whose manifest has a stats item fails to enable, naming the missing export (red today: it enables).
