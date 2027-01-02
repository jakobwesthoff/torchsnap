# 57. Keep the macOS minimum in one file

Date: 2026-09-22

## Status

Accepted

## Context

Every release of Torchsnap needs a certain version of macOS or a newer one.
Several places have to know this minimum:

- the compiler, so that it builds the program for it,
- macOS, which reads it in the `Info.plist` of the app,
- the update feed, so that an installed app doesn't offer a release that
  would not run on this Mac (ADR 60).

These numbers have to agree. With a lower one in the `Info.plist`, for
example, the app would promise a macOS it was not built for.

GPUI, the UI framework, sets the lowest value we can choose. It builds its
own code for macOS 12. Macs with Apple silicon, the only ones we release for
(ADR 52), all run macOS 11 or newer. So a minimum of 12.0 leaves out only
those that are still on macOS 11.

## Decision

**The minimum is in `packaging/macos/min-macos`, one line with the value
`12.0`.** The recipes and tools that build a release read it there and put
it into the program, into the `Info.plist` and into the feed.

**One copy is needed for everyday builds.** Cargo can't read this file, so
`.cargo/config.toml` has the same value. A test fails when the two differ.

**The finished app is checked against the file.** `tools/verify-bundle`
reads the minimum from the built program and from the `Info.plist`, and
fails when one of them is not the value in the file.

## Consequences

- To raise the minimum, change `packaging/macos/min-macos` and
  `.cargo/config.toml`. The checks name the value that was forgotten.
- The checks compare only the declared numbers. Nobody checks whether the
  code calls a function of macOS that the minimum does not have yet.
- Torchsnap 0.16 and older do not know the minimum in the feed. On a Mac
  with macOS 11 they still offer a release that needs 12.0.
