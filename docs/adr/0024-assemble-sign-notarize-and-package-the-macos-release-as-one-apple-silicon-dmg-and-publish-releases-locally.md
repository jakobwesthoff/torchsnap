# 24. Assemble, sign, notarize and package the macOS release as one Apple silicon DMG and publish releases locally

Date: 2026-09-22

## Status

Accepted

Amends [17. Compile gadgets with Cranelift into a file-backed cache and instantiate them only while enabled](0017-compile-gadgets-with-cranelift-into-a-file-backed-cache-and-instantiate-them-only-while-enabled.md)

Amends [18. Distribute gadgets as archives, bundled or installed through a review queue](0018-distribute-gadgets-as-archives-bundled-or-installed-through-a-review-queue.md)

Amends [29. Ship the app icon as an Icon Composer asset catalog](0029-ship-the-app-icon-as-an-icon-composer-asset-catalog.md)

Amends [30. Commit the outputs of unpinned asset tools with their sources](0030-commit-the-outputs-of-unpinned-asset-tools-with-their-sources.md)

Amends [31. Rebuild the app only when its inputs changed](0031-rebuild-the-app-only-when-its-inputs-changed.md)

Amended by [25. Deliver updates through a signed feed on torchsnap.app, with an own client that installs by the atomic swap on macOS and links the release page on Linux](0025-deliver-updates-through-a-signed-feed-on-torchsnap-app-with-an-own-client-that-installs-by-the-atomic-swap-on-macos-and-links-the-release-page-on-linux.md): an installed app updates through Torchsnap's own client, which checks the signed archive and swaps the bundle.

Amended by [63. Run helper work in helper processes of one generic kind and compile gadget components in one](0063-run-helper-work-in-helper-processes-of-one-generic-kind-and-compile-gadget-components-in-one.md): the bundle also holds the helper programs, each signed on its own without entitlements.

Amended by [70. Release Linux as an AppImage and a tarball built in a Debian 12 container and published with the Mac release](0070-release-linux-as-an-appimage-and-a-tarball-built-in-a-debian-12-container-and-published-with-the-mac-release.md): a release also carries the Linux files, an AppImage and a tarball built in a container.

## Context

The Tauri bundler assembled `Torchsnap.app`, wrote its Info.plist from
`tauri.conf.json` and `src-tauri/Info.plist`, signed it and notarized it
before. The GPUI build has no Tauri CLI. cargo-bundle signs from a
`.p12` and does not notarize. cargo-packager has no field for the exported
type's icon or for `Assets.car`, and styles the DMG through Finder scripting.
Tauri's bundler laid the DMG window out by scripting Finder through
`osascript`. Where Finder's scripting is blocked, the window size and icon
positions come out but the icon size, label size and background picture do not
(`assets/dmg-background/README.md`). A spike assembled, ad-hoc signed and verified a bundle with about 25 lines of
shell.

## Decision

### One DMG per release, built and published locally

Every release carries one DMG, uploaded as `Torchsnap.dmg`, the name the
download button of torchsnap.app asks GitHub for. It contains an `arm64`
build for Macs with Apple silicon. There is no universal and no separate Intel
DMG, and `rust-toolchain.toml` lists no `x86_64-apple-darwin` target. The
bundle is `Torchsnap.app`, its identifier is `app.torchsnap` and its executable
is `torchsnap`. The asset name carries neither version nor architecture, so the
link works for every release.

Releases are built, notarized and published from the maintainer's Mac with two
recipes in `just/release.just`, so no signing certificate, password, API key or
token is stored in GitHub. `just release-build <version>` checks the
working tree, the version and the CHANGELOG, builds, signs and notarizes the
bundle and the DMG, verifies them and stages them in `target/release-dist`
with `release.json`. `just release-publish <version>` refuses unless the staged
`release.json` matches the version, `HEAD` and the checksum, then tags
`v<version>`, pushes it and creates the GitHub release. A release is built from
a commit that is already on `origin/main`. The Linux files of a release are
ADR 70. GitHub Actions runs `ci.yml`
(`just fullcycle`) without secrets. `docs/releasing.md` lists the steps.

### Signing and notarization

`just bundle` leaves the bundle unsigned, so lldb can attach to it. `just
signed-bundle` signs with `APPLE_SIGNING_IDENTITY` (default `-`, ad hoc), the
hardened runtime and the entitlements of ADR 17. An ad hoc signed build
passes `syspolicy_check` with a warning, and a copy downloaded in a browser
can be approved once through System Settings, "Open Anyway". A Developer ID
signed and notarized build opens with only the confirmation macOS shows for
apps downloaded from the internet.

Release builds are signed with the Developer ID Application certificate and
notarized with an App Store Connect API key. `just notarized-bundle` and the
DMG notarization of `just signed-dmg` go through `tools/notarize`, which
submits nothing for an ad hoc identity or without credentials. Both the app and the DMG are
notarized and stapled: a DMG that is signed only is rejected by `spctl` as
`Unnotarized Developer ID`, and after notarization `spctl` accepts the DMG and
the app as `Notarized Developer ID`.

### The bundle

Torchsnap owns the assembly. `tools/bundle-app` takes the built binary, a
version and an output directory and writes `Torchsnap.app`: the binary at
`Contents/MacOS/torchsnap` (mode 0755), the Info.plist rendered from
`packaging/macos/Info.plist.in`, and every file named in
`packaging/macos/resources.manifest` below `Contents/Resources`. It does not
sign. The bundle is built beside its final place and renamed into it, so a
failed assembly leaves no half-built bundle.

The template carries the identifier `app.torchsnap`, the executable name
`torchsnap`, the exported type `app.torchsnap.gadget` with its document type
(ADR 18), `CFBundleIconFile` and `CFBundleIconName` (ADR 29) and
`LSUIElement`. `LSRequiresCarbon` is dropped. The version has one source, the
version of the `torchsnap-app` crate, which the `bundle` recipe passes on.

The manifest lists one `source destination` line per runtime file. The mascot
set is the pack `mascots.pack`, which `just stage-mascot-pack` builds from
`assets/mascot/` (ADR 27). The tracked document icon is `assets/document-icon/gadget-document.icns` (ADR 30).
`packaging/macos/required-resources.txt` lists every path the app asks the
resource resolver for, and `tools/verify-bundle` checks each of them in a built
bundle.

`tools/verify-bundle` also checks the plist, that the executable is arm64 only
and its minimum macOS version agrees with the plist and
`packaging/macos/min-macos` (see "The macOS minimum" below), that no `._*` file is in the bundle, and
with `--signed` and `--stapled` the signature, the hardened runtime, the two
entitlements of ADR 17 and the notarization ticket.

The release binary is built with a target directory outside the home directory
and with `--remap-path-prefix` for the home directory and the checkout.
`tools/verify-bundle --check-paths` fails when the binary's strings still hold
a path below either, except for a prefix listed in
`packaging/macos/path-allowlist.txt`, and when they hold
`TORCHSNAP_UPDATE_PUBKEY`, the mark of a build with `test-update-trust`
(ADR 25).

Signing is a separate step with the hardened runtime and the entitlements of
ADR 17 (`just signed-bundle`), then notarization of the app and stapling
(`just notarized-bundle`), and the DMG built from the stapled app
(`just signed-dmg`). Each of these recipes depends on the one before it.
`just bundle` leaves the bundle unsigned.

`tools/build-dmg` builds the DMG of an app bundle with dmgbuild, a Python
tool that writes the image's `.DS_Store` itself instead of scripting Finder.
It does not sign or notarize. `just dmg` runs it on `target/bundle/Torchsnap.app`.
The release recipe builds the image from the stapled app, then signs and
notarizes the image. Then `release-build` mounts the finished image read-only
and runs the same checks on the app inside it as on the bundle (Gatekeeper,
stapled ticket, `tools/verify-bundle`, version, in `tools/check-notarized`),
because that copy is the one users run. It detaches the image on every exit.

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

dmgbuild copies `assets/dmg-background/dmg-background.tiff` (ADR 30) into the
image as `.background.tiff` without changing it (the test compares the
SHA-256). The TIFF holds a 1x (640 x 468) and a 2x (1280 x 936) image, so
`build-dmg` switches off dmgbuild's search for `@2x` neighbours of the
background.

`tools/tests/test_build_dmg.py` builds an image from a stub app, mounts it and
reads its `.DS_Store` with `ds-store` and `mac-alias`. It asserts the window
size, icon positions, background alias, icon view settings and the
`Applications` symlink. It needs macOS, `uv`, `diskutil` (to mount the image)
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

### The update archive's signature

An installed app updates by downloading `Torchsnap.app.tar.gz`, decoding
the feed's `signature` and the pinned public key, verifying the archive
bytes and then reading the `version:` field of the signature's trusted
comment (`tauri-plugin-updater` 2.14.1, `updater.rs` `verify_signature`
and `verify_signed_version`). The signature uses the prehashed algorithm
`ED` and the trusted comment `timestamp:<unix>`, `file:<name>` and
`version:<semver>`, separated by tabs. `tauri build` or `tauri signer
sign` used to make it, which kept `@tauri-apps/cli` and a `bun install`
on the release host for one command and needed the key text in
`TAURI_SIGNING_PRIVATE_KEY`.

`tools/sign-update` (crate `torchsnap-sign-update`, a member of the root
workspace) signs the archive with the `minisign` crate, which is also
what the Tauri CLI uses. It is called with `--key-file`, `--version`,
`--file` and `--pubkey-file` and writes `<file>.sig`:

- The key file is the Tauri key format (base64 of the encrypted minisign
  secret key). Plain minisign key text is accepted as well.
- The password comes from the environment only, from
  `TORCHSNAP_UPDATER_KEY_PASSWORD`. There is no password flag. The tool starts no child process, so the
  key and the password never enter another process's environment.
- The signature is prehashed (`ED`), with the untrusted comment
  `signature from tauri secret key` and the trusted comment
  `timestamp:<unix>` TAB `file:<basename>` TAB `version:<version>`. The
  `.sig` holds the base64 of the whole signature file, the form the feed
  expects.
- Before it writes the `.sig`, the tool verifies the signature the way
  the updater does: with `minisign-verify` against the public key file,
  then the `version:` field against `--version`. On failure it writes no
  file and leaves an existing `.sig` as it is.
- Errors name the file path and the class of failure. They contain
  neither the password nor any key text.

`tools/release-feed` reads the public key from a file (`--pubkey-file`)
and writes the top-level `min_macos` from `--min-macos`. Release entries
carry no `min_macos` of their own. It already refuses a signature made
with another key or for another version, so a wrong signature fails the
release before anything ships.

The tests sign with throwaway keys only. A key made once by the real
`tauri signer generate` is checked in as a fixture. It shows that a
Tauri-generated encrypted key loads, and a signature made by `tauri
signer sign` with it passes the tool's verifier and has the same shape as
the tool's own output. The tool and the updater verify with different
crates (`minisign` signs, `minisign-verify` checks), so a format drift
shows up in the tool's own tests and in its self-check.

### The macOS minimum

An installed Torchsnap 0.16 cannot decline an update by the Mac's macOS
version: the check request carries no OS version and the updater never
inspects the archive for one (ADR 25). Torchsnap ships for arm64 only,
and no Apple silicon Mac runs a macOS older than 11.0. Zed's GPUI builds
its Apple platform code for macOS 12: `crates/gpui_apple/build.rs` passes
`-mmacosx-version-min=12.0`, and Zed's `.cargo/config.toml` sets
`MACOSX_DEPLOYMENT_TARGET` to `12.0`.

`packaging/macos/min-macos` holds the minimum, one line (`12.0`). It
feeds:

- `MACOSX_DEPLOYMENT_TARGET` of the build: `.cargo/config.toml` carries
  the same value, and a test fails when the two differ,
- `LSMinimumSystemVersion` in the Info.plist, rendered by
  `tools/bundle-app`,
- `min_macos` in `release.json`,
- `tools/verify-bundle`, which fails when the binary's minos, the plist
  and the file disagree.

The asset catalog stays compiled for 10.13 (ADR 29). A release whose
`min_macos` is above the running macOS is `Unsupported` and never offered
(ADR 25).

## Consequences

- The Info.plist is a template in the repository, not generated. A key the
  Tauri bundler used to add must be added to the template.
- A runtime file that is not in the manifest is not in the bundle. A path the
  code asks for and that is not in `required-resources.txt` is not checked.
- The release host needs no Tauri CLI and no `bun install` to sign. The
  key file path replaces the key text in the environment.
- A Mac on macOS 11 gets no update to a release built with the 12.0
  minimum: the feed check reports the release as `Unsupported` (ADR 25).
- Raising the macOS minimum is one edit of `packaging/macos/min-macos`
  plus the same value in `.cargo/config.toml`. The checks name whichever
  of the three numbers lags. Symbol-level availability of the system
  frameworks is not measured, only the binary's declared minimum.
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
