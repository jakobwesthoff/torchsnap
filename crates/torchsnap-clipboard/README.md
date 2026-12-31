# torchsnap-clipboard

Torchsnap's clipboard on macOS and Linux: watch the clipboard, read the
formats the clipboard history keeps, and write them back. It depends on
no other `torchsnap-*` crate and on no GPUI crate (ADR 74).
`torchsnap-platform` wraps its backends in the service the app calls.

## How it works

A clipboard change is a `ClipboardChange`: the formats that could be
read, each a `ClipContent`, and the marks of the change, a
`ContentOrigin`. A `ClipContent` holds a string for text, HTML and RTF,
the paths for files, and PNG bytes for an image; its `format()` is the
`ClipFormat`. A change that is Torchsnap's own write or concealed
arrives without contents; a change none of whose formats could be read
does not arrive at all.

On Linux one change holds at most 512 MiB over all its formats
(`MAX_CHANGE_BYTES`). The formats are taken in the order text, files,
HTML, RTF, image, and one that does not fit into what is left is missing
from the change. Over data-control the formats arrive together, and past
the bound the last ones are left out first, even a small one. A read
also has a time limit, which is shorter over Xwayland: `linux/limits.rs`
holds both.

Each backend implements the `Clipboard` trait: `watch` takes a callback
and returns a `WatchHandle`, and `write` puts contents on the clipboard
with the marks of a `WriteMarks`: `own_write` adds the own-write
marker, so the history skips its own paste, and `concealed` marks the
content as secret the way a password manager does. Dropping the handle stops the
watch; once the drop returns, the callback is never called again. Every
failure is a `ClipboardError`.

- `DataControlClipboard` (Linux): Wayland compositors with
  ext-data-control or wlr-data-control version 2 or later, over
  wl-clipboard-rs. `check_available` fails where the compositor has
  neither.
- `X11Clipboard` (Linux): the `CLIPBOARD` selection of an X server,
  Xwayland's included, over x11rb. `X11Clipboard::new` takes which of
  the two it talks to, as an `XServer`. `watch` fails without the XFixes
  extension. A write starts a thread that owns the selection and
  serves the content until another client takes it or the
  `X11Clipboard` is dropped. `hand_off` gives that content to the
  clipboard manager before the process quits; content another window
  holds, GPUI's included, stays with that window.
- `MacClipboard` (macOS): the general pasteboard, over clipboard-rs
  for the formats and `NSPasteboard` for the marks. The watch polls
  `changeCount` every 500 ms.

No constructor reads an environment variable; the libraries connect
through the environment themselves. On a target other than macOS and
Linux the crate holds the types only.

## Getting started

1. Check the compositor and watch:

   ```rust
   DataControlClipboard::check_available()?;
   let clipboard = DataControlClipboard::new();
   let handle = clipboard.watch(Box::new(|change| record(change)))?;
   ```

2. Paste a history entry back:

   ```rust
   let marks = WriteMarks { own_write: true, ..WriteMarks::default() };
   clipboard.write(vec![ClipContent::Text("hello".to_owned())], &marks)?;
   ```

The Linux code is in `src/linux/`: `formats.rs` holds the table of
which Linux types each format is read from and written as,
`data_control/` and `x11/` the backends. `examples/clipboard_check.rs`
is the test program for the Linux VMs; its doc comment lists its
commands.
