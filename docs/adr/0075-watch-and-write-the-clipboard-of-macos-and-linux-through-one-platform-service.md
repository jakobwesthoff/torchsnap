# 75. Watch and write the clipboard of macOS and Linux through one platform service

Date: 2026-12-22

## Status

Accepted

Amends [33. Build the UI in GPUI and split the host into crates with a fixed layering](0033-build-the-ui-in-gpui-and-split-the-host-into-crates-with-a-fixed-layering.md)

Amends [69. Name the systems a gadget runs on in a platforms key of the manifest and cut the gadget API at 0.16](0069-name-the-systems-a-gadget-runs-on-in-a-platforms-key-of-the-manifest-and-cut-the-gadget-api-at-0-16.md)

## Context

The app had three pieces of clipboard code. The clipboard history watched
and read the clipboard through clipboard-rs inside
`torchsnap-builtin-gadgets`. The platform service `Clipboard` wrote a text
through GPUI. The platform service `ClipboardOrigin` read the marks of the
content, on macOS only. The history therefore did not run on Linux
(ADR 69).

ADR 74 puts the clipboard code of macOS and Linux into the crate
`torchsnap-clipboard`, with one trait for watching, writing and the
hand-off to a clipboard manager. The crates of the core family may not
depend on `torchsnap-platform` (ADR 33), but the history needs the crate's
types.

## Decision

**One service.** The platform's trait `Clipboard` watches, writes several
formats with their marks, and hands off. `ClipboardOrigin` and the write
through GPUI are gone. GPUI's own clipboard serves only the text fields and
the copy button of the developer console.

**The choice on Linux.** `linux::build` takes the data-control protocol when
the Wayland compositor has it. Otherwise it takes X11, on a Wayland desktop
through Xwayland. A session with neither has no clipboard service: a
gadget's copy fails with an error, and the history does not start and says
why in Settings.

**The types.** `torchsnap-gadget-services` depends on `torchsnap-clipboard`
and re-exports its types in `host_api::clipboard`. The other crates of the
core family take them from there and name no backend. ADR 33 allows the
core family no such dependency; this one is added to its table.

**The history runs on macOS and Linux**, on by default on both. It takes the
clipboard through its port `SystemClipboard`, which replaces the port
`ClipboardOrigin` that ADR 33 names. A change that is marked as concealed or
as Torchsnap's own paste is not recorded. On Linux the concealed mark is the
type `x-kde-passwordManagerHint`. Transient and auto-generated content is
recorded.

**No built-in gadget names the systems it runs on.** The history was the
only one that did, so `register_builtin_gadgets` registers every built-in
gadget on every system. The manifest key `platforms` of ADR 69 stays.

**The hand-off** runs once, while the app quits, for one second at most.

**A new schema for the history.** The migration drops the old tables, so the
history starts empty once.

## Consequences

- After the update the history records copies on Linux too.
- On GNOME without any X display, Torchsnap has no clipboard service.
- On Wayland compositors without data-control, such as GNOME's, the watch
  keeps Xwayland running.
- A password manager that does not mark its copies is recorded, on Linux as
  on macOS.
