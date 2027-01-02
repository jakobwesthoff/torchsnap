# 168. Let the host logic use the shortcut type of global-hotkey for now

Date: 2026-12-22

## Status

Accepted

## Context

The crates of the host logic hold Torchsnap's rules and run its gadgets.
They stay free of the libraries of the operating system. Those come in
through `torchsnap-platform` and the app only (ADR 77).

The host logic also works with keyboard shortcuts. It reads them from the
settings and finds out when two of them are the same. For this it uses the
type `HotKey` of the crate `global-hotkey`, which is only a key with its
modifiers. But the same crate also registers shortcuts with the system, so
it brings system libraries along: `objc2-app-kit` on macOS and `x11rb` on
Linux.

## Decision

**The host logic may use the shortcut type of `global-hotkey` for now.** It
parses the value, compares it and hands it on, and makes no call to the
system with it.

Removing the dependency would change nothing for the user. The app links
`global-hotkey` in any case, and on macOS the host logic would still get
libraries of the system through `reqwest`, which it uses for HTTP. Even the
smallest way to remove it needs another method between the host logic and
the app.

This is an exception for this one type and no model for other system
libraries. When we find a cleaner solution that needs little code, we build
it, and the exception ends. The todo
`01MAFJ33C5TA18T0K4Z6E6N9MQ-give-the-core-crates-a-shortcut-type-without-system-libraries.md`
has the solutions compared so far.

## Consequences

- An update of `global-hotkey` also touches the crates of the host logic.
- The architecture test can refuse `objc2*`, the crates for the system
  libraries of macOS, only as a direct dependency of these crates. One that
  comes in through another crate gets past it.
