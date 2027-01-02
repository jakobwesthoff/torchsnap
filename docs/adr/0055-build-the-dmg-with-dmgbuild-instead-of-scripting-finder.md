# 55. Build the DMG with dmgbuild instead of scripting Finder

Date: 2026-09-22

## Status

Accepted

## Context

Torchsnap for macOS is handed out as a DMG, a disk image. When the user
opens it, Finder shows a window with the app on the left and the
`Applications` folder on the right, on a background picture. The user drags
the app over to install it.

How this window looks is stored in the image itself, in a hidden file called
`.DS_Store`. Normally Finder writes this file. So one way to design such a
window is to open the image in Finder and control Finder with a script.

This goes wrong where macOS does not allow a program to script Finder. The
window then has the right size and its icons are in the right places. But
the icon size, the label size and the background picture are missing.

## Decision

**The DMG is built with dmgbuild, a Python tool that writes the `.DS_Store`
itself.** So the build needs no Finder, no screen and no permission to
script, and the window always comes out complete.

The layout is in `packaging/macos/dmg-settings.py`: the size of the window,
the places of the two icons and the background picture. `tools/build-dmg`
runs dmgbuild with it. Signing and notarizing the image is a later step
(ADR 53).

**dmgbuild and the two libraries it needs are pinned to exact versions.** So
a new release of them can't change the window unnoticed.

**The image is compressed in the format `UDZO`.** dmgbuild would take the
newer `ULFO`, but that made the image only 0.5 % smaller, 60.1 MB instead of
60.4 MB. That is too little to leave `UDZO`.

## Consequences

- Building a DMG needs `uv`, a tool that runs Python scripts together with
  their libraries. On the first run it also needs the network, to download
  them.
- Whoever raises one of the three versions checks its licence again. All
  three are under the MIT licence now.
- The tests read the `.DS_Store` of a built image, but they do not see what
  Finder draws from it. So somebody has to look at the window in Finder once
  for each release.
