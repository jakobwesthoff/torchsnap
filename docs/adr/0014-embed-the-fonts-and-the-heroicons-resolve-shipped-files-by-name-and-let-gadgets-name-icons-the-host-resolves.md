# 14. Embed the fonts and the Heroicons, resolve shipped files by name and let gadgets name icons the host resolves

Date: 2026-04-05

## Status

Accepted

Amended by [16. Give the gadget API its shape and name the manifest ids and permissions](0016-give-the-gadget-api-its-shape-and-name-the-manifest-ids-and-permissions.md): the permission to show application icons is named `app-icons`.

Amended by [27. Deliver the mascot set from torchsnap-mascot, keep it in assets/mascot, ship it as a stored zip and draw the mascot when the launcher opens](0027-deliver-the-mascot-set-from-torchsnap-mascot-keep-it-in-assets-mascot-ship-it-as-a-stored-zip-and-draw-the-mascot-when-the-launcher-opens.md): the mascot set lies in `assets/mascot/` and ships as one file, `mascots.pack`.

Amended by [65. Find the resources of a Linux install in share/torchsnap next to bin, ship the emoji font there and branch for macOS and Linux only](0065-find-the-resources-of-a-linux-install-in-share-torchsnap-next-to-bin-ship-the-emoji-font-there-and-branch-for-macos-and-linux-only.md): Linux finds the shipped files in `share/torchsnap` next to `bin`, an emoji font among them.

Amended by [94. Keep the list of the macOS bundle's resources in the packaging file alone](0094-keep-the-list-of-the-macos-bundle-s-resources-in-the-packaging-file-alone.md): `REQUIRED_RESOURCES` is gone, and `required-resources.txt` alone lists the files of the macOS bundle.

Amended by [96. Name where an icon comes from by its type on the wire, in the manifest and in the host](0096-name-where-an-icon-comes-from-by-its-type-on-the-wire-in-the-manifest-and-in-the-host.md): each origin of an icon has a type of its own, and the `torchsnap-favicon://` form is gone.

## Context

The GPUI build read its fonts and icons from `crates/torchsnap-ui/assets/`
through `env!("CARGO_MANIFEST_DIR")`, and its mascot set and bundled
gadgets from the checkout. A release binary therefore carried the path of the
machine that built it, which `tools/verify-bundle --check-paths` rejects
(ADR 0024), and it needed the checkout to start.

Key caps, code in Markdown and the console's rows, header and key hints
were set in Menlo, a system font looked up by name. The pixel-exact
screenshot references contained that text, so they depended on the macOS
installation that drew them.

## Decision

- Inter is embedded with `include_bytes!` in `torchsnap-ui`: Regular,
  Medium, SemiBold, Italic and SemiBold Italic (`FONT_FACES`). The
  Heroicons are embedded too: `crates/torchsnap-ui/build.rs` writes a
  sorted table of one `include_bytes!` per SVG, and `HeroIconAssets`
  answers `heroicons/<name>.svg` from it by binary search. A name that is
  not in the table loads nothing, so no gadget-supplied name reaches the
  file system. No system font stands in when the embedded faces load.
- Geist Mono 1.9.0 is embedded next to Inter (`MONO_FONT_FACES`):
  Regular, SemiBold, Italic and SemiBold Italic, the release's
  `GeistMono/ttf/` files unmodified (609 KB). `MONO_FONT_FAMILY` is
  `Geist Mono`, and `theme.fonts.mono` carries it. Menlo is not named in
  source. The Inter and the Geist Mono faces are registered by two
  separate `add_fonts` calls in `load_fonts`, so a failing Geist Mono
  file leaves Inter registered.
- Geist Mono is under the SIL Open Font License 1.1 (Copyright 2024 The
  Geist Project Authors, no Reserved Font Name). The release's `OFL.txt`
  is `crates/torchsnap-ui/assets/fonts/GeistMono-OFL.txt`. The bundle ships
  it as `licenses/GeistMono-OFL.txt`, `THIRD-PARTY-NOTICES` names the files,
  and `ACKNOWLEDGEMENTS.txt` has a section for it between Inter and the
  Heroicons.
- The platform crate's `Resources` finds shipped files by `ResourceName`
  (`Mascots`, `Gadgets`, `Acknowledgements`). The macOS implementation
  looks in this order: the directory `TORCHSNAP_RESOURCE_DIR` names, the
  `Contents/Resources` of the bundle the running binary sits in, and in debug
  builds only the checkout (`TORCHSNAP_REPO_ROOT`, else the checkout the crate
  was built from). A release build has no checkout fallback, so it embeds no
  checkout path.
- Each name has a bundle path and a checkout path: `Mascots` is
  `mascots.pack` and `assets/mascot` (ADR 27), `Gadgets` is `gadgets` and
  `target/bundled-gadgets`.
- `REQUIRED_RESOURCES` in the platform crate equals
  `packaging/macos/required-resources.txt`, and a test compares them.

**Gadgets name an icon, and the host resolves it.** An icon of an entry or of
an `icon` primitive is one of `hero_icon` (the name of an embedded Heroicon),
`data_url`, `asset_icon` (a path relative to the gadget's root, or a
`torchsnap-favicon://` reference the host handed out), `emoji` and
`app_icon` (a platform application identifier, on macOS a bundle identifier).
A gadget's own icon in its manifest is `heroicons:<name>` or the path of an
image in the archive. No gadget names a component or a file outside its
archive. A gadget holding `permissions.app-icons` can show an installed
application's icon: `AppIconResolver` finds the application's location through
`AppLookup`, asks the shared `IconCache` for the icon and extracts one only on
a cold miss or after the application changed on disk. The cache scopes the
file to the gadget that asked. Without the permission, or without a lookup,
no identifier resolves.

## Consequences

- A release binary needs neither fonts nor icons next to it, and starts with
  no checkout.
- A debug build run outside a bundle loads the gadgets under `gadgets/`
  of the checkout it was built from through the dev root of
  `enumerate_search_roots`, and the gadgets below
  `TORCHSNAP_RESOURCE_DIR/gadgets` through the system root when that
  variable is set. The dev root exists only in debug builds and only when
  the directory exists.
- A new icon is a new SVG in
  `crates/torchsnap-ui/assets/heroicons/` and needs no table edit.
  Adding a font weight means adding a face to `FONT_FACES` or
  `MONO_FONT_FACES`.
- A runtime file the app asks for gets a `ResourceName`, a line in
  `packaging/macos/resources.manifest` and one in `required-resources.txt`
  with its entry in `REQUIRED_RESOURCES`.
- Every reference PNG with monospace text was regenerated with the
  embedded font.
