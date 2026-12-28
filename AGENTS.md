# Torchsnap: project rules

## Workflow

- Run `just fullcycle` before code changes land on `main`. On a work
  branch, a commit whose change stays inside one or a few crates and
  changes no behaviour elsewhere may run only `just fmt-check` plus
  clippy and the tests of the crates it touches. The full run comes at
  least once before the branch lands, and after any step that touches
  many crates, `Cargo.lock`, a visual reference or shared test support.
- Every user-visible change gets a `CHANGELOG.md` entry under
  `[Unreleased]` (Keep a Changelog: `Added`, `Changed`, `Removed`,
  `Fixed`).

## Tests and quality gates

- Work that starts from `main` needs no full run before the first
  change, as every code change there has passed `just fullcycle`. Run
  it once first when you start from a branch whose last full run you
  don't know, or on a machine or toolchain that has not built this
  repository before. If it fails, tell the user what fails and propose
  fixing it before starting the other work.
- When a test fails that your change should not touch, run that test on
  the commit you started from before you look for the cause.
- Every piece of code you touch gets thorough test coverage, edited code
  as much as new code. Cover the behavior of each changed path,
  including its error and edge cases, not just the happy path.
  A test double (a fake of the operating system, a mock of a port) gets
  tests only for the rules it takes over from the real code, such as a
  hotkey pause or a mount match. It gets none for recording a call or
  returning what a test chose, as the tests that use it cover that.
- Work test-first. For a bug, write a regression test that reproduces
  it, run it and see it fail, then fix the code until it passes.
- Keep every quality gate green on `main`: `just fmt-check`,
  `just lint`, `just test`. Clippy runs with
  `-D warnings`, so a clippy warning is a failure. Fix it rather than
  silencing it with `#[allow]`.
- The crates of the root workspace keep their direction (ADR 0033):
  `crates/torchsnap-architecture/` checks which crate may
  depend on which and which modules of the app may name which.
- `docs/development.md` lists the lints, the environment variables, how
  to add a dependency or a runtime file, the platform and bridge
  patterns, the visual and control tests and the accessibility rules.

## Todos

- `todos/` is an ntropy vault; its `README.md` lists the components and
  tags. File, update and close todos through the `ntropy-todos` skill,
  never by writing files into `todos/all-notes/` by hand. Code comments
  and docs cite a todo by its current filename without a path
  (`<ULID>-<slug>.md`); a retitle renames the file, so update those
  citations with it.
- Once a todo is implemented, delete it and deal with every reference
  to it (find them with
  `rg -i <ulid> . ../torchsnap-docs ../torchsnap-web`). If a
  referencing file needs information from the todo, copy just that part
  into it, compact and precise.
- After a large work package is done, have Sonnet or Haiku agents
  (choose per scan) check all todos for work that is already done.
  Delete todos that are fully done and rewrite partly done ones so they
  cover only the remaining work.
- A todo cites a branch only if it is on GitHub, where every reader of
  the repository can reach it, never one that is local or only on the
  private mirror. It cites no paths outside the repository (no logbooks,
  scratch directories or `/tmp`). Prototype code a todo needs goes into
  the todo as an asset (patch files added with `ntropy asset add`),
  unless a branch on GitHub is worth keeping for it.

## License headers

Every source file starts with the MPL-2.0 header, after a shebang line if
there is one. Add it to any source file that lacks it.

Rust:
```
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
```

Shell and Python scripts, `Justfile`, `.just`:
```
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.
```

SQL:
```
-- This Source Code Form is subject to the terms of the Mozilla Public
-- License, v. 2.0. If a copy of the MPL was not distributed with this
-- file, You can obtain one at https://mozilla.org/MPL/2.0/.
```

WIT: same text with `///` prefix.

No header: `.json`, `.toml`, `.lock`, `.md`, images, other non-source
config.

## Gadgets

- Build with plain `cargo build --release` in `gadgets/`;
  `gadgets/.cargo/config.toml` sets the default target `wasm32-wasip2`.
  `cargo-component` is not used; do not add it or recipes that need it.
- `wit_bindgen::generate!` lives in `gadgets/gadget-sdk/`. Gadgets use
  `use torchsnap_gadget_sdk::prelude::*;` and `define_gadget!(MyGadget)`.
- Only ids listed in `gadgets/bundled.toml` ship in the app. Unlisted
  gadgets under `gadgets/<id>/` still load in debug builds (ADR 0018).
- SQLite files use the `.sqlite3` extension (ADR 0010).
- A gadget has no `frontend/` folder and no TypeScript SDK. The
  `[frontend]` tables of a manifest are ignored (ADR 0035).

## Mascots

- The mascot set is made in the torchsnap-mascot repository. Its export
  writes `assets/mascot/*.webp`, `assets/mascot/mascots.json` and
  `assets/mascot/mascot-groups.json` here; never edit them by hand. New
  or changed mascots, groups, occasions, sizes, alt texts and ground
  anchors are changed there and exported again. The export is not the
  source of `assets/mascot/timezone-coordinates.json`: `just
  asset-timezone-data` generates it locally from the system's
  `zone.tab`.
- The bundle holds the set as one stored zip, `mascots.pack`, built by
  `just stage-mascot-pack` (`tools/build-mascot-pack`) from
  `assets/mascot/`; it is a build output and is not tracked (ADR 27).
  The app reads mascot files through `torchsnap_platform::MascotStore`,
  which opens the pack or, in debug builds outside a bundle, the
  `assets/mascot/` directory. A new mascot file type that the app reads
  must be added to `tools/build-mascot-pack` and to the pack check in
  `tools/verify-bundle`.
- `crates/torchsnap-app/src/mascot/pools.rs` builds the pools from each
  mascot's `group` and `occasions`, the groups' `seasonal` flag and
  `assets/mascot/occasions.json` (order, condition name and share per
  occasion); `selection.rs` draws a character, then one of its
  variants, by each mascot's `character` (ADR 28, 27). A new
  seasonal group needs an entry in `occasions.json`, a new kind of
  timing a condition in `conditions.rs`. `place` in
  `crates/torchsnap-app/src/shared/launcher_parts/mascot.rs` places a
  mascot by its `ground_anchor`.

## App icon

- The app icon is a candidate of `assets/app-icon/` (README there),
  named by `app_icon` in `just/assets.just` (ADR 29). After changing the
  candidate or its document, run `just app-icon-compile` (needs Xcode
  with Icon Composer) and commit `assets/app-icon/compiled/`; never edit
  those files or the candidates' generated files by hand.

## Asset files

- Outputs of tools whose version the repository pins (`Cargo.lock`)
  are built, not tracked; outputs of unpinned tools (macOS
  built-ins, Xcode, Homebrew tools, image models) are tracked with their
  sources (ADR 30). A guideline, decided per case.
- The DMG background is `assets/dmg-background/` (README there). After
  changing its picture or scene, run `just dmg-background` and commit
  the files it writes. The repository has no script that calls an image
  model.
- The README banner is `assets/readme-banner/` (README there). After
  changing its layout or a picture it uses, run `just readme-banner` and
  commit the result.
- Provenance in tracked files carries dates only, no times of day.

## Dependencies

- Check the licence of a dependency before adding it and before every
  update of it, for the exact version that lands, together with the
  dependencies it pulls in. A new release can change the licence:
  `evalexpr` went from MIT to AGPL-3.0-only with 12.0.0. This covers
  crates and the dependencies of gadgets.
- Read the licence from `cargo metadata` (`license` field) or the
  package's `LICENSE` file, not from the latest release's page.
- Permissive licences that allow shipping the app under MPL-2.0 (MIT,
  Apache-2.0, BSD, ISC, Zlib, MPL-2.0 and the like) are fine. GPL, LGPL,
  AGPL, other copyleft licences and packages without a licence need the
  maintainer's decision before they are added.

## ADRs

Record decisions in `docs/adr/`:

- Create: `EDITOR=true adrs new "<title>"`, then fill Context, Decision,
  Consequences and set Status to `Accepted`.
- Link changed ADRs both ways, below the status: `Amends [N. Title](file)`
  in the new one, `Amended by [N. Title](file)` in the old one.
- Record only what was decided; no invented rationale.

## Releases and signing

- `just bundle` builds the release binary and assembles
  `target/bundle/Torchsnap.app`. The bundle is unsigned until
  `just signed-bundle` runs, so lldb can attach to it (ADR 0024).
- `just signed-bundle` signs with `APPLE_SIGNING_IDENTITY` (default `-`,
  ad-hoc), the hardened runtime and the entitlements in
  `packaging/macos/Entitlements.plist` (ADR 0017). `just notarized-bundle`
  and the DMG notarization of `just signed-dmg` go through
  `tools/notarize`; it submits nothing for an ad-hoc identity or
  without credentials (ADR 0024). Variables and checks: `docs/releasing.md`,
  "Signing macOS builds".
- `tools/build-dmg` builds the DMG with dmgbuild (ADR 0024). The layout
  is `packaging/macos/dmg-settings.py`.
- `packaging/macos/min-macos` is the one source of the minimum macOS: the
  build's deployment target, `LSMinimumSystemVersion` and the feed's
  `min_macos` (ADR 0024).
- The release commit runs `just api-snapshot` and commits the gadget API
  copy in `gadgets/released-api/` (its README, "Changing the gadget API");
  `release-build` refuses a copy that differs from the live contract and
  checks the live contract against the copy the previous tag shipped.
- Each release ships one arm64 DMG uploaded as `Torchsnap.dmg`; the
  bundle is `Torchsnap.app`, identifier `app.torchsnap` (ADR 0024).
- Releases are made locally with `just release-build <version>` and
  `just release-publish <version>`, never from CI; no signing secrets in
  GitHub (ADR 0024, `docs/releasing.md`). `release-build` stages in
  `target/release-dist`.
- The version of a release lives in `crates/torchsnap-app/Cargo.toml`
  and its `Cargo.lock` entry; `just release-check-version <version>`
  checks both.
- Next to the DMG, a release uploads the update archive
  `Torchsnap.app.tar.gz`, its `.sig` and `release.json`, the update
  feed written by `tools/release-feed`. torchsnap.app serves the latest
  `release.json` as `/updates/latest.json` (ADR 0025). The archive is
  signed with `torchsnap-sign-update` (ADR 0024) and checked with the
  app's hidden `--verify-update` mode; `docs/releasing.md`, "The update
  archive and the feed", has the commands.
- Release order (`docs/releasing.md`, "Making a release"): version bump and CHANGELOG
  section committed and pushed, `release-build`, the maintainer tries
  the DMG, `release-publish`, torchsnap-docs and torchsnap-web `main`
  fast-forwarded to `next` and pushed (not for a pre-release), then check
  `https://torchsnap.app/updates/latest.json`, then merge the cask bump
  in `jakobwesthoff/homebrew-tap` (not for a pre-release).
- Docs and website changes for unreleased work go to the `next` branch
  of torchsnap-docs or torchsnap-web, never their `main`
  (torchsnap-docs ADR 0003, torchsnap-web ADR 0007).
- From `release-build` until `release-publish` has finished, change
  nothing in the main checkout: `release-build` refuses a build that
  changed tracked files, and `release-publish` refuses when `HEAD`
  moved. Prepare other changes in a worktree and merge them afterwards.
- Run `release-build` with the sandbox disabled; notarization and code
  signing timestamps need Apple's servers.
- Never print or read the updater key or its password
  (`TORCHSNAP_UPDATER_KEY_PATH` and `TORCHSNAP_UPDATER_KEY_PASSWORD` in
  `release.env`);
  `release-build` loads the file through `tools/with-release-env` for the
  steps that need it and passes the key by path.
- Everyday builds make no update archive. `tools/update-rehearsal` tries
  an update on this Mac with a throwaway key and a feed on 127.0.0.1; it
  needs a build with the `test-update-trust` feature, which no release
  recipe enables (ADR 0025). `TORCHSNAP_UPDATE_INTERVAL` (seconds)
  replaces the 24 hours between automatic update checks.
  `TORCHSNAP_UPDATE_FEED` points an installed
  build at another https feed; start the app with
  `open --env TORCHSNAP_UPDATE_FEED=<url>`, since `launchctl setenv`
  does not reach apps opened from Finder.
