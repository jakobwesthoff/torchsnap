# 87. Build the DMG with dmgbuild

Date: 2026-11-15

## Status

Accepted

## Context

Tauri's bundler lays the DMG window out by scripting Finder through
`osascript`. Where Finder's scripting is blocked, the window size and
icon positions come out but the icon size, label size and background
picture do not (`assets/dmg-background/README.md`). The DMG background
of ADR 61 is a TIFF with a 1x (640 x 468) and a 2x (1280 x 936) image.

The release no longer goes through Tauri's bundler. The maintainer
decided on a styled DMG with today's window and background, built by
dmgbuild, a Python tool that writes the image's `.DS_Store` itself
instead of scripting Finder.

## Decision

`tools/build-dmg` builds the DMG of an app bundle with dmgbuild. It is a
`uv` script like `tools/flatten-emblem` and pins `dmgbuild==2.0.0`,
`ds-store==1.3.4` and `mac-alias==2.2.4` in its inline metadata. All
three are MIT licensed (the `License-Expression` and `LICENSE` file of
each installed distribution, checked 2026-11-16). dmgbuild depends on
the other two; its optional `badge-icons` extra, which needs
`pyobjc-framework-Quartz`, is not installed. Raising a pin needs a new
licence check.

The window layout is `packaging/macos/dmg-settings.py`, with the values
of `bundle.macOS.dmg` in `src-tauri/tauri.conf.json`: a 640 x 500
window, the app icon centred at (150, 250) and the `Applications`
symlink at (490, 250). It shows no toolbar, status bar, path bar or
sidebar. The image is a compressed read-only `UDZO` image with an HFS+
volume. dmgbuild 2 defaults to `ULFO`, so the settings name `UDZO`
explicitly. With the installed Torchsnap.app `ULFO` came out 0.5 % smaller
(60.1 MB against 60.4 MB), which does not justify a second format.
The settings set neither `compression_level`, which dmgbuild 2 ignores
with a warning, nor `license`, which it deprecates. Icon size 128 and text size 16 are dmgbuild's defaults, set
explicitly. Tauri's own sizes were not read from this repository, so
the first DMG is compared with a 0.16.x one by eye.

dmgbuild copies `assets/dmg-background/dmg-background.tiff` into the
image as `.background.tiff` without changing it (the test compares the
SHA-256). `build-dmg` switches off dmgbuild's search for `@2x`
neighbours of the background because the TIFF already holds both
images. The fallbacks planned for a refused TIFF (a PNG pair joined by
`tiffutil`, a hand-made `.DS_Store`) are not needed.

`just dmg` runs the tool on `target/bundle/Torchsnap.app`. The tool does
not sign or notarize. The release recipe signs and notarizes the image
afterwards. Then `release-build` mounts the finished image read-only and runs the
same checks on the app inside it as on the bundle (Gatekeeper, stapled
ticket, `tools/verify-bundle`, version), because that copy is the one users
run. It detaches the image on every exit.

`tools/tests/test_build_dmg.py` builds an image from a stub app, mounts
it and reads its `.DS_Store` with `ds-store` and `mac-alias`. It asserts
the window size, icon positions, background alias, icon view settings
and the `Applications` symlink. It needs macOS, `uv`, `hdiutil` (to mount the
image) and `codesign`, and is skipped elsewhere. Another test builds an image from an ad-hoc
signed stub app and runs `codesign --verify --deep --strict` on the mounted
copy; it exercises dmgbuild's copy, not the recipe. A further test keeps the versions the
reader installs equal to the pins of `tools/build-dmg`. No Finder or screen is involved.

## Consequences

Building the DMG opens no Finder windows, and the icon size, label size
and background are written whether or not Finder scripting is allowed.

Release builds need `uv`, and network access to a Python package index
on the first run (`uv` caches afterwards). dmgbuild 2.0.0 creates,
attaches and converts the image with `diskutil` instead of `hdiutil`,
whose commands Apple deprecates.

The tests read the `.DS_Store`, not Finder's rendering, so the DMG
window is still looked at in Finder once per release.
