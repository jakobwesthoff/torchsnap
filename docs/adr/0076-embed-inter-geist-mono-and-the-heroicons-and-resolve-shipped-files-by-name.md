# 76. Embed Inter, Geist Mono and the Heroicons and resolve shipped files by name

Date: 2026-11-17

## Status

Accepted

Amends [27. Use string-based icon identifiers instead of React component references](0027-use-string-based-icon-identifiers-instead-of-react-component-references.md)

Amended by [81. Keep the mascot set in assets/mascot, ship it as a stored zip and draw the mascot when the launcher opens](0081-keep-the-mascot-set-in-assets-mascot-ship-it-as-a-stored-zip-and-draw-the-mascot-when-the-launcher-opens.md)

## Context

The GPUI build read its fonts and icons from `crates/torchsnap-ui/assets/`
through `env!("CARGO_MANIFEST_DIR")`, and its mascot set and bundled
gadgets from the checkout. A release binary therefore carried the path of the
machine that built it, which `tools/verify-bundle --check-paths` rejects
(ADR 0080), and it needed the checkout to start.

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
  `mascots.pack` and `assets/mascot` (ADR 81), `Gadgets` is `gadgets` and
  `target/bundled-gadgets`.
- `REQUIRED_RESOURCES` in the platform crate equals
  `packaging/macos/required-resources.txt`, and a test compares them.

Gadget icons resolve every prefix of ADR 27: `heroicons:` to an embedded
Heroicon, `emoji:` to the character, `data:` to the inline image and
`asset:` to an image file of the archive.

## Consequences

- A release binary needs neither fonts nor icons next to it, and starts with
  no checkout.
- A debug build run outside a bundle loads the gadgets under `gadgets/`
  of the checkout it was built from through the dev root of
  `enumerate_search_roots`, and the gadgets below
  `TORCHSNAP_RESOURCE_DIR/gadgets` through the system root when that
  variable is set. The dev root exists only in debug builds and only when
  the directory exists.
- A new icon is a new SVG in `assets/heroicons/` and needs no table edit.
  Adding a font weight means adding a face to `FONT_FACES` or
  `MONO_FONT_FACES`.
- A runtime file the app asks for gets a `ResourceName`, a line in
  `packaging/macos/resources.manifest` and one in `required-resources.txt`
  with its entry in `REQUIRED_RESOURCES`.
- Every reference PNG with monospace text was regenerated with the
  embedded font.
