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
A spike assembled, ad-hoc signed and verified a bundle with about 25 lines of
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
images and the derived JSON files come from `assets/mascot/` (ADR 81). The
tracked document icon is `assets/document-icon/gadget-document.icns` (ADR 61).
`packaging/macos/required-resources.txt` lists every path the app asks the
resource resolver for, and `tools/verify-bundle` checks each of them in a built
bundle.

`tools/verify-bundle` also checks the plist, that the executable is arm64 only
and its minimum macOS version agrees with the plist and
`packaging/macos/min-macos` (ADR 88), that no `._*` file is in the bundle, and
with `--signed` and `--stapled` the signature, the hardened runtime, the two
entitlements of ADR 46 and the notarization ticket.

The release binary is built with a target directory outside the home directory
and with `--remap-path-prefix` for the home directory and the checkout.
`tools/verify-bundle --check-paths` fails when the binary's strings still hold
a path below either, except for a prefix listed in
`packaging/macos/path-allowlist.txt`, and when they hold
`TORCHSNAP_UPDATE_PUBKEY`, the mark of a build with `test-update-trust`
(ADR 89).

Signing is a separate step with the hardened runtime and the entitlements of
ADR 46 (`just sign-bundle`), then notarization of the app and stapling
(`just notarize-app`), and the DMG built from the stapled app. `just bundle`
leaves the bundle unsigned (ADR 47).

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
- The release build writes into `/private/tmp`, which the system empties from
  time to time. The next release build then compiles everything again.
