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
(`utilities.rs:104-106`). Modern Macs have not shipped an optical
drive since about 2012; for virtually all users this entry is
permanent noise in the result list ("eject", "disk" are common
search fragments) and executing it runs `drutil eject` against
nothing.

The `SystemCommand` trait explicitly designed `is_available` for
this: "Whether this command should appear in the launcher right
now. Called on every search keystroke: implementations should be
cheap (no I/O, or cached I/O)"
(`crates/torchsnap-core/src/gadgets/system_commands/mod.rs:35-38`).

## Suggested fix

Detect optical-drive presence once at construction (e.g.
`drutil status` exit/output, or IOKit lookup) and cache the bool;
return it from `is_available`. Per the trait doc the check must
not run per keystroke.
