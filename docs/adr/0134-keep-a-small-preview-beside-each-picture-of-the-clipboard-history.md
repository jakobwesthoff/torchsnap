# 134. Keep a small preview beside each picture of the clipboard history

Date: 2026-12-31

## Status

Accepted

Amends [122. Write the clipboard history as a WASM gadget that starts empty](0122-write-the-clipboard-history-as-a-wasm-gadget-that-starts-empty.md)

## Context

The clipboard history keeps a copied picture as it was copied. Such a file can
have dozens of megapixels, and the launcher draws stored pictures only within
limits of size. The interface `images` of the host makes a smaller picture from
a blob (ADR 133).

## Decision

**A preview beside the picture.** An image entry has one more blob, its
preview: a WebP at quality 85 that is at most 1200 pixels wide and 4096 high.
The detail draws it across the pane's width, so the height leaves room for tall
pictures. The detail never draws the picture itself. Pasting gives the picture as it
was copied.

**Made after the copy is stored.** The entry appears at once. The gadget then
asks `images` for the preview and stores it, unless the entry is gone by then.
In a full database the preview makes room as a copy does.

**Only for image entries.** A copy of files is a files entry, whatever picture
comes with it, and shows a file icon.

**Pictures that cannot be read.** A picture in a format `images` does not read
has no preview, and its title names the format. A picture past the limits of
ADR 133, such as one of over 64 megapixels, has no preview either, though its
title gives its size. A preview through the decoders
of macOS is a todo,
`01MB67Z9B9E0FYMTB5SFX1XW10-show-a-preview-of-copied-heic-pictures-on-macos.md`.

## Consequences

A large picture shows a preview, and the detail decodes a small file only.

A preview takes room within the bound of the database, and the statistics count
only what was copied.

A quit before the preview is stored, a failed transformation or more than 8
pictures at once leave an entry without one. Copying the picture again makes it.

A picture in a wide colour space can look paler in its preview, which has no
colour profile.
