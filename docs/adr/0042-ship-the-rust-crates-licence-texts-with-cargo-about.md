# 42. Ship the Rust crates' licence texts with cargo-about

Date: 2026-11-17

## Status

Accepted

Amended by [70. Release Linux as an AppImage and a tarball built in a Debian 12 container and published with the Mac release](0070-release-linux-as-an-appimage-and-a-tarball-built-in-a-debian-12-container-and-published-with-the-mac-release.md): the licences are collected for the system the build is for, and the emoji font's licence is included on every platform.

Amended by [94. Keep the list of the macOS bundle's resources in the packaging file alone](0094-keep-the-list-of-the-macos-bundle-s-resources-in-the-packaging-file-alone.md): `REQUIRED_RESOURCES` is gone, and `required-resources.txt` alone lists the licence files.

## Context

MIT, BSD, Apache-2.0 and similar licences ask for their copyright and
permission text to travel with binary copies. The bundle carried the
notices for what the repository holds itself (`THIRD-PARTY-NOTICES`, the
Inter, Geist Mono and Heroicons licences) but not the texts of the Rust crates linked
into `torchsnap` or compiled into the bundled gadgets. The graph read
with `cargo metadata --locked --filter-platform aarch64-apple-darwin` on
2026-11-17 had 573 packages and about 40 licence strings, none of them GPL,
LGPL or AGPL.

cargo-about 0.9.3 is licensed `MIT OR Apache-2.0` (crates.io). It is
installed with `cargo install`, so it is not part of the shipped code,
and its own dependency graph has one `MIT OR Apache-2.0 OR
LGPL-2.1-or-later` crate, which is usable under its MIT option.

## Decision

- `just stage-rust-licences` runs `tools/generate-licences` as part of
  `bundle-resources`, the private recipe of the resources a bundle takes
  besides the binary, which `bundle` and `bundle-smoke` list as their
  dependency, so the licence texts are collected before the bundle build.
  It runs cargo-about for the app crate on the host target of the build
  (`--app-target` names another) and for the `gadgets/` workspace
  (`wasm32-wasip2`) and writes one file, `target/licences/rust-crates.txt`.
  The manifest ships it as `Contents/Resources/licenses/Rust-crates.txt`
  and `required-resources.txt` and `REQUIRED_RESOURCES` list it.
- It runs `cargo fetch --locked` for the root workspace and for
  `gadgets/` first. The cargo-about runs are offline and read the licence
  texts from the cargo registry the fetch filled. The fetch takes every
  platform's crates, which cargo-about reads before it filters by target.
- The file is built, not tracked (ADR 30). It is a function of the two
  `Cargo.lock` files, `packaging/licences/` and the cargo-about version in
  `packaging/licences/cargo-about-version`.
- `packaging/licences/about.toml` holds the allow-list: permissive
  licences that allow shipping the app under MPL-2.0 (MIT, Apache-2.0
  with and without the LLVM exception, MPL-2.0, BSD-2-Clause,
  BSD-3-Clause, ISC, Zlib, CC0-1.0, Unicode-3.0, Unicode-DFS-2016). A crate that
  offers no licence from the list fails the generation and with it the
  bundle, as does a crate without any licence information (`--fail`).
  Adding a licence to the list is the maintainer's decision, as for a new
  dependency in `AGENTS.md`. Dev dependencies are left out, build
  dependencies stay in.
- The pin is a version file, not a lockfile entry: the tool checks
  `cargo about --version` against it and fails with `just
  install-cargo-about`, which runs `cargo install --locked cargo-about
  --features cli --version <pin>`. `just doctor` lists the tool under the
  release requirements.
- `just stage-acknowledgements`, the next part of `bundle-resources`,
  runs `tools/compose-acknowledgements`,
  which joins `THIRD-PARTY-NOTICES`, the Inter licence
  (`crates/torchsnap-ui/assets/fonts/LICENSE.txt`), the Geist Mono licence
  (`GeistMono-OFL.txt` in the same folder, shipped as
  `licenses/GeistMono-OFL.txt`), the Heroicons licence
  (`crates/torchsnap-ui/assets/heroicons/LICENSE`), the Noto Color Emoji
  licence on every platform and `rust-crates.txt` under a short header and one titled
  section each into `target/acknowledgements/ACKNOWLEDGEMENTS.txt`. The
  manifest ships it as `Contents/Resources/ACKNOWLEDGEMENTS.txt`, and
  `required-resources.txt` and `REQUIRED_RESOURCES` list it. The separate
  licence files stay in the bundle. Settings, General has an
  "Acknowledgements" link that opens the file through the opener port, in
  the default viewer. Rejected: a folder opened in Finder and a page
  inside the app.
- Every workspace crate, gadgets included, declares `license =
  "MPL-2.0"`.

## Consequences

- A dependency update that brings an unlisted licence stops the bundle,
  before the release build, until the maintainer decides. `just
  bundle-smoke` in `just fullcycle` finds it earlier.
- On a cold cargo registry the fetch downloads the crates before the
  build would; on a warm one it is a no-op.
- `ACKNOWLEDGEMENTS.txt` repeats the text of the separate files, about
  0.5 MB more in the bundle.
- The file is about 0.5 MB with one section per distinct licence text
  and the crates that use it.
- A new gadget under `gadgets/` has to declare a licence on the list.
- A bundle build needs cargo-about 0.9.3 installed, besides the existing
  release tools.
