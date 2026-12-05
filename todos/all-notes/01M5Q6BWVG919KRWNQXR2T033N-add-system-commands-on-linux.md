---
title: "Add system commands on Linux"
kind: feature
component: gadgets
status: needs-discussion
origin: implementation
tags: [linux]
---
# Add system commands on Linux

The system-commands gadget offers lock, sleep, restart, shut down, log out and further commands on macOS. On Linux it registers with no commands: the non-macOS `system_commands()` factory in `crates/torchsnap-builtin-gadgets/src/system_commands/mod.rs` returns `vec![]`. Its shared helper `run_on_enter` therefore has no caller in the Linux build; a `cfg_attr(..., expect(dead_code))` with a TODO on it keeps the Linux lint clean until then. The first Linux command that calls the helper makes that expectation fail the Linux lint, and the attribute and its TODO are removed in that commit. Found on 2026-10-24 while analysing the warnings of the Linux build.

## Proposal

A `linux_commands` module next to `macos_commands`, selected by `system_commands()`, built from the shared `SystemCommand` trait and `run_on_enter`. Candidates, not checked on the testbed: lock (`loginctl lock-session`), suspend, restart and shut down (`systemctl suspend|reboot|poweroff`), log out (desktop-specific, for example `gnome-session-quit --logout`).

## Open questions

- Which commands Linux gets, and in which desktop order (GNOME first).
- Restart, shut down and log out ask first like their macOS twins: `run_on_enter(..).destructive(Slot::Primary)` marks the action, and the launcher then asks before running it while "Confirm destructive actions" is on.

## Where it stands

Still as described on base `93d8336a` (2026-11-20): `system_commands()` for `not(target_os = "macos")` in `crates/torchsnap-builtin-gadgets/src/system_commands/mod.rs` returns no commands, and `run_on_enter` carries the `cfg_attr(not(any(target_os = "macos", test)), expect(dead_code, ..))` with its TODO citing this todo. The GPUI app does not build on Linux yet, so the commands can only be tried once it does.

## Relations

- Depends on: [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md)
