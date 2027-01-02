# 206. Keep a copied picture in the format its program wrote

Date: 2026-12-31

## Status

Accepted

## Context

Programs put a copied picture on the clipboard in different formats. Many
offer PNG, others only JPEG or a format of their own. Each format has a
name, its type, such as `image/png` on Linux or `public.png` on macOS.

Torchsnap passes copies on to gadgets that watch the clipboard (ADR 191),
and it writes what a gadget puts there (ADR 166). If it knew only PNG, a
picture in another format would get lost or had to be converted. A JPEG that
is stored as PNG can take many times the room.

## Decision

Torchsnap reads and writes a picture in the format it was copied in. A copy
holds at most one picture, as the bytes of one format. The format is PNG,
WebP, JPEG, GIF, TIFF, BMP, or another one with the name the system gives
it. Torchsnap does not check whether the bytes match it.

**Which one is read.** When a program offers a picture in several formats,
Torchsnap takes the first of the six above, in that order. If none of them
is there, it takes the first other picture type.

**What counts as a picture.** On Linux it is a type whose name starts with
`image/`, and on macOS one that the system counts as an image. Two pictures
on macOS do not count: the TIFF that macOS itself adds to a copied picture,
and the icon that comes with a file copied in Finder.

**Writing uses the same test.** A gadget names the format of the picture it
writes. Torchsnap refuses a name that is no picture type. Otherwise a gadget
could write a text this way, or the mark with which a password manager says
that a copy is secret.

## Consequences

- A copied JPEG is stored and pasted as the JPEG it is.
- When a program gives its picture the wrong type, Torchsnap pastes it with
  that wrong type again.
- Gadgets can get a picture in a format that Torchsnap can't read, such as
  AVIF. The clipboard history shows no preview for it (ADR 205).
- A desktop that takes over the clipboard from a closed program can keep
  another format than the one Torchsnap read. The history then has a second
  entry for the same picture. GNOME does this when a program offered both
  SVG and PNG.
