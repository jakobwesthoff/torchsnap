---
title: "Decide whether the Commands gadget moves into the app so that `HostEffect` and three window calls leave the gadget host"
kind: refactor
component: gadgets
status: needs-discussion
origin: review
tags: [cleanup, simplification, api-design]
---
# Decide whether the Commands gadget moves into the app so that `HostEffect` and three window calls leave the gadget host

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code at `24206be76`, not tried. The four rows "Quit Torchsnap", "Settings", "Check for Updates" and "Developer Tools" leave the app as a search row, cross three crates and come back as four methods of the app's own service trait. A type and a function in the host exist for this one gadget.

## What is there now

"Quit Torchsnap" in the result list takes this way: the launcher calls `LauncherPort::execute`; the host hands the command to `BuiltInCommandsGadget` (`crates/torchsnap-builtin-gadgets/src/commands.rs`, 117 lines); the gadget answers `NativeOutcome::quit()`; the host turns that into `HostEffect::Quit` (`apply_host_effect` in `crates/torchsnap-gadget-host/src/lib.rs`, two call sites) and calls `HostServices::quit`; the app's adapter (`crates/torchsnap-app/src/adapters/host_services.rs`) posts `app_state::quit` to the main thread.

What exists for it:

- `HostEffect`, the `host` field of `NativeOutcome` and its four constructors (`crates/torchsnap-gadget-services/src/host_api/commands/types.rs`). Only `commands.rs` builds one.
- `apply_host_effect` in the host.
- `HostServices::{quit, show_devtools, check_for_updates}` and the `None` case of `show_settings(Option<&GadgetId>)`, with bodies in the app, the headless example and the test double.

The app already has these commands as GPUI actions (`crates/torchsnap-app/src/actions.rs`: `Quit`, `CheckForUpdates`, and so on), and the tray and the Dock have tables of their own for them.

## Changes a decision

No ADR decides where the gadget lives, but two describe today's path and need a new sentence if it moves: ADR 0025 ("`Command::CheckForUpdates` of the built-in commands gadget ... returns `HostEffect::CheckForUpdates`, which the host hands to `HostServices::check_for_updates`") and ADR 0037 ("a host effect that asks for the console is ignored"). The amending ADR would say: "The app registers its own commands as a gadget of its own (`adapters/commands.rs`). Its actions post the app's GPUI actions to the main thread and answer with `Dismiss`. The gadget host has no host effect and `HostServices` no call for quit, the console or the update check." What ADR 0025 and 0037 promise the user (the row, its texts, the console row only while the console is on) does not change.

## To decide

Option 1, move it into the app. A `Gadget` in `crates/torchsnap-app/src/adapters/commands.rs` whose `execute` posts the GPUI action (`main_thread.post(|cx| cx.dispatch_action(&actions::Quit))`) and answers with a plain `Dismiss` effect. `adapters/core.rs` registers it with `GadgetHost::register_with_caps`, which is public, beside the call to `register_builtin_gadgets`. `HostEffect`, `NativeOutcome::host`, `apply_host_effect` and the three `HostServices` methods go; `show_settings` takes a `&GadgetId`. Price: about 120 lines go across four crates and 117 move; the app implements the `Gadget` trait, which no app code does today; the reserved name `commands::LABEL` ("Commands") must stay in a crate the loader can name, since `gadget_loader.rs` reserves it against WASM gadgets; the row order may depend on the registration order (the catalog order tests hold that); the headless example loses the four rows.

Option 2, leave it. Every row of the launcher is answered inside the host, which is a simple rule, and the headless example gets the commands for free. Price: the host keeps knowing that Torchsnap has a Developer Tools window and an update check, and `HostServices` keeps three calls that only this gadget causes.

Option 3, wait for the investigation of the native gadgets. It already asks whether the app's own command table should be a gadget at all, and says this one "may stay native by nature". If the answer is "not a gadget", the rows come from the app's action table and options 1 and 2 are both moot.

Recommendation: option 3 as the order, option 1 as the default answer inside it. The move is cheap once decided and removes a round trip that has to be explained to every reader of the host, but deciding it before the investigation risks doing it twice. If the tray todo lands first, the gadget's entries should take their titles from the same table.

Effort: medium.

## Relations

- Relates to: [Work out what each native gadget needs to become a WASM gadget](01M8PK5RVBMFC425XYDTZQZ6ZV-work-out-what-each-native-gadget-needs-to-become-a-wasm-gadget.md), which asks the wider question about this gadget
- Relates to: [Let the tray run the app's actions instead of a second command table with its own handlers](01M8MKNRW4GWEC18C5AH2K1B0Y-let-the-tray-run-the-apps-actions-instead-of-a-second-command-table.md), the same commands in two more tables
- Relates to: [Hand the gadget host its directories as a value and its services once](01MAT28Z89YB98N4T3K72SY6XN-hand-the-gadget-host-its-directories-as-a-value-and-its-services-once.md), which shrinks the same trait
