# 165. Watch and write the clipboard of macOS and Linux through one platform service

Date: 2026-12-22

## Status

Accepted

## Context

Gadgets use the clipboard of the system in two ways. Many write to it, for
example when the user copies the result of a calculation. A few watch it,
such as the clipboard history, which needs to hear of every copy (ADR 191).

How a program does this depends on the system. On Linux it also depends on
the desktop, and there are desktops where Torchsnap can't do it at all.

## Decision

Torchsnap watches and writes the clipboard through one service of
`torchsnap-platform`, the trait `Clipboard`. It is the same on macOS and on
Linux, and it uses the implementations of `torchsnap-clipboard` (ADR 164).
What it reads and writes is a copy with all its formats, such as a text
with and without its formatting, and with marks, such as that the content
is secret.

Torchsnap's own controls do not use the service. Text fields, copy buttons
and the developer console copy and paste through the clipboard of GPUI, the
UI framework.

**The choice on Linux.** `linux::build` takes data-control, a protocol for
clipboard programs, when the Wayland desktop has it. Otherwise it takes X11,
the older window system. On a Wayland desktop that means going through
Xwayland, which runs X11 programs there. A session with neither has no
clipboard service. A gadget that wants to copy something then gets an
error, and one that watches the clipboard has a note on its page in
Settings.

**The types exist twice.** The crates that run the gadgets may not depend
on `torchsnap-platform` or `torchsnap-clipboard` (ADR 77). They have types
of their own for a copy, in `host_api::clipboard` of
`torchsnap-gadget-services`. The app converts between the two in
`adapters/clipboard.rs`.

**What Torchsnap wrote can outlive it.** On X11, a copy is gone when the
program that made it quits. So Torchsnap hands its last write to the
desktop's clipboard manager while it quits. It waits for this at most one
second.

## Consequences

- On GNOME without Xwayland, Torchsnap has no clipboard service.
- On Wayland desktops without data-control, such as GNOME, the watch keeps
  Xwayland running.
- A new format or mark has to be added to both sets of types. The
  conversion does not compile until it handles the new field.
