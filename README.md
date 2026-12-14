# Torchsnap

**Light. Find. Launch.**

Strike a key, light the way. A keyboard-driven launcher with sandboxed
WebAssembly Gadgets.

Torchsnap is a desktop application written in Rust. Its windows are
built with GPUI, and the code is split into the host crates (the host
logic, from `torchsnap-base` up to `torchsnap-gadget-host`),
`torchsnap-platform` (operating system services), `torchsnap-ui`
(components and theme) and `torchsnap-app` (windows and the `torchsnap`
binary), plus `torchsnap-markdown`, the Markdown parser the host and ui
share, see ADR 0033. Gadgets are WASM components targeting
`wasm32-wasip2`, distributed as single-file `.torchsnap` archives. The
host crates load them at runtime via `wasmtime`, mediate every host
capability through a manifest-declared permission model, and stream
search results to the launcher.

The primary supported platform today is macOS.

## Installing gadgets

Third-party gadgets ship as `.torchsnap` files, single-file archives
you can hand-share. Open one in Torchsnap to install it: double-click
it in Finder, drop it on **Settings → Gadgets** (or use **Choose file...**
there), or pass its path to the binary on the command line.
Torchsnap then shows a review with the gadget's details and every
permission it declares. Nothing is installed until you confirm.

Installs, updates and uninstalls take effect after a restart. Until
then the Gadgets list shows each pending change, and a bar above the
list offers **Restart now**.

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
dispatch, host capabilities, messaging), start with
[`docs/Gadget-Architecture/01-overview.md`](docs/Gadget-Architecture/01-overview.md).
Design rationale for individual subsystems lives in
[`docs/adr/`](docs/adr/).

## Setting up a fresh checkout

1. Install [`just`](https://github.com/casey/just), then run
   `just doctor`. It checks the external tools the recipes need,
   among them rustup, jq, git, ripgrep, shellcheck, cargo-about,
   bash 5 or newer (the `/bin/bash` of macOS is 3.2; `brew install
   bash` and put it before `/bin/bash` on `PATH`), Python 3.11 or
   newer, wasm-tools and curl, and on macOS Xcode with its Metal
   toolchain and uv. ImageMagick 7 is optional: only regenerating the
   tray icon after its source changed needs it. `just doctor` lists how
   to install the missing tools and fails only for the required ones.
2. Run `just install`. It generates the gitignored assets the build
   reads (the timezone data and the DuckDuckGo bang database, which it
   downloads), regenerates the tray icon in `assets/tray-icon/` when its
   source is newer, fetches the crates of the root workspace and of
   `gadgets/` and installs the cargo-about version pinned in
   `packaging/licences/cargo-about-version` with `cargo install`, which
   `just fullcycle` needs for the licence texts. The time-zone table
   `assets/mascot/timezone-coordinates.json` comes from the system's
   `zone.tab` through `just asset-timezone-data`; the mascot export
   from torchsnap-mascot does not write it.
3. Run `just fullcycle` to confirm the checkout passes every quality
   gate. It ends with `just bundle-smoke`, which assembles an unsigned
   debug bundle in `target/bundle-smoke/` and checks it with
   `tools/verify-bundle`.
4. Run `just start` to launch the app from the checkout (debug build).

`rust-toolchain.toml` pins the Rust release together with the
`wasm32-wasip2` target, clippy and rustfmt. rustup installs them the
first time `cargo` runs in the repository.

## Building from source

Torchsnap uses [`just`](https://github.com/casey/just) as its task
runner. The app is one Cargo workspace at the repository root (the
host crates, `torchsnap-platform`, `torchsnap-markdown`, `torchsnap-ui`
and `torchsnap-app`); gadgets are a second workspace in `gadgets/`, built
with plain `cargo build --release` against the `wasm32-wasip2` target.
`cargo-component` is **not** used. WIT inspection and formatting use
`wasm-tools`.

[`docs/development.md`](docs/development.md) covers the rules of the
workspace for contributors: the crate boundaries, lints, environment
variables, tests and accessibility.

Common recipes (run `just --list` for the full set):

- `just start` runs the app from the checkout as a debug build. It
  builds the app and its helper executables (`packaging/helpers.toml`)
  in one cargo call and starts the binary it built. A plain `cargo run`
  of the app builds no helper, and every gadget that needs a compile
  then fails its start.
- `just start-bundle` runs `just bundle` and opens
  `target/bundle/Torchsnap.app`: a release build with the mascots and the
  emblem, which a release binary run by cargo outside a bundle lacks.
- `just bundle` stages the gadgets of `gadgets/bundled.toml`, builds
  the release binary and the helpers and assembles
  `target/bundle/Torchsnap.app`, then checks it with
  `tools/verify-bundle --check-paths --check-helpers`. The bundle is
  unsigned; see [Signing macOS builds](#signing-macos-builds). On Linux
  it assembles the install prefix `target/bundle/torchsnap/` (ADR 0078)
  and checks it with `tools/verify-bundle --platform linux
  --check-helpers --check-paths`. `just tarball` packs the prefix, and
  both build natively on your own system for your own use. The Linux
  release is built in the container, `just linux-container bundle`
  (podman or Docker; `packaging/linux/Containerfile`), where the image
  sets `TORCHSNAP_CHECK_GLIBC=1` and the checks fail for a binary that
  needs a glibc newer than 2.35 (Debian 12 is the oldest system it is
  meant to run on). `just appimage` needs appimagetool and the AppImage
  runtime and runs in the container. The recipes need
  `cargo-about` (`just install-cargo-about`), `readelf` and
  `desktop-file-validate`; `just doctor` checks for them.
- `just bundle-smoke` does the same with the debug binaries, into
  `target/bundle-smoke/`, and skips the path check (and on Linux the
  glibc check). `just fullcycle` ends with it.
- `just app-icon-linux` rebuilds the Linux icon in
  `packaging/linux/icons/` from the app icon. It needs `rsvg-convert`
  (librsvg); the outputs are tracked.
- `just build-gadget <name>` rebuilds a single gadget under
  `gadgets/<name>/`, and `just bundle-gadget <name>` also packs it as
  `<name>.torchsnap`.
- `just test-gadget <name>` runs the tests of the gadget under
  `gadgets/<name>/` on the host target.
- `just check-wit` is a fast validation of the WIT definitions.
- `just test-visual` runs only the screenshot tests against the tracked
  references. `just test`, so `just fullcycle`, runs them as well.
- `just coverage` runs the root workspace tests with coverage and
  writes HTML and `lcov.info` reports to `target/coverage/crates/`.
  It needs cargo-llvm-cov and rustup's `llvm-tools`; `just doctor`
  checks for both.

The repo-root `target/` directory holds the Cargo output of the root
workspace, the bundles and the staged gadgets (`target/bundled-gadgets/`),
and is gitignored. `just bundle` builds its release binary outside the
home directory, in `/private/tmp/torchsnap-release-<uid>-<hash>/`
(`TORCHSNAP_RELEASE_TARGET_DIR` changes the place), so that no path of
the maintainer's machine reaches the binary. `tools/private-dir` creates
that directory with mode 0700, and `just bundle` stops before building
when the directory, or a parent of it, is a symlink, belongs to another
account or is writable by group or others. A directory squatted by
another account stays in the shared `/private/tmp`; point
`TORCHSNAP_RELEASE_TARGET_DIR` at a directory of your own to build
anyway. `just clean` removes all of it. The gadget workspace builds
into `gadgets/target/`.

`.cargo/config.toml` sets `MACOSX_DEPLOYMENT_TARGET` to the value in
`packaging/macos/min-macos`, the one `just bundle` uses. Plain `cargo`,
`just start` and `just bundle` therefore build with the same
environment, and switching between them does not recompile the crates
that build C code. A new minimum macOS version goes into both files;
`just test-tools` checks that they agree.

The same file is the `LSMinimumSystemVersion` of the bundle's
`Info.plist`, which `tools/bundle-app` renders from
`packaging/macos/Info.plist.in`, and `release-build` passes it to
`tools/release-feed` as `--min-macos`, so it is the feed's `min_macos`.
`tools/verify-bundle` fails when the binary's `minos`, the plist and the
file disagree.

`just stage-bundled-gadgets` keeps a staged archive whose content did
not change (`tools/stage-bundled-archives`). Cargo compares timestamps,
so a bundle build in which no bundled gadget changed does not recompile
the app (ADR 31).

### Building and testing efficiently

`cargo test --workspace` links every test executable downstream of an
edit. After a one-file change in `torchsnap-app`, that is 43 s and
0.49 GB written to the disk; building only the executable of one
integration test (`crash_hook`) is 2 s and 0.11 GB. Running all tests of
both workspaces writes another 1.63 GB (temporary directories and
SQLite files). Two recipes and one tool build only what a run needs, and a
third recipe runs only the crates a change reaches:

| You want | Run | It calls |
|---|---|---|
| One integration test file or directory of `crates/*/tests/` | `just test-target crash_hook` | `cargo test --workspace --test crash_hook` |
| The unit tests of one crate | `just test-unit torchsnap-ui keys::` | `cargo test -p torchsnap-ui --lib keys::` |
| The same tests many times, for ordering, thread and timer tests | `tools/test-repeat 10 torchsnap-base paths::tests::platform_recognizes_own_variables` | `cargo test --no-run`, then the test executable once per run |
| The tests of the crates a change reaches | `just test-affected torchsnap-ui` | `cargo nextest run --workspace -E 'rdeps(torchsnap-ui)'` |
| Everything, as `just fullcycle` does | `just test` | `cargo nextest run --workspace`, `cargo test --workspace --doc` and the gadget and tool tests |

The workspace's tests run under
[cargo-nextest](https://nexte.st) (ADR 0051; `just install` installs
it), which runs the tests of all test executables side by side, where
`cargo test` runs one executable after the other. On a four-core Linux
machine (2026-11-26) the whole suite took 67 s instead of 80 s, and the
tests reached by a change in `torchsnap-app` 106 s instead of 174 s for
`cargo test --workspace`. nextest starts each test as a process of its
own. A target runner starts with each of them, so `tools/nextest` leaves
kache's `test-runner` out, which made the same suite take 263 s. nextest
runs no doctests, so `just test-workspace` runs them with cargo after it.

While working on a change, run the smallest set that answers the
question: one test with `just test-unit` or `just test-target` while
writing it, `just test-affected` for the crates a commit changed, and
`just test` once before the work lands. A change to a crate low in the
graph, such as `torchsnap-base`, even to a comment, relinks every test
executable above it, so such changes are worth collecting into one run.

Both of the first two take further arguments for cargo, such as a test
name filter. `just test-target` and `just test-unit` leave an unknown
name to cargo's error message, which lists the test targets. The two
forms differ in how cargo resolves features. `--workspace --test <name>`
keeps the workspace's features and builds only that executable. `-p
<crate>` resolves the features of that package alone, so in a worktree
that has not built that feature set yet it recompiles once: one
`cargo test -p` pass over all packages after a workspace build compiled
916 crates and wrote 11.2 GB. A worktree that has built those features
does not pay this. A fresh worktree pays 80 s and 4.04 GB for its first
`cargo test --workspace --no-run`, even with kache hits. For the unit
tests of one crate after touching its `lib.rs`, `just test-unit` and
`cargo test --workspace --lib <filter>` measured:

| Crate | `just test-unit` | `cargo test --workspace --lib` |
|---|---|---|
| `torchsnap-base` | 2 s, 0.01 GB | 106 s, 1.28 GB |
| `torchsnap-ui` | 18 s, 0.12 GB | 50 s, 0.40 GB |

`tools/test-repeat <runs> <crate-or-test> <test name>...` builds with
cargo once, then starts the test executable `runs` times with
`--exact` and the names, so each run executes only those tests. A
crate name under `crates/` selects its unit tests, any other name an
integration test. Name the tests in full, as `cargo test -- --list`
prints them. The tool prints each run as passed or failed with the
failing test names and exits 1 when a run failed. Repeating whole modules
instead is costly: one ten-run loop over a module of 238 tests wrote
2.76 GB. The executable starts in the package directory with
`CARGO_MANIFEST_DIR` set; the other variables cargo sets for a test run
(`CARGO_PKG_*`, `CARGO_BIN_EXE_*`) are not set.

Tests keep data off the disk where the test does not look at the disk.
`FileSettingsStore::open` takes a `Durability`: the app passes `Synced`
(the settings file is fsynced on every save, the only `sync_all` in the
production sources), and the two tests that save hundreds of times to
check the file's content pass `Unsynced`. Tests of gadget bridges share one
compile-cache directory per gadget content under
`target/<profile>/test-compile-cache/`
(`torchsnap_test_support::compile_cache::dir_for`) instead of compiling
the fixture into a fresh temporary directory each time. One run of a
module wrote, before and after (2026-11-25, nothing else running):
gadget-runtime `bridge::` 0.29 and 0.01 GB, `bundled_gadget_wasm` 0.17 and
0.03 GB, settings `store::` 0.26 and 0.02 GB, app `adapters::` 0.15 and
0.04 GB. Tests of persistence, WAL and file layout (`guest_sql`, the
`SqlStorage` tests) stay on temporary directories.

Two more practices keep build output down. `.kache.toml` leaves test
executables out of kache's store, since an executable of a changed crate
never hits the cache ([Test executables and
kache](docs/development.md#test-executables-and-kache) has the
numbers). On macOS, a worktree or checkout keeps its build output in
`target.noindex` with `target` as a symlink to it:

    mkdir target.noindex && ln -s target.noindex target

`.gitignore` ignores both names.

### Debug info in test builds

`cargo test` builds the test executables of the workspace crates with
`split-debuginfo = "off"` (root `Cargo.toml`), except those of
`torchsnap-app`, whose tests read file and line from their own binary.
kache, when it is the rustc wrapper, runs `dsymutil` on each test
executable it stores whose debug info is split, up to about 17 seconds
of one core for each larger test binary; with `off` it skips that.
rustc then deletes the crate's own object files after linking, so a
backtrace from such a test shows no file and line for that crate's code,
and lldb cannot map it to source; frames in dependencies keep them. To
build the tests with full debug info anyway, set
`CARGO_PROFILE_TEST_SPLIT_DEBUGINFO` for that build:

    CARGO_PROFILE_TEST_SPLIT_DEBUGINFO=unpacked cargo test -p torchsnap-gadget-host

`CARGO_PROFILE_DEV_DEBUG=true` adds variable info (`.cargo/config.toml`).

## Signing macOS builds

`just bundle` leaves `target/bundle/Torchsnap.app` unsigned. Signing is
a separate step, so a local build stays attachable for lldb (ADR 0024),
which cannot attach to a signed bundle. Instruments' Allocations needs a
copy signed with `get-task-allow`; [Profiling with
Instruments](docs/development.md#profiling-with-instruments) has the
commands.

The signing recipes build on each other, so each one builds and does
what the ones before it do. `just signed-bundle` builds the bundle and
signs it with the hardened runtime and the entitlements in
`packaging/macos/Entitlements.plist`, which gadget code needs to run
under the hardened runtime (ADR 0017). It signs with
`APPLE_SIGNING_IDENTITY`, or ad-hoc (`-`) when that is not set, and
checks the result with `tools/verify-bundle --signed --check-helpers`.
`just notarized-bundle` then notarizes the app and staples the ticket.
`just dmg` builds the styled DMG from the bundle with `tools/build-dmg`.
The tool runs dmgbuild through uv, with the versions pinned in the
script, and neither signs nor notarizes. The window layout is
`packaging/macos/dmg-settings.py` and the background picture is
`assets/dmg-background/dmg-background.tiff`.

`just signed-dmg` builds a DMG to hand out from the working tree, on any
branch: it builds the bundle, signs and notarizes it, builds the DMG
from it, signs and notarizes the DMG and checks with
`tools/check-notarized` that Gatekeeper accepts the DMG and the app in
it. It needs a Developer ID and fails before the build starts without
one. The credentials come from the release file
(`~/.config/torchsnap/release.env`, or `TORCHSNAP_RELEASE_ENV`) and are
loaded only for the signing and notarizing steps. It stages nothing and
publishes nothing; the DMG is `target/bundle/Torchsnap.dmg` and reports
the version in `crates/torchsnap-app/Cargo.toml`. `just release-build`
makes its DMG the same way.

Sign anything meant for other people. An unsigned bundle fails
`syspolicy_check distribution` with the fatal error "Code has no
resources but signature indicates they must be present", and macOS
reports a downloaded copy as damaged.

### Ad-hoc signing

```sh
just signed-bundle
```

No Apple account is involved. Users who download the DMG in a browser
still see a Gatekeeper warning on first launch and approve the app once
under System Settings → Privacy & Security → "Open Anyway", which asks
for an administrator password.

### Developer ID signing and notarization

Notarization needs a paid Apple Developer account and a
"Developer ID Application" certificate. With the variables below set,
`just signed-bundle` signs with the Developer ID instead of ad-hoc, and
`just notarized-bundle` and `tools/notarize` submit to Apple's notary
service and staple the ticket. Without credentials, or with an ad-hoc
identity, they skip the submission and say so. `just release-build`
runs all of this (see [Releasing](#releasing)).

Signing:

| Variable | Value |
| --- | --- |
| `APPLE_SIGNING_IDENTITY` | The certificate's keychain identity, e.g. `Developer ID Application: <Name> (<Team ID>)` |

The certificate and its private key have to be in the keychain.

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
tools/verify-bundle target/bundle/Torchsnap.app --signed --check-helpers --stapled
codesign -dv --entitlements - target/bundle/Torchsnap.app
syspolicy_check distribution target/bundle/Torchsnap.app
```

`tools/verify-bundle --signed --check-helpers` checks that the
signature verifies deeply and strictly, that the hardened runtime flag
is set and that the two entitlements are present.
Each helper executable in `Contents/MacOS` carries its own signature
with the identifier `packaging/helpers.toml` gives it, the hardened
runtime and no entitlements. The app then runs its hidden
`--check-helpers` mode, which compiles a small component in the compile
helper and runs the result. `--stapled` also validates the ticket.
Without `--signed` it checks an unsigned bundle.

A signed build shows `flags=0x10002(adhoc,runtime)` for ad-hoc or
`flags=0x10000(runtime)` for Developer ID, plus the two entitlements.
`syspolicy_check` reports only a warning for an ad-hoc build. For a
notarized build, `spctl -a -vv -t exec <app>` reports
`source=Notarized Developer ID`, and so does
`spctl -a -vv -t open --context context:primary-signature <dmg>` for its
DMG. `xcrun stapler validate <app or dmg>` confirms the stapled ticket.

## Releasing

Releases are built, notarized and published from a Mac, not from CI, so
no signing credentials are stored in GitHub (ADR 0024). Each release
carries one Apple silicon DMG named `Torchsnap.dmg` (ADR 0024), and the
Linux files `Torchsnap-x86_64.AppImage` (with its `.sig`) and
`Torchsnap-x86_64.tar.gz` (ADR 0090). `just release-build` builds them
too; see [The Linux files](#the-linux-files).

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
  TORCHSNAP_UPDATER_KEY_PASSWORD="<updater key password>"
  ```

  The password may also be named `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`,
  the name of earlier `release.env` files. `tools/with-release-env`
  loads the file for the steps that need credentials only, and the key
  travels as a path. A variable that is already set in the shell wins
  over the file. Without a file, the signing recipes sign ad hoc.

- The updater signing key at `TORCHSNAP_UPDATER_KEY_PATH` (ADR 0025).
  Its public key is `packaging/updater/pubkey.txt`, so installed apps
  only accept updates signed with this key. Restore key and password
  from the password manager. A new key pair cuts off every installed
  app from updates, and the repository has no recipe that makes one.

- The GitHub CLI `gh`, logged in with push access to this repository
  and allowed to start workflows in `jakobwesthoff/torchsnap-web` and
  `jakobwesthoff/homebrew-tap`.

### The Linux files

The Mac signs and publishes the release, and it builds the Linux files as
well, in the container of `packaging/linux/Containerfile` (ADR 0090), with
Docker (OrbStack, for example) or podman. `just release-build <version>`
starts with them: it uses the files staged in `target/release-dist-linux/`
when they are for this version and this commit and match the checksums in
`linux.json`, and otherwise runs `just release-build-linux <version>`. That
recipe builds the AppImage and the tarball in the container from the
checked-out commit (`main` equal to `origin/main`), signs the AppImage
inside it, with the release file and the updater key mounted read-only
(see One-time setup), and stages the files, the signature and `linux.json`
(version, commit and SHA-256 of both files) in `target/release-dist-linux/`.

A Linux machine with podman or Docker can build them instead: run `just
release-build-linux <version>` there, with the release file and the
updater key in place, and copy `target/release-dist-linux/` to the same
place in the checkout on the Mac. `release-build` uses the copy as long as
it fits.

### Making a release

The steps run in this order; each one checks what the earlier ones left.

1. Set the new version in `crates/torchsnap-app/Cargo.toml` and update
   its entry in `Cargo.lock` (for example with `cargo check`).
   `just release-check-version <version>` checks both. Set the tag
   `v<version>` in the git source that the comment in
   `gadgets/template/Cargo.toml` names, in the SDK lines of
   `gadgets/template/README.md` and `gadgets/gadget-sdk/README.md`, and
   in the `cargo install` lines of `gadgets/template/README.md`,
   `tools/gadget-tool/README.md` and `docs/api/gadget-development.md`.
2. In `CHANGELOG.md`, turn `[Unreleased]` into `## [<version>] - <today>`,
   start a new empty `[Unreleased]` section, and add the link definition
   `[<version>]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v<version>`
   at the end of the file. The section becomes the release notes on
   GitHub and in the app's update window. The window draws headings,
   paragraphs, nested lists, code blocks, emphasis, strong text, code and
   links, and drops raw HTML and images. A link keeps its target only
   when it is an `http` or `https` URL. A test in `torchsnap-ui` checks
   that every dated section parses.
3. Commit and push to `main`. The torchsnap-docs and torchsnap-web
   changes for the release are on their `next` branches and stay
   unpublished until step 7.
4. `just release-build <version>` checks that the working tree is clean
   and `main` equals `origin/main`, that no tag `v<version>` exists, all
   of the above, and that the version is greater than the one the live
   feed serves (`TORCHSNAP_RELEASE_SKIP_FEED_CHECK=1` skips that check).
   It first runs `just release-real-archive-tests`, which downloads the
   published 0.16.0 `Torchsnap.app.tar.gz` (57 MiB) from github.com into
   `~/.cache/torchsnap/release/real-archives/0.16.0/` (another cache
   directory: `TORCHSNAP_RELEASE_CACHE`), checks it against a pinned
   SHA-256 and runs the ignored tests that verify and unpack it with the
   updater's own code. A failed download, a checksum mismatch or a
   failing test stops the release; a cached archive is not fetched
   again. It then gets the Linux files (previous section), runs
   `just fullcycle`, `just signed-dmg` (builds the
   bundle, signs and notarizes the app, builds, signs and notarizes the
   DMG) and `just update-archive`, which verify the app inside the update
   archive and inside the DMG (mounted read-only), and stages in
   `target/release-dist/`:
   `Torchsnap.dmg`, the update archive `Torchsnap.app.tar.gz` with its
   `.sig`, the three Linux files, and `release.json`, the update feed
   written by `tools/release-feed` (ADR 0025) with the `darwin-aarch64`
   and the `linux-x86_64` entry. It needs network access to Apple's
   timestamp and notarization services. Leave the working tree alone
   while it runs: it refuses to stage a build that changed tracked
   files.
5. Try the staged DMG. Do not commit to `main` between this step and
   the next: `release-publish` only publishes what was staged for the
   current commit.
6. `just release-publish <version>` tags `v<version>`, pushes the tag and
   creates the GitHub release "Torchsnap <version>" with those seven
   files. The notes are the CHANGELOG section plus the installation link
   and the SHA-256 of the DMG, the AppImage and the tarball. For a stable version it then starts the
   torchsnap-web deploy (`gh workflow run deploy.yml -R
   jakobwesthoff/torchsnap-web`) and waits for the feed to serve the
   new version (`TORCHSNAP_FEED_POLL_TIMEOUT`, 1200 seconds by default,
   asking every `TORCHSNAP_FEED_POLL_INTERVAL`, 30 seconds by default).
   If starting the deploy fails, the release is published anyway; run
   that command by hand. If the feed is late, the recipe reports it and
   does not fail.
7. Publish the documentation and the website for the release: in
   torchsnap-docs and in torchsnap-web, fast-forward `main` to `next`
   and push `main`, which deploys docs.torchsnap.app and torchsnap.app
   (torchsnap-docs README "Releasing" and its ADR 0003, torchsnap-web
   `web/README.md` "Releasing" and its ADR 0010).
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

### The update archive and the feed

`just update-archive`, which `release-build` runs, packs the notarized
app into `target/bundle/Torchsnap.app.tar.gz` and signs the archive with
the repository's own tool:

```sh
cargo run --release -p torchsnap-sign-update -- \
  --key-file "$TORCHSNAP_UPDATER_KEY_PATH" --version <version> \
  --file target/bundle/Torchsnap.app.tar.gz \
  --pubkey-file packaging/updater/pubkey.txt
```

The tool writes `Torchsnap.app.tar.gz.sig`, the feed's `signature`. It
reads the key's password from `TORCHSNAP_UPDATER_KEY_PASSWORD`, else from
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, and never from an argument. Before
it writes the file it checks its own output against the public key and
the version. It also takes the key file the Tauri signer wrote.

Then `update-archive` unpacks the archive and runs the app inside it with
the hidden `--verify-update <archive> <signature file> <version>`
argument. That run happens before any other start step and opens no
window. It applies the check an installed app applies to a download: the
signature against the release key compiled into the binary, the signed
version and the layout of the archive, including the version in its
`Info.plist`. It exits with 0 for a valid update, 1 for an invalid one
and 2 for wrong arguments.

`release.json` carries `min_macos` as one top-level value for the newest
release, taken from `packaging/macos/min-macos`. The entries of
`releases` carry none. A Mac below it is told in the update window which
macOS the update needs and downloads nothing.

### Trying an update on this Mac

`tools/update-rehearsal` runs a whole self-update on this Mac without a
password, without writing to `/Applications` and without touching the real
profile. `tools/update-rehearsal` creates a scratch directory with:

- a throwaway key pair (`torchsnap-sign-update --generate-test-key`)
  instead of the release key,
- two ad-hoc signed bundles, 9.0.0 and 9.0.1, assembled from one binary
  built with the `test-update-trust` feature,
- a feed on `127.0.0.1` that `tools/serve-feed` serves from the scratch
  directory. The server logs one `METHOD path status` line per request.

It starts the 9.0.0 bundle on a profile in the scratch directory, drives
it through the control channel with `update.check`, `update.install` and
`update.status`, and asserts that the new version is in place and signed,
that the app restarted into the same profile, that the launcher was shown
once and that nothing was left behind.

The variants `--fail bad-signature`, `--fail wrong-version` and
`--fail old-os` break one thing each and assert that the update is
refused and 9.0.0 stays installed. `--binary <path>` takes a prebuilt
`test-update-trust` binary and `--keep` keeps the scratch directory. No
release recipe builds with `test-update-trust`.

### How installed apps check

An app with automatic checks on asks the feed 10 seconds after it starts.
On a first start it waits until the Welcome window is finished. After
that it looks at the clock every 15 minutes and checks when the last
successful check is 24 hours old. A failed check is tried again after an
hour. `TORCHSNAP_UPDATE_INTERVAL=<seconds>` replaces the 24 hours.

## License

Mozilla Public License Version 2.0 (MPL-2.0). Every source file
carries the standard MPL header. `CLAUDE.md` lists the header format
for each language.

The Snappy mascot illustrations were created with the help of AI image
generation.
