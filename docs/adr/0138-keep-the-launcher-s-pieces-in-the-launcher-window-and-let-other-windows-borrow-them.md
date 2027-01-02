# 138. Keep the launcher's pieces in the launcher window and let other windows borrow them

Date: 2027-01-01

## Status

Superseded

Amends [33. Build the UI in GPUI and split the host into crates with a fixed layering](0033-build-the-ui-in-gpui-and-split-the-host-into-crates-with-a-fixed-layering.md)

Superseded by [142. Place each module of the app by who uses it, with one layout for every window](0142-place-each-module-of-the-app-by-who-uses-it-with-one-layout-for-every-window.md)

## Context

The launcher is drawn from pieces such as its search row, its result row and
its mascot. The welcome window shows a small preview of the launcher with some
of them. As two windows used the pieces, they lay in `src/shared/` of the app,
because a window imports no other window.

The pieces belong to the launcher, and the launcher window is where a reader
looks for them.

## Decision

The pieces live in `windows/launcher/parts/`. The launcher's table of action
slots and their keys is no piece of that picture and lives in
`windows/launcher/slots.rs`.

A window may import `windows::launcher::parts` and nothing else of the
launcher. Every other import of one window by another stays refused. The
welcome window borrows the pieces for its preview that way.

The cache of decoded result icons stays outside the launcher window, in
`src/shared/icons.rs`.

## Consequences

- Who looks for a piece of the launcher finds it with the launcher.
- The architecture test holds the one exception. It accepts the path only
  when it is written from `crate::`, not through `super::super::`.
