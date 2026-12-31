# 75. Watch and write the clipboard of macOS and Linux through one platform service

Date: 2026-12-22

## Status

Accepted

Amends [16. Give the gadget API its shape and name the manifest ids and permissions](0016-give-the-gadget-api-its-shape-and-name-the-manifest-ids-and-permissions.md)

Amends [26. Version the gadget API in lockstep, declare it in the manifest and evolve the interfaces additively in two packages](0026-version-the-gadget-api-in-lockstep-declare-it-in-the-manifest-and-evolve-the-interfaces-additively-in-two-packages.md)

Amends [33. Build the UI in GPUI and split the host into crates with a fixed layering](0033-build-the-ui-in-gpui-and-split-the-host-into-crates-with-a-fixed-layering.md)

Amends [66. Decide the single instance by a lifetime lock and keep its sockets in one run directory](0066-decide-the-single-instance-by-a-lifetime-lock-and-keep-its-sockets-in-one-run-directory.md)

Amends [69. Name the systems a gadget runs on in a platforms key of the manifest and cut the gadget API at 0.16](0069-name-the-systems-a-gadget-runs-on-in-a-platforms-key-of-the-manifest-and-cut-the-gadget-api-at-0-16.md)

Amended by [120. Let a gadget with a permission of its own learn of every clipboard change](0120-let-a-gadget-with-a-permission-of-its-own-learn-of-every-clipboard-change.md): a gadget with `clipboard-watch` can read each copy, and `clipboard.write` takes blobs, also for a plain text.

Amended by [122. Write the clipboard history as a WASM gadget that starts empty](0122-write-the-clipboard-history-as-a-wasm-gadget-that-starts-empty.md): the clipboard history is a WASM gadget on the clipboard watch, and the port `SystemClipboard` is gone.

Amended by [135. Keep a copied picture in the format its program wrote](0135-keep-a-copied-picture-in-the-format-its-program-wrote.md): a picture is read and written in its own format, not only as PNG.

## Context

The app had three pieces of clipboard code. The clipboard history watched
and read the clipboard through clipboard-rs inside
`torchsnap-builtin-gadgets`. The platform service `Clipboard` wrote a text
through GPUI. The platform service `ClipboardOrigin` read the marks of the
content, on macOS only. The history therefore did not run on Linux
(ADR 69).

ADR 74 puts the clipboard code of macOS and Linux into the crate
`torchsnap-clipboard`, with one trait for watching, writing and the
hand-off to a clipboard manager. The history and the capability of the
gadgets hand clipboard content around in the core family, whose crates may
not depend on `torchsnap-platform` (ADR 33).

## Decision

**One service.** The platform's trait `Clipboard` watches, writes several
formats with their marks, and hands off. `ClipboardOrigin` and the write
through GPUI are gone. GPUI's own clipboard serves only what copies and pastes
text in the app's own windows: the text fields, the copy buttons and the
developer console.

**The choice on Linux.** `linux::build` takes the data-control protocol when
the Wayland compositor has it. Otherwise it takes X11, on a Wayland desktop
through Xwayland. A session with neither has no clipboard service: a
gadget's copy fails with an error, and the history does not start and says
why in Settings.

**The types.** The core family has clipboard types of its own, in
`host_api::clipboard` of `torchsnap-gadget-services`. The app converts
between them and the types of `torchsnap-clipboard` in
`adapters/clipboard.rs`. Of the marks of a change, core has `own_write`,
`concealed` and the source app. No crate of the core family may depend on
`torchsnap-clipboard`, as none may depend on `torchsnap-platform`.

**The history runs on macOS and Linux**, on by default on both. It takes the
clipboard through its port `SystemClipboard`, which replaces the port
`ClipboardOrigin` that ADR 33 names. A change that is marked as concealed or
as Torchsnap's own paste is not recorded. On Linux the concealed mark is the
type `x-kde-passwordManagerHint`. Transient and auto-generated content is
recorded.

**No built-in gadget names the systems it runs on.** The history was the
only one that did, so `register_builtin_gadgets` registers every built-in
gadget on every system. The manifest key `platforms` of ADR 69 stays.

**Gadget API 0.17.** The interface `clipboard` of `torchsnap:host` has one
function, `write`, in place of `write-text`. It takes a list of contents
(text, HTML, RTF, absolute file paths, a PNG image), each format at most
once, and the marks `own-write` and `concealed`. The host refuses an image
that is no PNG and a relative path. It does not check for a format given
twice, and it does not check a path against the gadget's file permissions.
The SDK keeps `clipboard::write_text` for a plain text without marks.
Gadgets still cannot read the clipboard. The new function takes both
packages from 0.16 to 0.17.

**The history's shortcut on Linux.** The app registers no global shortcut on
Linux, so a keyboard shortcut of the desktop runs
`torchsnap --trigger <gadget id>/<shortcut id>`. The option works for the
shortcuts of every gadget. `route` (ADR 66) gets a fourth outcome for it:
paths win over `--trigger`, and `--trigger` wins over `--show-launcher`. The
running app does what a press of the gadget's shortcut does. A first start
does so too, unless the welcome opened. A name that no active gadget has
writes one console line and does nothing else. The gadget's page in Settings
shows the command in place of the recorder.

**The hand-off** runs once, while the app quits, for one second at most.

**A new schema for the history.** The migration drops the old tables, so the
history starts empty once.

## Consequences

- A gadget built for the gadget API 0.16 does not load until it is built
  again with `api = "0.17"`.
- After the update the history records copies on Linux too.
- On GNOME without any X display, Torchsnap has no clipboard service.
- On Wayland compositors without data-control, such as GNOME's, the watch
  keeps Xwayland running.
- A password manager that does not mark its copies is recorded, on Linux as
  on macOS.
- A marked password can come back without its mark, and the history then
  records it. Clipman on XFCE restores it after the password manager clears
  the clipboard, and Clipman also keeps it in a file of its own. GNOME
  offers it again when the password manager is killed while it holds the
  password. Torchsnap does not detect either case.
