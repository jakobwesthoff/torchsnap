---
title: "Correct stale comments and `Plugin` names in the gadgets"
kind: chore
component: gadgets
impact: low
origin: review
tags: [cleanup]
---
# Correct stale comments and `Plugin` names in the gadgets

A list of small leftovers from the cleanup review of 2026-12-26. Read in the code. No behaviour changes.

## Scope

- `gadgets/app-torchsnap-awake/src/backend/amphetamine.rs`, `ACTION_TIMEOUT`: the comment calls 60 seconds the host's hard limit for a command. The limit is 30 minutes (`host.wit`, `gadget-sdk/src/command.rs`).
- `gadgets/app-torchsnap-hello-world/src/lib.rs`, `query`: checks for a matched prefix, though the gadget declares none and `!` belongs to its view. Remove the check and the assertion on it in the tests.
- `gadgets/app-torchsnap-calculator/src/lib.rs`: the head says "(WASM port)".
- `gadgets/app-torchsnap-bangs/src/lib.rs`: comments compare with "the native gadget" and "the former React panel", and a test is named `the_settings_stats_rows_read_as_the_react_panel_did`.
- `crates/torchsnap-builtin-gadgets/src/app_launcher.rs`: the doc comment of `REFRESH_INTERVAL_SECS` stands above `ID`.
- `crates/torchsnap-builtin-gadgets/src/system_preferences.rs`: the doc comment of `RESCAN_ACTION` stands above `ID`.
- The same two files and `clipboard/mod.rs`: "How Settings presents this gadget" stands above `gadget_id` and belongs to `metadata`.
- The types `ZeroTierPlugin`, `OpenUrlPlugin`, `EmojiPickerPlugin`, `CalculatorPlugin` and `BangsPlugin` become `ZeroTierGadget` and so on (ADR 0023).

Leave the fixtures under `crates/torchsnap-gadget-runtime/tests/fixtures/`. Thirteen of them have `Plugin` types, but renaming them means rebuilding committed WASM files for nothing.

## Done when

`rg 'Plugin' gadgets/app-*/src` finds nothing, and each comment above stands at the item it describes and is true.

Effort: small.
