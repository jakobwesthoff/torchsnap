---
title: "Add system commands on Linux"
kind: feature
component: gadgets
status: needs-discussion
origin: implementation
tags: [linux]
---
# Add system commands on Linux

The System Commands gadget (`gadgets/app-torchsnap-system-commands`) offers lock, sleep, restart, shut down, log out, the dark mode toggle, empty trash, the screen saver and eject disc on macOS. On Linux it lists none: `linux::build` in `crates/torchsnap-platform/src/linux/mod.rs` keeps the `Unsupported` services `UserSession`, `DarkMode`, `Trash`, `ScreenSaver` and `DiscDrive` and leaves their `Features` flags off, and the gadget lists only what the host's `system-actions` interface says is available. Found on 2026-10-24 while analysing the warnings of the Linux build.

`docs/research/system-commands.md` says which ways GNOME, KDE Plasma and XFCE offer for each command, what was tried, and how the implementation is meant to be split (section 5).

## Proposal

Linux implementations of those services in `crates/torchsnap-platform/src/linux/`, each building its command in a function its tests read and running it through `unix::system_tool::run`, as the macOS ones in `crates/torchsnap-platform/src/macos/` do. `linux::build` wires them and turns their flags on. `UserSession` has one flag per command (`lock_screen`, `sleep`, `restart`, `shut_down`, `log_out`), so a desktop can offer some of them.

The same commit removes what waits for it: the `cfg_attr(not(...), expect(dead_code, ..))` on `run` and on `program_and_arguments` in `crates/torchsnap-platform/src/unix/system_tool.rs`, with the TODO that cites this todo.

## Open questions

- Which commands Linux gets, and in which desktop order. GNOME comes first (decided 2026-12-10); KDE Plasma and XFCE use other session commands and follow in step 2.
- logind can refuse single actions at run time (`CanSuspend`, for example in a VM), which a flag set once in `linux::build` does not show.
- Restart, shut down, log out and empty trash ask first like on macOS: the gadget marks them destructive whatever the system, and the launcher then asks before running them while "Confirm destructive actions" is on.
