# 80. Assemble, sign, notarize and package without the Tauri bundler

Date: 2026-11-15

## Status

Accepted

Amends [35. Plugin distribution via bundled and user-installable archives](0035-plugin-distribution-via-bundled-and-user-installable-archives.md)

Amends [46. Allow executable compile-cache mappings under the hardened runtime](0046-allow-executable-compile-cache-mappings-under-the-hardened-runtime.md)

Amends [47. Sign macOS bundles on request with --sign](0047-sign-macos-bundles-on-request-with-sign.md)

Amends [48. Ship one Apple silicon DMG named Torchsnap.dmg per release](0048-ship-one-apple-silicon-dmg-named-torchsnap-dmg-per-release.md)

Amends [49. Notarize release builds with an App Store Connect API key](0049-notarize-release-builds-with-an-app-store-connect-api-key.md)

Amends [50. Build and publish releases locally](0050-build-and-publish-releases-locally.md)

Amends [52. Register torchsnap archives as an exported file type](0052-register-torchsnap-archives-as-an-exported-file-type.md)

Amends [60. Ship the app icon as an Icon Composer asset catalog](0060-ship-the-app-icon-as-an-icon-composer-asset-catalog.md)

Amends [61. Commit the outputs of unpinned asset tools with their sources](0061-commit-the-outputs-of-unpinned-asset-tools-with-their-sources.md)

Amends [68. Rebuild the app only when its inputs changed](0068-rebuild-the-app-only-when-its-inputs-changed.md)

## Context

The Tauri bundler assembled `Torchsnap.app`, wrote its Info.plist from
`tauri.conf.json` and `src-tauri/Info.plist`, signed it and notarized it
(ADR 46, 47, 49). The GPUI build has no Tauri CLI. cargo-bundle signs from a
`.p12` and does not notarize. cargo-packager has no field for the exported
type's icon or for `Assets.car`, and styles the DMG through Finder scripting.
Tauri's bundler laid the DMG window out by scripting Finder through
`osascript`. Where Finder's scripting is blocked, the window size and icon
positions come out but the icon size, label size and background picture do not
(`assets/dmg-background/README.md`). A spike assembled, ad-hoc signed and verified a bundle with about 25 lines of
shell.

## Decision

Torchsnap owns the assembly. `tools/bundle-app` takes the built binary, a
version and an output directory and writes `Torchsnap.app`: the binary at
`Contents/MacOS/torchsnap` (mode 0755), the Info.plist rendered from
`packaging/macos/Info.plist.in`, and every file named in
`packaging/macos/resources.manifest` below `Contents/Resources`. It does not
sign. The bundle is built beside its final place and renamed into it, so a
failed assembly leaves no half-built bundle.

The template carries the identifier `app.torchsnap`, the executable name
`torchsnap`, the exported type `app.torchsnap.gadget` with its document type
(ADR 52), `CFBundleIconFile` and `CFBundleIconName` (ADR 60) and
`LSUIElement`. `LSRequiresCarbon` is dropped. The version has one source, the
version of the `torchsnap-app` crate, which the `bundle` recipe passes on.

The manifest lists one `source destination` line per runtime file. The mascot
set is the pack `mascots.pack`, which `just stage-mascot-pack` builds from
`assets/mascot/` (ADR 81). The tracked document icon is `assets/document-icon/gadget-document.icns` (ADR 61).
`packaging/macos/required-resources.txt` lists every path the app asks the
resource resolver for, and `tools/verify-bundle` checks each of them in a built
bundle.

`tools/verify-bundle` also checks the plist, that the executable is arm64 only
and its minimum macOS version agrees with the plist and
`packaging/macos/min-macos` (ADR 87), that no `._*` file is in the bundle, and
with `--signed` and `--stapled` the signature, the hardened runtime, the two
entitlements of ADR 46 and the notarization ticket.

The release binary is built with a target directory outside the home directory
and with `--remap-path-prefix` for the home directory and the checkout.
`tools/verify-bundle --check-paths` fails when the binary's strings still hold
a path below either, except for a prefix listed in
`packaging/macos/path-allowlist.txt`, and when they hold
`TORCHSNAP_UPDATE_PUBKEY`, the mark of a build with `test-update-trust`
(ADR 79).

Signing is a separate step with the hardened runtime and the entitlements of
ADR 46 (`just sign-bundle`), then notarization of the app and stapling
(`just notarize-app`), and the DMG built from the stapled app. `just bundle`
leaves the bundle unsigned (ADR 47).

`tools/build-dmg` builds the DMG of an app bundle with dmgbuild, a Python
tool that writes the image's `.DS_Store` itself instead of scripting Finder.
It does not sign or notarize. `just dmg` runs it on `target/bundle/Torchsnap.app`.
The release recipe builds the image from the stapled app, then signs and
notarizes the image. Then `release-build` mounts the finished image read-only
and runs the same checks on the app inside it as on the bundle (Gatekeeper,
stapled ticket, `tools/verify-bundle`, version), because that copy is the one
users run. It detaches the image on every exit.

`tools/build-dmg` is a `uv` script like `tools/flatten-emblem` and pins
`dmgbuild==2.0.0`, `ds-store==1.3.4` and `mac-alias==2.2.4` in its inline
metadata. All three are MIT licensed (the `License-Expression` and `LICENSE`
file of each installed distribution, checked 2026-11-16). dmgbuild depends on
the other two. Its optional `badge-icons` extra, which needs
`pyobjc-framework-Quartz`, is not installed. Raising a pin needs a new licence
check.

The window layout is `packaging/macos/dmg-settings.py`: a 640 x 500 window,
the app icon centred at (150, 250) and the `Applications` symlink at
(490, 250). It shows no toolbar, status bar, path bar or sidebar. The image is
a compressed read-only `UDZO` image with an HFS+ volume. dmgbuild 2 defaults
to `ULFO`, so the settings name `UDZO` explicitly. With the installed
Torchsnap.app `ULFO` came out 0.5 % smaller (60.1 MB against 60.4 MB), which
does not justify a second format. The settings set neither `compression_level`,
which dmgbuild 2 ignores with a warning, nor `license`, which it deprecates.
Icon size 128 and text size 16 are dmgbuild's defaults, set explicitly.

dmgbuild copies `assets/dmg-background/dmg-background.tiff` (ADR 61) into the
image as `.background.tiff` without changing it (the test compares the
SHA-256). The TIFF holds a 1x (640 x 468) and a 2x (1280 x 936) image, so
`build-dmg` switches off dmgbuild's search for `@2x` neighbours of the
background.

`tools/tests/test_build_dmg.py` builds an image from a stub app, mounts it and
reads its `.DS_Store` with `ds-store` and `mac-alias`. It asserts the window
size, icon positions, background alias, icon view settings and the
`Applications` symlink. It needs macOS, `uv`, `hdiutil` (to mount the image)
and `codesign`, and is skipped elsewhere. Another test builds an image from an
ad-hoc signed stub app and runs `codesign --verify --deep --strict` on the
mounted copy; it exercises dmgbuild's copy, not the recipe. A further test
keeps the versions the reader installs equal to the pins of `tools/build-dmg`.
No Finder or screen is involved.

`just fullcycle` ends with `just bundle-smoke`. It stages the gadgets of
`gadgets/bundled.toml`, builds the debug binary, assembles an unsigned bundle
in `target/bundle-smoke/` and runs `tools/verify-bundle` on it without
`--signed` and `--check-paths`, since the debug binary carries the paths of
the checkout. `target/bundle/` stays the release bundle of the last
`just bundle`.

## Consequences

- The Info.plist is a template in the repository, not generated. A key the
  Tauri bundler used to add must be added to the template.
- A runtime file that is not in the manifest is not in the bundle. A path the
  code asks for and that is not in `required-resources.txt` is not checked.
- Building the DMG opens no Finder windows, and the icon size, label size and
  background are written whether or not Finder scripting is allowed.
- Release builds need `uv`, and network access to a Python package index on
  the first run (`uv` caches afterwards). dmgbuild 2.0.0 creates, attaches and
  converts the image with `diskutil` instead of `hdiutil`, whose commands Apple
  deprecates.
- The tests read the `.DS_Store`, not Finder's rendering, so the DMG window is
  still looked at in Finder once per release.
- The release build writes into `/private/tmp`, which the system empties from
  time to time. The next release build then compiles everything again.
