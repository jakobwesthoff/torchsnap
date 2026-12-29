---
title: "Show Eject Disc on macOS only when an optical drive is present"
kind: improvement
component: gadgets
impact: low
tags: [macos]
---

# Show Eject Disc on macOS only when an optical drive is present

On macOS the Eject Disc command is always listed, although whether the Mac has an
optical drive is checkable once. Modern Macs have not shipped an optical
drive since about 2012, so for most users the entry is permanent noise,
and running it calls `drutil eject` against nothing.

## Problem

`PlatformSystemActions::offered` in
`crates/torchsnap-app/src/adapters/system.rs` lists Eject Disc whenever
the platform's `Features::disc_drive` is set, and macOS sets it always
(`crates/torchsnap-platform/src/lib.rs`). On Linux the flag is set only
when a drive is there at the start
(`crates/torchsnap-platform/src/linux/system_actions/mod.rs`). "eject" and
"disk" are common search fragments, so the entry shows up for nearly
every user, and running it calls `drutil eject` against nothing.

The System Commands gadget reads the list once when it starts
(`gadgets/app-torchsnap-system-commands/src/lib.rs`), so a check there
costs no keystroke.

## Suggested fix

Look for the drive once when the macOS platform is built, as Linux does,
through `drutil status` or an IOKit lookup
(`crates/torchsnap-platform/src/macos/disc_drive.rs`), and set
`Features::disc_drive` from the answer. `offered` needs no change. An
external USB drive plugged in later is missed until the next start, also
as on Linux.

Test the reading of the lookup's answer with and without a drive.
