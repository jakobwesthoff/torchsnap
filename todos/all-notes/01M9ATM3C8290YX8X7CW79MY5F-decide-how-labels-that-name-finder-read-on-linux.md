---
title: "Decide how labels that name Finder read on Linux"
kind: investigation
component: ui
status: needs-discussion
origin: request
tags: [linux, ux]
---
# Decide how labels that name Finder read on Linux

Several labels the user sees name Finder, the macOS file manager. On Linux there is no Finder, so these labels would be wrong there. Jakob asked on 2026-12-08 (asqr round 235, while the docs of the App Launcher were corrected from "Reveal in file manager" to "Reveal in Finder") to decide whether Linux should read the same or each platform gets its own texts.

## Decisions

- 2026-12-10, Jakob: the first Linux release keeps the macOS wording (Dock, menu bar, Finder and the like). The platform texts come later, done properly, possibly together with localisation; how is to be discussed.

## Where Finder is named (2026-12-08)

- `crates/torchsnap-app/src/shared/launcher_parts/slots.rs`, `action_label`: the default label of the `Reveal` action slot is "Reveal in Finder", for every gadget that uses the slot without a label of its own.
- `crates/torchsnap-builtin-gadgets/src/app_launcher.rs`, `app_actions`: the App Launcher's secondary action "Reveal in Finder".
- `crates/torchsnap-app/src/windows/settings/pages/developer.rs`: the Developer page's button "Show in Finder" next to the log file's path.
- The docs say "Finder" in those places too (torchsnap-docs, for example `start/gadgets/app-launcher.mdx`).

`utilities.rs` in the system commands also names Finder, but only in the AppleScript that empties the Trash, which is macOS code.

## Options

- One label for all platforms that names no program, such as "Show in File Manager" or "Show in Folder".
- A label per platform: "Reveal in Finder" on macOS, a neutral or desktop-specific name on Linux (the file manager differs between desktops).

## Open questions

- Which wording Linux gets, and whether macOS keeps "Finder".
- Whether gadget authors who set their own label should get a platform-dependent default, or a way to name the file manager.

The other macOS-only texts (menu bar, Dock, the update window) are the todo "Show the macOS-only wording per platform", which waits for this decision.

## Relations

- Relates to: [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md)
