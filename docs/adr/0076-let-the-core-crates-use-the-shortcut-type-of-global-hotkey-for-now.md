# 76. Let the core crates use the shortcut type of global-hotkey for now

Date: 2026-12-22

## Status

Accepted

Amends [33. Build the UI in GPUI and split the host into crates with a fixed layering](0033-build-the-ui-in-gpui-and-split-the-host-into-crates-with-a-fixed-layering.md)

## Context

System frameworks come in through `torchsnap-platform` and the app
(ADR 33). `torchsnap-gadget-services` uses
`global_hotkey::hotkey::HotKey` as its type for a keyboard shortcut. The
crate also registers shortcuts with the system, so `objc2-app-kit` on
macOS and `x11rb` on Linux reach the core crates with it.

Core parses, compares and hands on the value, and makes no system call
through it. Three reviews compared the ways to remove the dependency. The
smallest one needs a further method between core and the app. It would
change nothing for the user, and the app links `global-hotkey` in any
case. On macOS the core crates would still get `security-framework` and
`core-foundation` through `reqwest`.

## Decision

The core crates may use the shortcut type of `global-hotkey` for now. This
is an exception for this one type and no model for further system
libraries in the core crates.

A cleaner solution stays possible at any time. When we find one that needs
little code, we build it, and this exception ends.

## Consequences

- An update of `global-hotkey` also touches the core crates.
- The architecture test cannot ban `objc2*` for the core family as an
  indirect dependency while the exception lasts.
- The todo
  `01MAFJ33C5TA18T0K4Z6E6N9MQ-give-the-core-crates-a-shortcut-type-without-system-libraries.md`
  keeps the solutions compared so far.
