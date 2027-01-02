# 67. Deliver the mascot set as exported data and ship it as a stored zip

Date: 2026-09-29

## Status

Accepted

## Context

Torchsnap's mascot is the owl Snappy. It stands on the upper edge of the
launcher in many costumes, which change from one opening to the next. Each
costume is a picture in three sizes, and with it goes some data, such as a
description and the point where the figure stands.

The pictures are drawn and exported outside this repository. Still, a fresh
checkout has to build without anything from there.

All of it together is more than a thousand files. In a macOS bundle each of
them would become part of the code signature, and installers and AppImages
handle thousands of files badly.

## Decision

The repository holds the exported files, and the app ships them as one file,
`mascots.pack`.

**The export writes the pictures and their data into `assets/mascot/`.** The
files are tracked in Git, so a build needs nothing else. Nobody edits them
by hand, as the next export writes over them. The data file `mascots.json`
has an entry for each picture. Where a figure stands is part of that data,
so the launcher places every costume with its feet on the same line and
needs no code for a single one.

Two files in the folder don't come from the export. `occasions.json` is
written by hand and compiled into the app (ADR 69), and a recipe generates
`timezone-coordinates.json`.

**The pack is a zip whose files are not compressed.** The pictures are WebP
and compressed already. An uncompressed file is a plain range of bytes in
the zip. So the app maps the pack into memory, and the system loads only the
parts that hold the pictures it shows.

**The pack is made when the app is bundled, and it is not tracked.** ADR 72
recommends to track what a tool writes when the repository does not pin the
version of that tool. Here this is not needed. The pack follows from the
tracked files alone, as `tools/build-mascot-pack` sorts the entries and
gives all of them the same date. A test builds it twice and compares the
bytes.

**Debug builds and tests read the folder itself.** `MascotStore` in
`torchsnap-platform` opens a pack or a folder and hands out the files by
name. So a changed picture shows without building a pack.

## Consequences

- A change to a picture or its data is made where the set is drawn and comes
  here with the next export.
- A new kind of data file that the app reads has to be added to
  `tools/build-mascot-pack` and to the check in `tools/verify-bundle`.
- `tools/verify-bundle` refuses a bundle whose pack has a compressed file,
  lacks a data file or doesn't hold exactly the pictures that `mascots.json`
  names. `MascotStore` refuses a compressed file too.
