# 74. Keep the clipboard implementations of macOS and Linux in a crate of their own

Date: 2026-12-13

## Status

Accepted

Amends [33. Build the UI in GPUI and split the host into crates with a fixed layering](0033-build-the-ui-in-gpui-and-split-the-host-into-crates-with-a-fixed-layering.md)

## Context

The clipboard history reads the system clipboard through clipboard-rs
inside `torchsnap-builtin-gadgets`, on macOS only. Linux has three ways
to the clipboard: the data-control protocols of Wayland compositors,
X11 with XFixes, and nothing on a desktop that offers neither. No
library covers the X11 side completely, so Torchsnap carries a watch, a
reader and a clipboard owner of its own there.

ADR 68 makes `linux::build` of `torchsnap-platform` the only place that
chooses a Linux implementation, and `linux/session.rs` the only place
that reads the session's environment.

## Decision

The clipboard implementations of macOS and Linux live in the crate
`torchsnap-clipboard`. It holds the types of a clipboard change
(`ClipFormat`, `ClipboardChange`, `ContentOrigin`), the format code and
three backends: X11, data-control and macOS. On other targets it holds
the types only.

- It reads no environment variable. The libraries it uses connect
  through the environment themselves.
- It depends on no `torchsnap-*` crate and on no GPUI crate. The
  architecture test has a row for it with these bans.
- It has the `clippy.toml` of `torchsnap-platform`.
- `torchsnap-platform` will depend on it, and keep the service traits,
  `LinuxSession`, the `from_session` functions, `linux::build` and the
  fake, and re-export the types.
- The crate is built and tested on its own, in the Linux test VMs and on
  the Mac, before `torchsnap-platform` uses it.

This amends ADR 33's crate table and dependency table with the row:

| Crate | Holds | Must not depend on, transitively |
|---|---|---|
| `torchsnap-clipboard` | the clipboard backends of macOS and Linux and the types of a clipboard change | `gpui*`, `torchsnap-*` |

## Consequences

`torchsnap-platform`, the clipboard gadget and the app do not use the
crate yet, so nothing a user sees changes with it.
