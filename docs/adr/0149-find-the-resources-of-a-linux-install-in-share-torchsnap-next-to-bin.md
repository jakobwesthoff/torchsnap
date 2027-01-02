# 149. Find the resources of a Linux install in share/torchsnap next to bin

Date: 2026-12-10

## Status

Accepted

## Context

Some files ship beside the Torchsnap binary, such as the bundled gadgets and
the mascot pictures. The app finds them by name in the resource directory of
its install (ADR 27). On macOS that is `Contents/Resources` in the app
bundle. Linux has no app bundles, so a Linux install needs a layout of its
own.

Torchsnap reaches Linux users as an AppImage and as a tarball (ADR 160), and
packages of distributions may follow. Each of them puts the files in another
place: an AppImage is mounted in a temporary folder, and the tarball is
unpacked wherever the user likes.

## Decision

Every Linux install has the same layout below one folder, the prefix, which
can lie anywhere:

```text
bin/torchsnap       the app, with its helper programs beside it
share/torchsnap/    the resource directory
```

The app finds the resource directory from the place of its own binary, as
`../share/torchsnap`. The files in it have the same names as in
`Contents/Resources` on macOS. Linux also has the emoji font with its
licence (ADR 150).

macOS and Linux share one lookup, `ResourceLookup` in `torchsnap-platform`.
It differs only in the layout it is given: the name of the folder with the
binary, and the way from there to the resource directory.

If the binary lies in such a folder and the resource directory is missing,
the install is broken. The app then logs a warning with the path it
expected. A release build looks nowhere else.

## Consequences

- An install works from any folder as long as `bin` and `share` stay
  together.
- A package for a distribution keeps this layout, and the app needs no
  change for it.
- The directory in `TORCHSNAP_RESOURCE_DIR` is laid out like
  `share/torchsnap` on Linux.
- A change to the lookup affects both systems. Its tests run on both as
  well.
