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

`EjectDisc::is_available` returns `true` unconditionally
(`crates/torchsnap-builtin-gadgets/src/system_commands/macos_commands/utilities.rs`;
still so at base `93d8336a` on 2026-11-20). Modern Macs have not shipped an optical
drive since about 2012; for virtually all users this entry is
permanent noise in the result list ("eject", "disk" are common
search fragments) and executing it runs `drutil eject` against
nothing.

The `SystemCommand` trait explicitly designed `is_available` for
this: "Whether this command should appear in the launcher right
now. Called on every search keystroke: implementations should be
cheap (no I/O, or cached I/O)" (the `SystemCommand` trait in
`crates/torchsnap-builtin-gadgets/src/system_commands/mod.rs`; `entries`
filters by it).

## Suggested fix

Detect optical-drive presence once at construction (e.g.
`drutil status` exit/output, or IOKit lookup) and cache the bool;
return it from `is_available`. Per the trait doc the check must
not run per keystroke. An external USB drive plugged in later is
then missed until the next start; decide whether that is acceptable
or the cached value is refreshed on a slow interval.

Test the decision with the probe behind a function the test can
replace: no drive hides the entry from `entries`, a drive shows it.
