# 164. Keep the clipboard implementations of macOS and Linux in a crate of their own

Date: 2026-12-13

## Status

Accepted

## Context

Torchsnap watches the system's clipboard, reads what the user copies and
writes to it. Every system does this differently, and on Linux there are
several ways. Some Wayland desktops have a protocol for it, data-control.
Others, such as GNOME, are reached through X11, the older window system. A
desktop can also offer neither.

No library covers the X11 side completely. So Torchsnap has code of its own
there to notice a copy, to read it and to hold what Torchsnap has written.

The crate `torchsnap-platform` holds Torchsnap's access to the operating
system. It also has the one place that picks the implementation of each
service on Linux (ADR 156).

## Decision

The clipboard code of macOS and Linux lives in the crate
`torchsnap-clipboard`. It has one implementation for X11, one for
data-control and one for macOS, and the types that describe a copy.

The crate stands on its own. It depends on no other crate of Torchsnap and
on none of GPUI, the UI framework, which has a clipboard of its own.
`torchsnap-platform` uses the crate, never the other way round. The
architecture test checks both rules.

The crate does not pick an implementation, and it reads no environment
variables. Both are the work of `torchsnap-platform`: `linux/session.rs`
reads the environment and `linux::build` picks, as for every other service
(ADR 156). ADR 165 says how it chooses and how the app uses the clipboard.

On other systems the crate has only the types, so that the crates above it
compile there too.

## Consequences

- A change to how Torchsnap reads or writes the clipboard goes into
  `torchsnap-clipboard`. Which implementation a desktop gets is changed in
  `torchsnap-platform`.
- The crate can be tried without the app. Its example `clipboard_check`
  watches the clipboard or writes to it, on a Linux desktop or a Mac.
