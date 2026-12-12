---
title: "Add system commands on Linux"
kind: feature
component: gadgets
status: needs-discussion
origin: implementation
tags: [linux]
---
# Add system commands on Linux

The system-commands gadget offers lock, sleep, restart, shut down, log out, the dark mode toggle, empty trash, the screen saver and eject disc on macOS. On Linux it lists none: `linux::build` in `crates/torchsnap-platform/src/linux/mod.rs` keeps the `Unsupported` services `UserSession`, `DarkMode`, `Trash`, `ScreenSaver` and `DiscDrive` and the `Features` flags `user_session`, `dark_mode`, `trash`, `screen_saver` and `disc_drive` off, and the app's `PlatformSystemActions` (`crates/torchsnap-app/src/adapters/system.rs`) offers the gadget an action only where its flag is on. Found on 2026-10-24 while analysing the warnings of the Linux build.

## Proposal

Linux implementations of those services in `crates/torchsnap-platform/src/linux/`, each building its command in a function its tests read and running it through `unix::system_tool::run`, as the macOS ones in `crates/torchsnap-platform/src/macos/` do. `linux::build` wires them and turns their flags on. Candidates, not checked on the testbed: lock (`loginctl lock-session`), suspend, restart and shut down (`systemctl suspend|reboot|poweroff`), log out (desktop-specific, for example `gnome-session-quit --logout`), dark mode (`gsettings get|set org.gnome.desktop.interface color-scheme`, with `toggle` from the trait's default, which reads and writes the setting).

The same commit removes what waits for it:

- the `cfg_attr(not(...), expect(dead_code, ..))` on `run` and on `program_and_arguments` in `crates/torchsnap-platform/src/unix/system_tool.rs`, with the TODO that cites this todo;
- the TODO in `crates/torchsnap-builtin-gadgets/src/system_commands/mod.rs` that cites this todo: the subtitles say "this Mac" and need a wording for every system.

## Open questions

- Which commands Linux gets, and in which desktop order. GNOME comes first (decided 2026-12-10); KDE Plasma and XFCE use other session commands and follow in step 2.
- Whether one `Features` flag per service is enough. logind can refuse single actions at run time (`CanSuspend`, for example in a VM), which a flag set once in `linux::build` does not show. One flag per service was decided on 2026-12-12; finer flags only when this comes up.
- Restart, shut down, log out and empty trash ask first like on macOS: the gadget marks them destructive whatever the system, and the launcher then asks before running them while "Confirm destructive actions" is on.
