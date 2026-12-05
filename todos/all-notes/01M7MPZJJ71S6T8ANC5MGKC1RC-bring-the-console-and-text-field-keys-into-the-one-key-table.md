---
title: "Bring the console and text-field keys into the one key table"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, ux]
---
# Bring the console and text-field keys into the one key table

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O1-9, at `542da996`). ADR 0075 says `keymap.rs` installs every binding from one table and its tests check that every binding parses, has no conflict and has a handler. The console's keys are not in the table, and the text-field keys are bound three times outside it, so the conflict and handler tests cannot see them.

## Problem

`crates/torchsnap-app/src/keymap.rs`, `all_bindings()` (around lines 34-46), lists app, launcher, settings, welcome, update and modal; no console. `ConsoleWindow`'s init calls its own `cx.bind_keys(text_field::bindings()); cx.bind_keys(bindings());` (`windows/console/mod.rs`, around 121-132), in the start step "windows", before the keymap step (`start.rs`, around 162-199), against the table's own rule that window keys come after the global ones. Settings binds `text_field::bindings()` in its init (`windows/settings/mod.rs`, around 76), and the launcher's table entry includes them again (`launcher/actions.rs`, around 84). `every_app_binding_has_a_handler` iterates `app_bindings()` only (around 122-135). The likely reason for the side doors: `text_field::bindings()` appears in two windows and would trip the duplicate test, a table-design gap. Read in the code (2026-11-17).

## Impact

A console key that collides with a launcher, settings or app key in an overlapping context goes unnoticed; the console's 11 commands (`console/keys.rs`, around 36-66) are exactly the keys users ask about.

## Suggested fix

Add `windows::console::bindings()` to `all_bindings()`; install `text_field::bindings()` once as a component entry like `overlay::modal::bindings()`; drop the separate `bind_keys` calls in the console and settings init. Extend the handler test to every binding with a global action, and add a test that each window's context actions are registered on its root, or restate ADR 0075 to what the tests check.

## Test

`no_two_bindings_share_a_keystroke_and_context` then covers the console. A test that `all_bindings()` contains every action type of the console's commands fails today.

## Relations

- Relates to: [Rework the GPUI developer console's layout and keys](01M7JC04HEW5G7ZAZSX0EDRFJH-rework-the-gpui-developer-consoles-layout-and-keys.md), the same keys
