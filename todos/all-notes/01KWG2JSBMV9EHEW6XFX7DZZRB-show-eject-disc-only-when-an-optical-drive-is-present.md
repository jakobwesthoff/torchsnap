---
title: "Show Eject Disc only when an optical drive is present"
kind: improvement
component: gadgets
impact: low
tags: [macos]
---

# Show Eject Disc only when an optical drive is present

The Eject Disc command is always listed, although whether the Mac has an
optical drive is checkable once. Modern Macs have not shipped an optical
drive since about 2012, so for most users the entry is permanent noise,
and running it calls `drutil eject` against nothing.

## Problem

`PlatformSystemActions::offered` in
`crates/torchsnap-app/src/adapters/system.rs` lists Eject Disc whenever
the platform's `Features::disc_drive` is set, and macOS sets it always
(`crates/torchsnap-platform/src/lib.rs`). The flag says whether the
system can drive an optical drive, not whether one is there. "eject" and
"disk" are common search fragments, so the entry shows up for nearly
every user, and running it calls `drutil eject` against nothing.

The System Commands gadget reads the list once when it starts
(`gadgets/app-torchsnap-system-commands/src/lib.rs`), so a check there
costs no keystroke.

## Suggested fix

Ask for the drive when the list is built: a method on the `DiscDrive`
service of `torchsnap-platform` that says whether a drive is there, on
macOS through `drutil status` or an IOKit lookup
(`crates/torchsnap-platform/src/macos/disc_drive.rs`), and
`offered` adds `EjectDisc` only then. An external USB drive plugged in
later is then missed until the next start. Decide whether that is
acceptable or the list is read again now and then.

Test it with the fake `DiscDrive`: without a drive `offered` leaves
Eject Disc out, with one it lists it.
