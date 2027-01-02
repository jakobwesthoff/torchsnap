# torchsnap-clipboard

Torchsnap's clipboard on macOS and Linux: watch the clipboard, read the
formats the clipboard history keeps, and write them back. It depends on
no other `torchsnap-*` crate and on no GPUI crate (ADR 164).
`torchsnap-platform` wraps its backends in the service the app calls.

## How it works

A clipboard change is a `ClipboardChange`: the formats that could be
read, each a `ClipContent`, and the marks of the change, a
`ContentOrigin`. The `format()` of a `ClipContent` is its `ClipFormat`.
It holds a string for text, HTML and RTF, the paths for files, and for a
picture its bytes with their `ImageFormat`. A change that is Torchsnap's own
write or concealed arrives without contents; a change none of whose formats could be read
does not arrive at all.

A program often offers a picture in several types, and a read takes one. It
takes the first of PNG, WebP, JPEG, GIF, TIFF and BMP that is offered, else the
first other picture type, and the bytes stay as they came. On Linux a picture
type is one that starts with `image/`. On macOS it is one the system counts as
an image. A read there looks only at the types the program put on the
pasteboard itself, not at the ones macOS adds, and leaves out the icon of
copied files.

One change holds at most 512 MiB over all its formats
(`MAX_CHANGE_BYTES`). When they don't all fit, the first ones in this order
win: text, files, HTML, RTF, image. A format that is left out is missing
from the change. On Linux a read also has a time limit, which you find in
`linux/limits.rs`.

Each backend implements the `Clipboard` trait: `watch` takes a callback
and returns a `WatchHandle`, and `write` puts contents on the clipboard
with the marks of a `WriteMarks`: `own_write` adds the own-write marker,
so the history skips its own paste, and `concealed` marks the content as
secret the way a password manager does. Dropping the handle stops the
watch; once the drop returns, the callback is never called again. Every
failure is a `ClipboardError`. A write offers a picture under the type
of its format, and refuses a type the system does not take for a
picture.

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
  for the formats and `NSPasteboard` for the marks and the picture types the
  program put there itself. The watch polls `changeCount` every 500 ms.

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
`data_control.rs` and `x11/` the backends. `examples/clipboard_check.rs`
is the test program for the Linux VMs; its doc comment lists its
commands.
