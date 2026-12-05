---
title: "Mount the DMG with diskutil image instead of the deprecated hdiutil attach"
kind: chore
component: project
horizon: next
origin: request
tags: [tooling, macos]
---
# Mount the DMG with diskutil image instead of the deprecated hdiutil attach

`just release-build` mounts the finished DMG read-only to check the app inside it, and macOS 27 warns that the commands it uses are deprecated. The release of 0.17.0-beta.3 on 2026-12-05 printed:

    hdiutil: WARNING: 'hdiutil attach -readonly -nobrowse -mountpoint ...' is deprecated. Please use 'diskutil image attach --readOnly --mountOptions nobrowse --mountPoint ...' instead.
    hdiutil: WARNING: 'hdiutil detach ...' is deprecated. Please use 'diskutil eject ...' instead.

Nothing fails today; the build passed. It breaks the release build on the maintainer's Mac once Apple removes `hdiutil attach`. The app itself does not mount images.

## Where

- `just/release.just`: `hdiutil attach -readonly -nobrowse -mountpoint` (about line 410) and `hdiutil detach` / `hdiutil detach -force` in the unmount helper (about lines 368 and 371).
- `tools/tests/test_build_dmg.py`: the layout tests attach the built image with `hdiutil attach -readonly -nobrowse -noverify`, detach it with `hdiutil detach -force`, read it with `hdiutil imageinfo`, and skip without `hdiutil` (`image_tests_possible`).
- `tools/build-dmg` builds the image with dmgbuild, which calls `hdiutil` itself; check whether it warns too.

## Suggested change

Replace attach and detach with `diskutil image attach --readOnly --mountOptions nobrowse --mountPoint <dir> <dmg>` and `diskutil eject <dir>`. `diskutil image` exists on the maintainer's Mac (macOS 27.0.1, checked 2026-12-05); find out from which macOS on it exists, since `packaging/macos/min-macos` (12.0) is the app's minimum, not the build machine's, and the README should name the build machine's minimum if this raises it.

Jakob, 2026-12-05 (asqr round 205): a todo, to be taken along with the rebuild of the just recipes before the 0.17.0 release.

## Relations

- Relates to: [Rebuild the just recipes as a few generic recipes that compose by dependencies](01M9076G6Z74M9XNGHZAR0T2T7-rebuild-the-just-recipes-as-a-few-generic-recipes-that-compose-by.md)
