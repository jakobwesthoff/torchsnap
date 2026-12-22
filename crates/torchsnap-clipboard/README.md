# torchsnap-clipboard

Torchsnap's clipboard on macOS and Linux: watch the clipboard, read the
formats the clipboard history keeps, and write them back. It depends on
no other `torchsnap-*` crate and on no GPUI crate (ADR 74).
`torchsnap-platform` does not use it yet.

## How it works

A clipboard change is a `ClipboardChange`: the formats that could be
read, each a `ClipFormat` with its bytes, and the marks of the change, a
`ContentOrigin`. The bytes are what the clipboard history stores: UTF-8
for text, HTML and RTF, a JSON array of path strings for files, PNG for
an image.

Every failure is a `ClipboardError`.

On a target other than macOS and Linux the crate holds these types only.
