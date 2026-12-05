# 76. Embed Inter and the Heroicons and resolve shipped files by name

Date: 2026-11-15

## Status

Accepted

Amends [27. Use string-based icon identifiers instead of React component references](0027-use-string-based-icon-identifiers-instead-of-react-component-references.md)

Amended by [92. Ship the mascots as one stored zip archive](0092-ship-the-mascots-as-one-stored-zip-archive.md)

Amended by [105. Embed Geist Mono](0105-embed-geist-mono.md)

## Context

The GPUI build read its fonts and icons from `crates/torchsnap-ui/assets/`
through `env!("CARGO_MANIFEST_DIR")`, and its mascot export and bundled
gadgets from the checkout. A release binary therefore carried the path of the
machine that built it, which `tools/verify-bundle --check-paths` rejects
(ADR 0080), and it needed the checkout to start.

## Decision

- Inter Regular (400) and SemiBold (600), the only weights the windows use,
  are embedded with `include_bytes!` in `torchsnap-ui`. The Heroicons are
  embedded too: `crates/torchsnap-ui/build.rs` writes a sorted table of one
  `include_bytes!` per SVG, and `HeroIconAssets` answers `heroicons/<name>.svg`
  from it by binary search. A name that is not in the table loads nothing, so
  no gadget-supplied name reaches the file system. No system font stands in
  when the embedded faces load.
- The platform crate's `Resources` finds shipped files by `ResourceName`
  (`MascotImages`, `MascotDerived`, `Gadgets`). The macOS implementation
  looks in this order: the directory `TORCHSNAP_RESOURCE_DIR` names, the
  `Contents/Resources` of the bundle the running binary sits in, and in debug
  builds only the checkout (`TORCHSNAP_REPO_ROOT`, else the checkout the crate
  was built from). A release build has no checkout fallback, so it embeds no
  checkout path.
- Each name has a bundle path (`mascot/images`, `mascot/derived`, `gadgets`)
  and a checkout path (`public/images/mascot`, `src/derived`,
  `target/bundled-gadgets`). The two mascot checkout paths stay where the React
  build reads them until the mascot move changes them to `assets/mascot/`.
- `REQUIRED_RESOURCES` in the platform crate equals
  `packaging/macos/required-resources.txt`, and a test compares them.
- The mascot export is read from the resolver's directories. The app reads
  `mascots.json` and `mascot-groups.json` from `mascot/derived/` and the WebP
  files from `mascot/images/`.

Gadget icons resolve every prefix of ADR 27: `heroicons:` to an embedded
Heroicon, `emoji:` to the character, `data:` to the inline image and
`asset:` to an image file of the archive.

## Consequences

- A release binary needs neither fonts nor icons next to it, and starts with
  no checkout.
- A debug build run outside a bundle no longer loads the gadgets of the Tauri
  bundle built in the same checkout. It loads the gadgets under `gadgets/`
  through the dev root of the gadget discovery, or those below
  `TORCHSNAP_RESOURCE_DIR`.
- A new icon is a new SVG in `assets/heroicons/` and needs no table edit.
  Adding a font weight means adding a face to `FONT_FACES`.
- A runtime file the app asks for gets a `ResourceName`, a line in
  `packaging/macos/resources.manifest` and one in `required-resources.txt`
  with its entry in `REQUIRED_RESOURCES`.
