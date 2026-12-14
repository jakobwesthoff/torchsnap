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
  unsigned; see [Signing macOS builds](docs/releasing.md#signing-macos-builds). On Linux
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

## Releasing

Signing macOS builds and making a release: [docs/releasing.md](docs/releasing.md).

## License

Mozilla Public License Version 2.0 (MPL-2.0). Every source file
carries the standard MPL header. `CLAUDE.md` lists the header format
for each language.

The Snappy mascot illustrations were created with the help of AI image
generation.
