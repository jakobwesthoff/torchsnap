# Torchsnap

**Light. Find. Launch.**

Strike a key, light the way. A cross-platform, keyboard-driven launcher
with sandboxed WebAssembly Gadgets.

Torchsnap is a Tauri 2 desktop application (Rust host, React + Vite
frontend) with a sandboxed WebAssembly gadget system. Gadgets are
WASM components targeting `wasm32-wasip2`, distributed as
single-file `.torchsnap` archives. The host (`src-tauri/`) loads them
at runtime via `wasmtime`, mediates every host capability through a
manifest-declared permission model, and streams search results into
the launcher UI.

The primary supported platform today is macOS.

## Installing gadgets

Third-party gadgets ship as `.torchsnap` files, single-file archives
you can hand-share. Open one in Torchsnap to install it: double-click
it in Finder, drop it on **Settings → Gadgets** (or use **Choose a
file…** there), or pass its path to the binary on the command line.
Torchsnap then shows a review with the gadget's details and every
permission it declares. Nothing is installed until you confirm.

Installs, updates and uninstalls take effect after a restart. Until
then the Gadgets list shows each pending change with an **Undo**
button, and a bar above the list offers **Restart now**.

Installed user gadgets live under
`<app_data_dir>/gadgets/<id>.torchsnap` and their host-managed state
(SQLite databases, caches) under `<app_data_dir>/gadget-home/<id>/`.
Installing another version of a gadget replaces the archive and keeps
that state. Uninstalling deletes both on the next start.

Gadgets bundled with the app (like the calculator) cannot be
uninstalled. They are upgraded along with Torchsnap itself.

[Installing Gadgets](https://docs.torchsnap.app/start/gadgets/installing/)
in the user documentation covers the review, updates and uninstalling
in detail.

## Developing gadgets

See [`docs/api/gadget-development.md`](docs/api/gadget-development.md)
for the gadget author guide: the WIT interface, manifest format,
discovery rules, and packaging instructions.

For the host-side architecture (component model, lifecycle, search
dispatch, host capabilities, frontend integration), start with
[`docs/Gadget-Architecture/01-overview.md`](docs/Gadget-Architecture/01-overview.md).
Design rationale for individual subsystems lives in
[`docs/adr/`](docs/adr/).

## Setting up a fresh checkout

1. Install [`just`](https://github.com/casey/just), then run
   `just doctor`. It checks the external tools the recipes need,
   among them rustup, bun, jq, shellcheck, zip, wasm-tools,
   ImageMagick and curl, and lists how to install the missing ones.
2. Run `just install`. It generates the gitignored assets the build
   reads (app and tray icons, timezone data, and the
   DuckDuckGo bang database, which it downloads), runs `bun install`
   for the host and every gadget frontend, and fetches the crates of
   `src-tauri/` and `gadgets/`. The time-zone table
   `assets/mascot/timezone-coordinates.json` comes from the system's
   `zone.tab` through `just asset-timezone-data`; the mascot export
   from torchsnap-mascot does not write it.
3. Run `just fullcycle` to confirm the checkout passes every quality
   gate.
4. Run `just start` to launch the app in development mode.

`rust-toolchain.toml` pins the Rust release together with the
`wasm32-wasip2` target, clippy and rustfmt. rustup installs them the
first time `cargo` runs in the repository.

No gadget has to be staged before the host compiles. `src-tauri/build.rs`
creates an empty `target/bundled-gadgets/` if needed, and
`just build` stages the bundled gadgets itself.

## Building from source

Torchsnap uses [`just`](https://github.com/casey/just) as its task
runner and [`bun`](https://bun.sh) for the frontend. Gadgets are
built with plain `cargo build --release` against the
`wasm32-wasip2` target — `cargo-component` is **not** used. WIT
inspection and formatting use `wasm-tools`.

Common recipes (run `just --list` for the full set):

- `just build --release` — release build. Stages whitelisted
  gadgets from `gadgets/bundled.toml` into `target/bundled-gadgets/`,
  builds every in-tree gadget, then runs `tauri build`.
- `just build` — the same flow as a debug build
  (`tauri build --debug`). Debug is the default. On macOS it makes
  `Torchsnap.app` but no DMG (`--bundles app`); with `--sign` it makes
  the DMG too, since `just notarize-dmg` needs it.
- `just build --release --sign` — release build with a code-signed
  macOS bundle; see [Signing macOS builds](#signing-macos-builds).
- `just build-gadget <name>` — rebuild a single gadget under
  `gadgets/<name>/` and repackage it as `<name>.torchsnap`.
- `just check-gadgets` / `just check-wit` — fast workspace and WIT
  validation.
- `just coverage`: runs the root workspace (core, platform, ui, app),
  `src-tauri/` and frontend test suites with coverage and writes HTML
  and `lcov.info` reports to `target/coverage/crates/`,
  `target/coverage/tauri/` and `target/coverage/frontend/`
  (`just coverage-crates`, `just coverage-tauri` and
  `just coverage-frontend` run one each).
  The Rust side needs cargo-llvm-cov and rustup's `llvm-tools`;
  `just doctor` checks for both.

The repo-root `target/` directory is owned by the bundled-gadget
staging flow and is gitignored. Cargo's own build outputs go to
`src-tauri/target/` (host) and `gadgets/target/` (gadget
workspace).

`.cargo/config.toml` sets `MACOSX_DEPLOYMENT_TARGET` to
`bundle.macOS.minimumSystemVersion` from `src-tauri/tauri.conf.json`,
the value `tauri build` gives cargo. Plain `cargo`, `just start` and
`just build` therefore build with the same environment, and switching
between them does not recompile the crates that build C code. A new
minimum macOS version goes into both files; `just test-tools` checks
that they agree.

A build in which neither the frontend nor a bundled gadget changed does
not recompile the app (ADR 68). `vite build` gives every file in `dist/`
whose content did not change its previous timestamps back, as long as
the build produced the same set of files (`vite/keep-mtimes.ts`), and
`just stage-bundled-gadgets` keeps a staged archive whose content did
not change (`tools/stage-bundled-archives`). Cargo compares timestamps,
so it then finds nothing new to embed.

## Signing macOS builds

`just build` leaves the macOS bundle unsigned unless the environment
sets `APPLE_SIGNING_IDENTITY`. `--sign` sets that variable to `-` (ad-hoc)
when it is not already set, and keeps any identity it finds there. Tauri
then signs the bundle with the hardened runtime and the entitlements in
`src-tauri/Entitlements.plist`, which gadget code needs to run under the
hardened runtime (ADR 0046).

Build anything meant for other people with `--sign`. An unsigned bundle
fails `syspolicy_check distribution` with the fatal error "Code has no
resources but signature indicates they must be present", and macOS
reports a downloaded copy as damaged. Keep local builds unsigned when you
want to attach lldb to the bundled app: lldb cannot attach to a signed
bundle (ADR 0047).

A release build writes `src-tauri/target/release/bundle/macos/Torchsnap.app` and
`src-tauri/target/release/bundle/dmg/Torchsnap_<version>_<arch>.dmg`.

### Ad-hoc signing

```sh
just build --release --sign
```

No Apple account is involved. Users who download the DMG in a browser
still see a Gatekeeper warning on first launch and approve the app once
under System Settings → Privacy & Security → "Open Anyway", which asks
for an administrator password.

### Developer ID signing and notarization

Notarization needs a paid Apple Developer account and a
"Developer ID Application" certificate. With the variables below set,
`just build --release --sign` signs with the Developer ID instead of
ad-hoc, and Tauri notarizes the app and staples the ticket to it. Tauri
only signs the DMG, so the build then runs `just notarize-dmg`, which
notarizes the DMG and staples its ticket as well.

Signing:

| Variable | Value |
| --- | --- |
| `APPLE_SIGNING_IDENTITY` | The certificate's keychain identity, e.g. `Developer ID Application: <Name> (<Team ID>)` |
| `APPLE_CERTIFICATE` | Base64-encoded `.p12` export of the certificate. Only needed where the certificate is not in the keychain, such as CI. |
| `APPLE_CERTIFICATE_PASSWORD` | Password of that `.p12` export |

Notarization, with an App Store Connect API key:

| Variable | Value |
| --- | --- |
| `APPLE_API_ISSUER` | Issuer ID of the key |
| `APPLE_API_KEY` | Key ID |
| `APPLE_API_KEY_PATH` | Path to the downloaded `.p8` key file |

Or with an Apple ID: `APPLE_ID`, `APPLE_PASSWORD` (an app-specific
password) and `APPLE_TEAM_ID`.

### Checking a build

```sh
codesign -dv --entitlements - src-tauri/target/release/bundle/macos/Torchsnap.app
syspolicy_check distribution src-tauri/target/release/bundle/macos/Torchsnap.app
```

A signed build shows `flags=0x10002(adhoc,runtime)` for ad-hoc or
`flags=0x10000(runtime)` for Developer ID, plus the two entitlements.
`syspolicy_check` reports only a warning for an ad-hoc build. For a
notarized build, `spctl -a -vv -t exec <app>` reports
`source=Notarized Developer ID`, and so does
`spctl -a -vv -t open --context context:primary-signature <dmg>` for its
DMG. `xcrun stapler validate <app or dmg>` confirms the stapled ticket.

## Releasing

Releases are built, notarized and published from a Mac, not from CI, so
no signing credentials are stored in GitHub (ADR 0050). Each release
carries one Apple silicon DMG named `Torchsnap.dmg` (ADR 0048).

### One-time setup

- The "Developer ID Application" certificate with its private key in the
  login keychain.
- An App Store Connect API key (`.p8` file, Key ID, Issuer ID).
- `~/.config/torchsnap/release.env`, or another file named by
  `TORCHSNAP_RELEASE_ENV`:

  ```sh
  APPLE_SIGNING_IDENTITY="Developer ID Application: <Name> (<Team ID>)"
  APPLE_API_ISSUER="<Issuer ID>"
  APPLE_API_KEY="<Key ID>"
  APPLE_API_KEY_PATH="$HOME/.appstoreconnect/private_keys/AuthKey_<Key ID>.p8"
  TORCHSNAP_UPDATER_KEY_PATH="$HOME/.config/torchsnap/updater.key"
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD="<updater key password>"
  ```

- The updater signing key at `TORCHSNAP_UPDATER_KEY_PATH` (ADR 0053).
  Its public key is `plugins.updater.pubkey` in
  `src-tauri/tauri.conf.json`, so installed apps only accept updates
  signed with this key. Restore key and password from the password
  manager; a new key pair (`bun run tauri signer generate`) cuts off
  every installed app from updates.

- The GitHub CLI `gh`, logged in with push access to this repository
  and allowed to start workflows in `jakobwesthoff/torchsnap-web` and
  `jakobwesthoff/homebrew-tap`.

### Making a release

The steps run in this order; each one checks what the earlier ones left.

1. Set the new version in `package.json`, `src-tauri/Cargo.toml` and
   `src-tauri/tauri.conf.json`, and update `src-tauri/Cargo.lock` (for
   example with `cargo check`).
2. In `CHANGELOG.md`, turn `[Unreleased]` into `## [<version>] - <today>`,
   start a new empty `[Unreleased]` section, and add the link definition
   `[<version>]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v<version>`
   at the end of the file. The section becomes the release notes on
   GitHub and in the app's update window.
3. Commit and push to `main`. The torchsnap-docs changes for the
   release are on its `next` branch and stay unpublished until step 7.
4. `just release-build <version>` checks all of the above, runs
   `just install` and `just fullcycle`, builds, signs and notarizes the
   app and the DMG, verifies them and the app inside the update archive,
   and stages in `src-tauri/target/release/dist/`: `Torchsnap.dmg`, the
   update archive `Torchsnap.app.tar.gz` with its `.sig`, and
   `release.json`, the update feed written by `tools/release-feed`
   (ADR 0053). It needs network access to Apple's timestamp and
   notarization services. Leave the working tree alone while it runs:
   it refuses to stage a build that changed tracked files.
5. Try the staged DMG. Do not commit to `main` between this step and
   the next: `release-publish` only publishes what was staged for the
   current commit.
6. `just release-publish <version>` tags `v<version>`, pushes the tag and
   creates the GitHub release "Torchsnap <version>" with those four
   files. The notes are the CHANGELOG section plus the installation link
   and the DMG's SHA-256. For a stable version it then starts the
   torchsnap-web deploy (`gh workflow run deploy.yml -R
   jakobwesthoff/torchsnap-web`). If starting it fails, the release is
   published anyway; run that command by hand.
7. Publish the documentation for the release: in torchsnap-docs,
   fast-forward `main` to `next` and push `main`, which deploys
   docs.torchsnap.app (torchsnap-docs README "Releasing", its ADR 0003).
8. Once the deploy has finished, check that
   `https://torchsnap.app/updates/latest.json` names the new version.
   GitHub Pages sends it with `cache-control: max-age=600`, so installed
   apps and the check may see the previous file for up to ten minutes.
   Installed apps offer the update from then on.
9. Merge the cask bump in `jakobwesthoff/homebrew-tap`. The tap's daily
   bump opens a pull request that sets the Torchsnap cask to the new
   version; `gh workflow run autobump.yml -R jakobwesthoff/homebrew-tap`
   opens it right away. Merge it on GitHub once its tests pass.

A version with a pre-release part, such as `0.10.0-beta.1`, becomes a
GitHub prerelease and is not marked latest, so the download link on
torchsnap.app keeps serving the last stable release. `release-publish`
starts no website deploy for it, so the update feed keeps naming the
last stable release and installed apps are never offered a prerelease.
The cask bump in the Homebrew tap skips it as well, and step 7 is left
out, so docs.torchsnap.app keeps describing the last stable release.
Its CHANGELOG section is left out of the `releases` notes of later
feeds.

If the build must change, fix it on `main` and run `release-build` again.

## License

Mozilla Public License Version 2.0 (MPL-2.0). Every source file
carries the standard MPL header — see `CLAUDE.md` for the per-
language header formats.

The Snappy mascot illustrations were created with the help of AI image
generation.
