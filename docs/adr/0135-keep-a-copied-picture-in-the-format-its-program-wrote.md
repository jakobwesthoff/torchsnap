# 135. Keep a copied picture in the format its program wrote

Date: 2026-12-31

## Status

Accepted

Amends [75. Watch and write the clipboard of macOS and Linux through one platform service](0075-watch-and-write-the-clipboard-of-macos-and-linux-through-one-platform-service.md)

Amends [120. Let a gadget with a permission of its own learn of every clipboard change](0120-let-a-gadget-with-a-permission-of-its-own-learn-of-every-clipboard-change.md)

Amends [124. Leave out a copy that is a part of the newest entry](0124-leave-out-a-copy-that-is-a-part-of-the-newest-entry.md)

## Context

A copied picture was read and written as PNG only. A program often offers a
JPEG or another format of its own, which the history then dropped or stored
converted, at many times the size.

## Decision

**A picture has a format.** A copy holds at most one picture, as the bytes of
one format: PNG, JPEG, WebP, GIF, TIFF, BMP or another picture type, by the
name the system gives it. The bytes are not looked at.

**Which type is read.** PNG, else WebP, JPEG, GIF, TIFF or BMP, in this order,
else the first other picture type. Another type whose name is longer than 255
bytes is not read.

On Linux a picture type is one whose name starts with `image/`. On X11 the server names at most 64 types the clipboard crate does not
know, and only when none of the six is offered.

On macOS it is a type the system counts as an image. The read looks only at the
types the writing program put on the pasteboard itself, as macOS adds a TIFF of
its own. With files in the copy it leaves out `com.apple.icns`, which is
Finder's icon of the file.

**Writing uses the same test.** A gadget names the format of the picture it
writes. A name that would not be read as a picture type is refused, so that no
gadget writes the mark of a password manager or a text type this way.

**A part of the newest entry** (ADR 124) has the same picture format.

## Consequences

A copied JPEG is stored and pasted as the JPEG it is.

A program that mislabels its picture gets it pasted as it was copied.

A desktop that takes the clipboard over with another picture format than the
one that was read adds a second entry, as the bytes differ. GNOME does so with
a copy offered as SVG and PNG: it keeps the SVG when the program quits.

A picture in a format Torchsnap cannot read, such as AVIF, has no preview.
