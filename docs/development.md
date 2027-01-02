# Developing Torchsnap

This page is for contributors to the Rust workspace at the repository
root. The [README](../README.md#getting-started) has the four commands
that set up a fresh checkout. Gadget authors read the
[gadget development](https://docs.torchsnap.app/development/) pages of the docs site.

## Setting up a checkout

The README walks you through the four commands that get a fresh checkout
going: `just doctor`, `just install`, `just fullcycle` and `just start`.
Here's what the first two actually do, in case one of them trips you up.

`just doctor` looks for every external tool our recipes call. For each
one it tells you what needs it and how to install it, and it only fails
when a required tool is missing. On macOS, two of them are easy to miss:

- bash 5 or newer. macOS still ships bash 3.2 as `/bin/bash`, so install
  bash with Homebrew and put it in front of `/bin/bash` on your `PATH`.
- Xcode with its Metal toolchain. GPUI compiles its Metal shaders with
  it, and the app icon needs it too.

ImageMagick 7, cargo-audit and cargo-llvm-cov are optional. You only need
them to rebuild images such as the tray icon, for `just audit` and for
`just coverage`.

`just install` gets the checkout ready to build:

- It generates the assets the build reads and git ignores: the time-zone
  table from your system's `zone.tab`, the DuckDuckGo bang database
  (downloaded, see [Bang data](#bang-data)) and the tray icon, when its
  source changed.
- It fetches the crates of both workspaces.
- It installs cargo-nextest, unless you have one on `PATH` already, and
  the cargo-about version pinned in
  `packaging/licences/cargo-about-version`, which the bundle recipes need
  for the licence texts.

> **On macOS, keep your build output out of Spotlight.** Spotlight indexes
> every new file, and a Rust build writes gigabytes of them. It skips a
> folder whose name ends in `.noindex`, so put the build output there and
> link `target` to it, before your first build:
>
>     mkdir target.noindex && ln -s target.noindex target
>
> `.gitignore` ignores both names. Do the same in every worktree.

### A build cache: kache

If you plan to work on Torchsnap for more than an afternoon, we recommend
[kache](https://crates.io/crates/kache), a compiler cache for Rust and
C/C++. It runs in front of rustc and hands out a stored result when a
crate was already compiled with the same inputs, so switching branches or
worktrees doesn't rebuild everything from scratch. On a Linux
machine, a cold `cargo test --workspace --no-run` took 241 s with kache
and 768 s without.

kache is optional, and nothing in the repository requires it.
`cargo install kache` installs it, and `kache init` sets it up as cargo's
rustc wrapper. The repository is tuned for it in a few places, which the
sections below point out.

## Building

Torchsnap's code lives in two Cargo workspaces, and each one builds on
its own:

- The app is the workspace at the repository root. It builds into
  `target/`, like any Rust project.
- The gadgets are a second workspace in `gadgets/`. Each gadget compiles
  to a WebAssembly component, and `gadgets/.cargo/config.toml` makes
  `wasm32-wasip2` the default target there. So a plain
  `cargo build --release` in `gadgets/` builds every gadget, into
  `gadgets/target/`.

You won't need `cargo-component`, which many WebAssembly tutorials use.
For `wasm32-wasip2`, cargo already builds a component, and our SDK
generates the bindings from the WIT itself. We dropped `cargo-component`
early on because it pins its own, older wit-bindgen, and that clashed
with the version our SDK uses. To check or format the WIT, we use
`wasm-tools`.

Day to day, you rarely call cargo for a build yourself: the recipes below
build what you need. And if you ever want a clean slate, `just clean`
removes the build output of both workspaces, the bundles and the release
build directory.

### Running the app

`just start` builds the app and starts it as a debug build. That's the
one you'll use most.

It does a bit more than `cargo run`: in the same cargo call, it builds
the helper programs listed in `packaging/helpers.toml`. The app compiles
gadgets in such a helper process, so with a plain `cargo run` every
gadget that still needs compiling fails to start.

To see the app the way users get it, run `just start-bundle`. It builds
the release bundle and opens it. A release build finds the mascots and
the emblem only inside a bundle. The recipe exists on macOS only. On
Linux, run `just bundle` and then
`target/bundle/torchsnap/bin/torchsnap`.

### Bundles

A bundle is the app as users install it. `just bundle` builds one for the
system you're on:

1. It copies the gadgets listed in `gadgets/bundled.toml` into
   `target/bundled-gadgets/` (`just stage-bundled-gadgets`). The archives
   lie beside the binary in the bundle, so a changed gadget doesn't
   recompile the app (ADR 73).
2. It builds the release binary and the helpers.
3. It puts the bundle together and checks it with `tools/verify-bundle`.

On macOS you get `target/bundle/Torchsnap.app`, unsigned. Signing is
covered in [releasing.md](releasing.md#signing-macos-builds). On Linux
you get the install prefix `target/bundle/torchsnap/` (ADR 149), and
`just tarball` packs it.

If `just bundle` refuses its build directory on macOS, here's why. It
builds the release binary outside your home directory, so no path of your
machine ends up in the binary: in
`/private/tmp/torchsnap-release-<uid>-<hash>/`, or wherever
`TORCHSNAP_RELEASE_TARGET_DIR` points. The build stops when someone else
could change that directory. Point the variable at a directory of your
own outside your home directory, and it builds.

For a quicker check, `just bundle-smoke` puts a bundle together from the
debug binaries, in `target/bundle-smoke/`. `just fullcycle` ends with it.

### Linux release builds

A Linux binary runs only on systems whose glibc is at least as new as the
one it was linked against. That's why the Linux files we publish aren't
built on a developer's machine but in a Debian 12 container:
`just linux-container bundle` (podman or Docker, see
`packaging/linux/Containerfile`). There the checks also fail a binary
that needs a glibc newer than 2.35, so it runs on Debian 12 and newer
systems. `just appimage` runs in the container as well. The container is
x86_64, and `just linux-container --arch aarch64 tarball` builds for
64-bit ARM.

A `just bundle` or `just tarball` on your own Linux machine is fine for
your own use, it just may not start on older systems.

### The minimum macOS version

The minimum macOS lives in `packaging/macos/min-macos`, and everything
else reads it from there. `.cargo/config.toml` sets
`MACOSX_DEPLOYMENT_TARGET` to the same value, so `cargo`, `just start` and
`just bundle` build with the same environment, and switching between them
doesn't recompile the crates that build C code.

If you raise the minimum, change both files. `just test-tools` fails when
they disagree. From there the value flows into the bundle's
`LSMinimumSystemVersion` and the release feed's `min_macos`, and
`tools/verify-bundle` complains when the binary, the plist and the file
don't match.

## Testing efficiently

`just test` runs all tests of the Rust code: the workspace tests under
cargo-nextest, the doctests and the gadget tests. `just fullcycle` runs it
too. That's the run you want once before a change lands. While you're working
on something, though, it's much faster to run only what answers your
question:

| You want | Run | It calls |
|---|---|---|
| The unit tests of one crate | `just test-unit torchsnap-ui keys::` | `cargo test -p torchsnap-ui --lib keys::` |
| One integration test file of `crates/*/tests/` | `just test-target crash_hook` | `cargo test --workspace --test crash_hook` |
| The tests of every crate your change reaches | `just test-affected torchsnap-ui` | `cargo nextest run --workspace -E 'rdeps(torchsnap-ui)'` |
| The same tests many times | `tools/test-repeat 10 torchsnap-base paths::tests::platform_recognizes_own_variables` | `cargo test --no-run`, then the test executable once per run |
| The tests of one gadget | `just test-gadget app-torchsnap-calculator` | `cargo test` of `gadgets/app-torchsnap-calculator/` on the host target |
| Only the screenshot tests | `just test-visual` | the visual tests against the tracked references |
| The tests of the tools | `just test-tools` | the Python tests in `tools/tests/` |

The tool tests take minutes, and neither `just test` nor `just fullcycle`
runs them. Run them once before you land a change to `tools/`, `just/`,
`packaging/`, the CI workflow, a `Cargo.toml` or a lock file, or when you
add or remove a crate. They check those files. CI and `just release-build`
run them every time.

Why it pays off: most of the time goes into linking.
`cargo test --workspace` relinks every test executable downstream of
your edit. Touch a crate low in the graph, such as `torchsnap-base`, and
everything above it gets relinked, even for a comment. So it's worth
collecting such changes into one run. Here's what the unit tests of one
crate cost after a change to its `lib.rs`:

| Crate | `just test-unit` | `cargo test --workspace --lib` |
|---|---|---|
| `torchsnap-base` | 2 s, 0.01 GB written | 106 s, 1.28 GB |
| `torchsnap-ui` | 18 s, 0.12 GB | 50 s, 0.40 GB |

The slowest one to build is `torchsnap-app`. It sits above nearly every
other crate, so `just test-affected` for a crate further down almost always
includes it. We recommend `just test-unit` for the crate you're working on,
and `just test-affected` once, when you're done.

A few things to know about these recipes:

- `just test-unit` builds with `-p <crate>`, so cargo resolves the
  features of that crate alone. In a worktree that hasn't built that
  feature set yet, the first run recompiles; after that it's fast.
  `just test-target` keeps the workspace's features.
- Both pass extra arguments on to cargo, such as a test name filter. If
  you mistype a name, cargo's error lists the targets there are.
- `tools/test-repeat <runs> <crate-or-test> <test name>...` builds once,
  then starts the test executable `runs` times with `--exact`. A crate
  name under `crates/` means its unit tests, anything else an
  integration test. Name each test in full, as `cargo test -- --list`
  prints it: repeating a whole module adds up fast (ten runs over a
  module of 238 tests wrote 2.76 GB). It reports each run as passed or
  failed and exits 1 when a run failed. The executable starts in the
  package directory with `CARGO_MANIFEST_DIR` set, but none of cargo's
  other test variables.

### Why nextest

We run the workspace tests under [cargo-nextest](https://nexte.st)
(ADR 130), through `tools/nextest`. nextest runs the tests of all
executables side by side, where `cargo test` goes through them one after
the other. On a four-core Linux machine that took the whole suite from
80 s down to 67 s.

nextest starts every test as a process of its own. So a test can't rely
on anything another test left behind, and a lock between two tests only
works inside one process. It also runs no doctests, which is why
`just test-workspace` runs those with cargo afterwards.

### Keeping disk writes down

Tests write a lot to disk if you let them, so we keep data off the disk
wherever a test doesn't look at it:

- `FileSettingsStore::open` takes a `Durability`. The app passes
  `Synced`; the tests that save hundreds of times pass `Unsynced`.
- Tests that run a gadget share its compiled component, so a WASM file is
  compiled once per build profile and not once per test. It lies in
  `test-compile-cache/` in the profile's directory of cargo's build
  directory. That's `target/debug/` unless you moved the build directory.
  A new test gets it from
  `torchsnap_test_support::compile_cache::dir_for`. Tests of persistence,
  WAL and the file layout stay on temporary directories.
- If you use kache, it doesn't store test executables: `.kache.toml`
  turns that off. A test executable of a crate you just changed never
  gets a cache hit, so storing it would only cost writes. The numbers
  are in [Test executables and kache](#test-executables-and-kache).

### Debug info in test builds

The test executables of our own crates build with
`split-debuginfo = "off"` (root `Cargo.toml`). Dependencies keep
`unpacked`, and so does `torchsnap-app`, whose tests read file and line
from their own binary. On macOS this saves time with kache: kache runs
`dsymutil` on every test executable it stores whose debug info is split,
and with `off` there's nothing to run it on.

The catch: rustc deletes the crate's own object files after linking, so
a backtrace from such a test shows no file and line for that crate's
code, and lldb can't map it to source. When you need them, build the
tests with full debug info for that run:

    CARGO_PROFILE_TEST_SPLIT_DEBUGINFO=unpacked cargo test -p torchsnap-gadget-host

`CARGO_PROFILE_DEV_DEBUG=true` adds variable info to a debug build
(`.cargo/config.toml`).

### Optimisation in test builds

Debug and test builds optimise a little (`opt-level = 1`), so that code
such as GPUI and wasmtime runs fast enough. In test builds,
`torchsnap-app` is the exception and gets no optimisation at all (root
`Cargo.toml`). It's by far the largest of our crates, and its tests build
in less than half the time that way. They also run slower, so you gain
the most when you run only the few tests you need.

## What belongs in `mod.rs`

When you open a folder of the code, its `mod.rs` should tell you what's in
it. It holds the docs of the module, its `mod` and `use` lines, and what
several files of the folder share, such as a type, a constant or a small
helper. A function that only puts the parts together can stay there too.
`linux::build`, for example, picks the implementation of each Linux
service.

Code that does the work of the module gets a file of its own, named after
what it does. You then find it by its name in a search or an editor tab,
and don't have to tell ten files called `mod.rs` apart. A folder that finds
gadgets and loads them looks like this:

```text
loading/
  mod.rs         docs, `mod` and `use` lines
  discovery.rs   finds the gadgets on disk
  loader.rs      loads them
```

`mod.rs` re-exports what the rest of the crate uses, so callers don't need
to know which file holds it. The `lib.rs` of a library crate works the same
way. A gadget can keep its own code in `lib.rs`, as most gadgets are small
and that's where you look first.

Please use your judgement here, as it's about finding your way around and
not about counting lines. When a type is the centre of its folder and the
files around it work on it, it can stay in `mod.rs`. `DesktopEntries` in
`linux/entries` is such a type. And a module that is a single file plus its
tests needs no folder at all, as the next section shows.

## Where the tests of a module live

We keep tests out of the production files. When you write the first test
of a module, put it into a file next to it, `<module>_tests.rs`, and
declare that file in the module:

```rust
#[cfg(test)]
#[path = "<module>_tests.rs"]
mod tests;
```

A module that is a directory has its tests in a `tests.rs` inside it.
Please stick to these names, as the architecture test uses them to tell
test code from production code.

## Other recipes

`just --list` shows every recipe with a line on what it does. A few you
might want that didn't come up above:

- `just bundle-gadget <name>` builds the gadget in `gadgets/<name>/` and
  packs it as `<name>.torchsnap`, the file you install or hand on.
- `just check-wit` is a quick check of the WIT definitions.
- `just coverage` runs the root workspace's tests with coverage and
  writes HTML and `lcov.info` to `target/coverage/crates/`.
- The app icon has recipes of its own. `just app-icon-candidates`
  rebuilds the icon candidates from the Snappy emblem, and
  `just app-icon-compile` compiles the chosen one for macOS (on a Mac
  with Xcode's Icon Composer). `just app-icon-linux` turns it into the
  Linux icons (needs `rsvg-convert`). `assets/app-icon/README.md` has
  the details.

## The crates

The app is one Cargo workspace at the repository root. Its members are
the crates under `crates/` and two tools, `tools/cargo-torchsnap` and
`tools/sign-update`. They also depend on a few crates in `gadgets/`, the
second workspace, which the host and the gadgets share. This section
shows how the crates fit together and which rules keep them apart.

### What depends on what

![The crates of the root workspace in layers, with the crates of gadgets/ they depend on](development/crates.svg)

The picture shows the crates in layers by role: the app on top, the
gadget host below it, the foundation under that, the crates of
`gadgets/` that host and gadgets share, and the tools beside them. An
arrow points from a crate to one it depends on. Arrows that a longer
path already implies are left out, so the picture draws no arrow from
the app to `torchsnap-base`, which the app reaches through
`torchsnap-gadget-host`. Only normal dependencies count, as in the
architecture test below.

`just docs-crate-pictures` redraws the picture from `cargo metadata`. It
needs Graphviz (`dot`). Run it after you add a crate or change a
dependency between crates, and commit what it writes to
`docs/development/`. A new member of the root workspace needs a layer
and a line in `CRATES` of `tools/draw-crates`, and `just test-tools`
fails until it has them. The SVG carries its own subset of Inter
(`docs/development/fonts/`), so it shows the same text on a machine
without the font.

### What each crate holds

Every crate has a README next to its `Cargo.toml`. It opens with a short
introduction to what the crate is for. Then it explains how the crate
works and where to start a change. We describe each crate only there, so
there's one place to keep up to date.

The picture above names every crate, and its directory holds the README.
Start with [`crates/torchsnap-app/`](../crates/torchsnap-app/README.md)
for the program itself, or with
[`crates/torchsnap-gadget-host/`](../crates/torchsnap-gadget-host/README.md)
for how the gadgets are run. The tools of the workspace have a README
too, such as [`tools/cargo-torchsnap/`](../tools/cargo-torchsnap/README.md).
[gadgets/README.md](../gadgets/README.md) introduces the crates of
`gadgets/` that the host shares with the gadgets.

### One search through the crates

The crates are easiest to see at work. Here is one keystroke in the
launcher, answered by a gadget that reads its database. Solid
arrows are calls, dashed ones answers.

```mermaid
sequenceDiagram
    autonumber
    participant App as app
    participant Host as gadget-host
    participant Runtime as gadget-runtime
    participant Gadget as gadget
    participant UiHost as gadget-ui-host
    participant Services as gadget-services
    participant Storage as storage
    Note over App,Storage: When the app starts
    App->>Host: load the gadgets
    Host->>Services: build each gadget's caps
    Host->>Runtime: WasmGadgetBridge::new(caps, links)
    Note over App,Storage: When a gadget is turned on
    Runtime->>Services: open the database through the SQL cap
    Services->>Storage: GuestDatabase::open
    Note over App,Storage: Every keystroke
    App->>App: LauncherPort::search
    App->>Host: GadgetHost::begin_search(sink)
    App->>Host: GadgetHost::run_search(search, query), in a task
    Host->>Host: route by prefix, or fan out
    Host->>Runtime: search
    Runtime->>Gadget: query.answer()
    Gadget->>Runtime: query on its sql-storage handle
    Runtime->>Storage: GuestDatabase::query
    Storage-->>Runtime: rows
    Runtime-->>Gadget: rows
    Gadget-->>Runtime: rows tree as JSON
    Runtime->>UiHost: check the untrusted tree
    Runtime-->>Host: GadgetResponse
    Host-->>App: SearchMessage through the ResultSink
    App->>App: convert_message, apply_message
```

A gadget's "caps" are its capabilities: the host services its manifest
grants it, such as its database or HTTP to certain sites. The table
names where each numbered step happens. A path is below the `src/` of
the crate that runs the step.

| Step | Where |
|------|-------|
| 1 | `start` in the app's `adapters/core.rs` calls `load_gadgets` in `loading/loader.rs` of `torchsnap-gadget-host`. |
| 2 | `register_with_caps` in `gadget_host.rs` and `build_provisioned_caps` in `capabilities.rs` build the gadget's capabilities. |
| 3 | `loading/loader.rs` creates the `WasmGadgetBridge`, which implements `Gadget`. |
| 4 | `open_database` in `bridge/start.rs` calls `SqlStorageCap::open_cut_by`. |
| 5 | `GuestDatabase::open` in `guest_sql/database.rs` runs the migrations and keeps the connection on a worker thread. |
| 6 | `start_search` in `windows/launcher/view.rs`. |
| 7 | `CoreLauncher::search` in `adapters/launcher.rs` begins the search and runs it on the runtime of `torchsnap-base`. |
| 8 | `GadgetHost::run_search` in `search/run.rs` asks every gadget on a blocking thread of its own and drops the answers of an older search. |
| 9 | `search` belongs to the `Gadget` trait, in `host_api/gadget_contract.rs` of `torchsnap-gadget-services`. |
| 10 | `WasmGadgetInstance::search` in `runtime/instance.rs`, on wasmtime. |
| 11 | The `sql-storage` host import in `runtime/host/sql.rs` of `torchsnap-gadget-runtime`. |
| 12 | `GuestDatabase::query` in `guest_sql/database.rs`, on the worker, under the rules of `torchsnap-gadget-sql`. |
| 15 | The gadget builds the rows with `torchsnap-gadget-ui` and `torchsnap-ui-kit` through the SDK. |
| 16 | `convert_answer` in `ui_tree.rs` checks them with `validate_results_with` of `torchsnap-gadget-ui-host`. |
| 18 | `ResultSink` is in `host_api/sinks.rs` of `torchsnap-gadget-services`. |
| 19 | `convert_message` in `adapters/launcher.rs`, `apply_message` in `windows/launcher/view.rs`. |

The runtime holds the gadget's database itself, so a query goes
straight to `torchsnap-storage`. The other imports, such as HTTP, the
filesystem or settings, go through the gadget's capabilities in
`torchsnap-gadget-services`.

### The architecture rules

The layers above only hold if nobody adds a dependency across them. The
architecture test in `crates/torchsnap-architecture/` makes sure of
that, and of a few rules about the source code too. `just test` runs it,
and `cargo test -p torchsnap-architecture` runs it alone. Each rule is a
function over a parsed file or over plain data, and next to it a test
plants a violation, so you can see what the rule matches.

The dependency rules read the resolved graph from `cargo metadata` for
the targets in `SHIPPED_TARGETS`. Only normal dependencies count, not
dev-dependencies or build-dependencies. What each crate may not reach
is the table `CRATE_RULES` in
[`tests/architecture/dependencies.rs`](../crates/torchsnap-architecture/tests/architecture/dependencies.rs),
and ADR 77 names the borders it keeps.

So `torchsnap-app` is the only crate that sees the host logic, the
platform and the UI together, and calls into the operating system go
through `torchsnap-platform`. GPUI itself depends on `objc2`, which is
why that ban is on direct dependencies only.

Inside the host logic, each crate may depend directly only on the crates
its row in `CORE_FAMILY_LAYERS` names
(`tests/architecture/dependencies.rs`). A new dependency between them
fails until you add it to the row. A new `torchsnap-*` crate is banned
for the small crates until you add it to the `*_MAY_USE` list of the one
that should use it, in the same file.

The test checks more than dependencies. A few examples:

- No gadget depends on `torchsnap-gadget-ui-host`. Only the SDK names it,
  behind its `testing` feature.
- A window module under `torchsnap-app/src/windows/<name>/` names no
  other window, no adapter and not the bridge. What several windows draw
  lies in `torchsnap-app/src/components/`, which names no window, adapter or
  bridge either. `src/services/` names no window and no adapter.
- `torchsnap-ui` doesn't use product words such as Torchsnap, gadget or
  launcher outside a few files, such as its theme, so its components
  take their strings as parameters.
- The app and the ui crate take text sizes and corner radii from the
  theme's metrics, such as a `Metrics.text_*` size, not from raw numbers.
- Every Rust file of the crates starts with the MPL header, and no
  source prints with `println!` or `dbg!`. Output goes through the `log`
  crate.

Some rules are clippy lints instead, because only one place may make a
certain call. Only `src/shell/registry.rs` of the app calls
`.remove_window()`, for example, which `crates/torchsnap-app/clippy.toml`
enforces.

## Where a piece of the app belongs

This section helps you find the place for new code in `torchsnap-app`, and
the code you're looking for. Start by asking whether it belongs to one
window.

Each window of the app, such as the launcher or Settings, has a folder under
`src/windows/`, and those folders are laid out alike. `view.rs` holds the
view, `window.rs` says how the window is set up, and `keys.rs` holds its
actions and key bindings. What only this window draws goes into its
`components/`.

Once a second window draws a component, move it to `src/components/`. A
window imports no other window, so this is how two of them share something.
The welcome window builds its preview of the launcher that way.

Code outside the windows goes by what it is. State that windows observe is a
model in `src/models/`. Code that no window watches for changes, such as the
jobs that decode result icons, is a service in `src/services/`. What belongs
to the process as a whole, such as the start order or the tray, is in
`src/app/`.
The [app's README](../crates/torchsnap-app/README.md) introduces the other
folders.

> [!NOTE]
> [ADR 213](adr/0213-place-each-module-of-the-app-by-who-uses-it-with-one-layout-for-every-window.md)
> gives the rule that says where a module goes, and the reasons for it.

## Lints

`just lint-workspace` runs everything a change has to pass besides the
tests. In order, it runs:

1. `cargo clippy --workspace --all-targets -- -D warnings`.
2. The same clippy in the release profile, without the test targets.
   This catches code under `cfg(debug_assertions)` and imports only one
   of the two profiles uses.
3. A scan for colour literals.
4. A check of the test-support features.
5. `cargo doc` over the workspace with private items and
   `-D warnings`.

Both clippy passes stay workspace-wide. A pass over a single package
resolves its features alone and rebuilds much of the graph a second
time.

Some lints are stricter in some crates, and it helps to know them before
you write code there:

- `torchsnap-platform`, `torchsnap-clipboard`, `torchsnap-ui` and
  `torchsnap-app` each have a `clippy.toml` that bans calls that block a
  thread, such as `std::thread::sleep`, `std::process::Command::output`
  or `Receiver::recv`. The app also bans the handle types of the host
  logic outside `adapters/`.
- `unwrap_used` is denied in platform, clipboard, markdown, ui and app. Use
  `expect()` with the reason it cannot fail.
- `let_underscore_must_use`, `map_err_ignore` and `unused_result_ok` are
  denied in every crate under `crates/`, tests included. A result that
  nobody needs goes through `torchsnap_base::best_effort::discard`, with
  the reason. The lints don't see an `Option` dropped with `.ok()`, so a
  reviewer looks for those.
- A justified exception is an `#[expect(lint, reason = "...")]`, never an
  `#[allow]`.

The colour scan fails on `rgb(`, `hsla(` and the like, and on struct
literals of `Hsla` and `Rgba`, in the app, ui and platform crates.
Colours come from the theme, also in tests. The exceptions are the
theme itself under `crates/torchsnap-ui/src/theme/` and the app's
`src/windows/tokens.rs`, which holds the few colours only the app uses.

The rustdoc step fails on any warning, such as a broken doc link or
text in angle brackets that rustdoc reads as an HTML tag. Write such
text in backticks. A public item's docs may link a private one, since
the step documents private items too. A doc link to an item that exists
only under `cfg(test)` doesn't resolve, so name it in backticks without
a link. `just lint-gadgets` runs the same steps over the gadgets
workspace.

## Errors

ADR 103 sets how errors are built: `thiserror` types at crate
boundaries, and `anyhow` inside a crate. A `?` on an error from another
crate, the standard library or the operating system gets a `.context()`
that names the step. A `?` on a function of our own code gets one only
when the caller knows something the callee does not, such as which file
or which gadget. A few rules come on top, about how a failure is worded
and where the chain of causes shows up.

A failure is told in three kinds of text, and each has its own form:

- **The log message** is for somebody who reads the log file. It starts with a
  verb in the past tense, or with `Could not` for a failure: `Could not read the
  icon file /a.png: permission denied`. ["How a message
  reads"](#how-a-message-reads) has the details.
- **The text for the user** is one sentence, `Could not <do what>: <reason>`:
  `Could not change the network: no ZeroTier token is configured`. It has no
  full stop and no names from the code. Where "Could not" reads wrong, write a
  plain sentence such as `The gadget is turned off`. The launcher puts the
  entry's title or the gadget's name in front (ADR 216).
- **The reason** is what `.context()` and the `Display` of an error type hold.
  It names the step in lower case and in the simple present, so that it
  completes "while attempting to ...": `open the database`. A state such as
  `the request timed out` is fine too. Both can stand behind the colon of the
  other two.

These rules say where each text goes:

- The install review, the footer of the system commands and the WIT errors a
  gadget receives keep their short wording. The chain goes into logs and into
  copied details, never into those texts.
- In the sentence for a failed call of a gadget the chain is the reason behind
  the colon.
- When a gadget crashes during an action, the launcher footer says that it
  stopped working. Which call it was and why it failed is in the log, and the
  wasm backtrace goes into the `trap` field of the call's record, in the
  console and in the log file.
- A `PortError` holds the sentence for the user and the cause.
  `PortError::detail()` renders the chain where a view draws it or a log
  line is written.
- A capability call that fails for a gadget writes a warning with the
  whole chain to the developer console, as that gadget. The WIT error the
  gadget receives keeps its short text.

### Names of error types

The suffix of an error type says what it is for, and the variants inside
use one set of words, so a match reads the same in every crate.

- `Error` is what an operation returns in `Err`, such as `BridgeError`
  or `HttpCapError`. A check that finds a broken rule returns one too,
  such as `DisplayNameError`. A host type that mirrors an SDK error
  carries `Cap` in its name (`FilesystemCapError` next to the SDK's
  `FsError`), so an import can't pick the wrong one.
- `Problem` names what a check found wrong in a value someone wrote down,
  such as a search prefix (`PrefixProblem`) or a shortcut
  (`ShortcutProblem`).
- `Refusal` names a party that declined a request under its policy, such
  as the gadget UI check (`gadget_ui_host::Refusal`).
- `Failure` is a failure kept as data and not returned through `?`, such
  as a gadget the loader skipped (`LoadFailure`).
- `Outcome` is how a finished piece of work ended, successful or not,
  such as `InstallOutcome`. Where a value came from is an `Origin`.
- `Reason` is a closed set of causes for a state that is no error, such
  as `EndReason` of a view session.

For limits and denials, variants use these words:

| Word | Means | Carries |
| --- | --- | --- |
| `TooLarge { limit }` | bytes | the limit in bytes |
| `TooMany { limit }` | a count | the limit |
| `TooLong { limit }` | text | the limit in characters, or in bytes where the message says so |
| `Denied` | a rule does not allow it | nothing, or the text of the rule |
| `TimedOut` | a deadline passed | nothing |

Where one enum holds several limits of the same kind, a variant names its
subject (`TooManyNodes`, `ActionTooLarge`). Variants that mirror the WIT
keep the WIT's names.

## The log file

Torchsnap's records go to two places: the developer console, which shows
them while it is on, and the log file `torchsnap.log` of a release build.
Gadgets, the gadget runtime and the rest of the app all write into one
collector, `Collector` in `torchsnap_base::console`. This part explains how
a record gets there and what happens to it, so you know where to look when
you add a record or change how one is written.

### How a record reaches the collector

There are three ways in, one per kind of writer:

- The gadget runtime and the host crates write through a `Log` handle.
  `Log::for_gadget(id)` gives a handle that puts the gadget on each record,
  and the `record!` macro formats nothing while nobody takes the record.
- The app, UI and platform crates, and GPUI, use the `log` crate. The app's
  logger in `crates/torchsnap-app/src/logging/log.rs` is the one `log`
  implementation of the process. It hands records to the collector through
  `record_log` and writes them to stderr and to the file.
- Gadgets write through the WIT `logging` import, which ends in
  `Collector::record_guest`. The host adds the gadget's id and the
  operation of the running call, so a gadget passes no ids.

Writing a record takes one lock for as long as it takes to push a pointer
into the ring. It does no I/O, calls no gadget and waits for no reader, so
any thread may write, the main thread included.

The ring exists only while the console is on (`dev_console.enabled`, off by
default). With the console off, the collector holds no buffer and takes no
record. `settings::console_start::start(store, notifier)` builds the
collector from the stored setting and follows it from then on. Call it
before anything that can log, so that a start with the console on holds the
records of the start itself.

The console reads through a `Subscription`, which is only a position in the
ring. Its first read returns what the ring holds and later reads return what
came after, both from the same read under the same lock, so nothing falls
between them and nothing comes twice. A slow reader costs nothing but its own
count of missed records.

### What a record holds

A record is flat and reads on its own. It has a sequence number, a time, a
level, an origin (`Host` or `Guest`), an optional gadget id, a target, a
message, typed fields, an optional duration, an optional operation id, its
threads and its details. The origin says who wrote the record and the gadget
id says which gadget it is about, so a host record about a gadget has both.
The target is a dotted name such as `gadget.load` for records written through
a handle, and the module path for records from the `log` macros.

There are no spans and no parent links. Something that takes time is an
`Operation` (`log.op("target")`): it collects fields with `field`, times
steps with `time` and `try_time`, and writes exactly one record when it
ends. `finish` writes Info with the duration and the fields, `fail` writes
Error with the error chain, and an operation dropped without either writes
Warn. Records written while it runs carry its id. While the collector takes
nothing, an operation reads no clock and takes no id.

A watchdog looks at the open operations once a second. One that has been
open for 5 s gets one Warn record that says it is still running. It tracks
at most 256 open operations. With a log file it also watches operations
that started while the console was off, so a call that hangs leaves its
line in the file.

The collector caps what it holds: a message at 4 KiB, a field key at 64
bytes and a text value at 512 bytes, keeping head and tail of what it cuts.
A record has no limit on its field count. A record larger than the ring's
byte budget loses its last fields and ends with `fields_left_out=<count>`.

Details are named, multi-line texts that the row does not show and a copy
of the record includes: at most 4 per record, a name of up to 32 bytes and a
text of up to 64 KiB. The stack of an error or a warning is one, named
`stack`. It is captured when the record is written and turned into text only
when somebody reads it. A host record captures one while the console
collects, and also with the console off when the log file takes the record.
A record about a gadget captures one for the console only. Each writer
captures at most 20 stacks a second for errors and 5 for warnings.

### Which records go where

The app's logger applies a threshold per destination, by the record's
target:

| Destination | Torchsnap's crates (`torchsnap*`) | Other crates |
|---|---|---|
| Console, while it is on | every level | warn and up |
| Log file, release builds | the level `log_file.level` chooses | warn and up, or the chosen level when it is stricter |
| stderr, debug builds | info and up | warn and up |

Gadget records follow the same idea. In a debug build, a gadget's records
from info up also go to stderr as `torchsnap <LEVEL> gadget:<id>:
<message>`, without fields or duration. That is why the WIT `enabled`
answers yes for info and up in a debug build even with the console off.

### The file writer

`crates/torchsnap-app/src/logging/file_log.rs` has two parts. `LogFile` does the
I/O: it creates the directory and the file with the first line, rotates at
5 MiB and opens files without following a symbolic link at the last
component. A rotation only renames files. The writer compresses the file
that was `.1` in chunks of 64 KiB and looks at its queue between two chunks,
so a line never waits for a whole compression. `FileSink` puts the file
behind a queue of 256 lines and a writer thread. The logger runs on every
thread, the main thread included, and a stalled disk must not stall the UI,
so a full queue drops the new line.

The line of an error, and of a warning from Torchsnap's own crates, ends
with `stack=` and the frames of the code that wrote it, joined by ` | `. A
line takes at most 40 frames and 8 KiB of them, cut at whole frames. The
writer thread resolves the frames. Records about a gadget carry no stack,
as a gadget can provoke them at will. Over 60 s the file takes at most
960 KiB of stack text for errors and 320 KiB for warnings, counted apart so
a burst of warnings cannot use up what errors need. Over its share, a line
goes in without its stack and one note says so.

`stack=` is always the last field, and frames contain `=`. A message can
contain ` stack=` too, so a tool that reads the file splits a line at the
last occurrence (`rsplit_once(" stack=")`).

### Crash reports

The panic hook in `crates/torchsnap-app/src/logging/crash.rs` logs every panic as
an error record, `panic: <message> (<location>)`, with the stack of the
panicking thread on its file line. A panic that counts as a crash also
writes `crash.log` next to the log file, debug builds included. Only the
last crash is kept.

The hook runs before a panic unwinds, so it cannot see a `catch_unwind`
further up. It sorts panics by where they happen:

- Inside `torchsnap_base::panics::recovering`, the scope of code that
  catches panics on purpose (the delivery of a settings change to a
  gadget), a panic counts as recovered. So does a panic on a thread of
  core's tokio runtime, which catches the panics of its tasks.
- A second panic while the first one unwinds inside such a scope (a
  destructor that panics) ends the process, so it counts as a crash.
- Every other panic is a crash: on the main thread, on GPUI's executor
  threads and on any thread the hook does not know, also when it ends only
  that thread.

A recovered panic writes no `crash.log`, so it neither reports a crash nor
replaces the report of an earlier one. The hook remembers the last three
panics of the process, and a crash report lists them under `panics before
this one:`, since a recovered panic is often the cause of the crash that
follows.

> [!NOTE]
> A panic that aborts the process on a runtime thread anyway, for example
> one that cannot unwind out of an `extern "C"` frame, is reported as
> recovered. The hook cannot tell it apart, so `crash.log` is not written
> and the cause is in the log file.

The next console window that opens after a crash shows one Error record,
target `app.crash`, with the path of the report. The console reads the
`message:` line of `crash.log` for it, so the report keeps its key names. A
marker `crash.seen` next to the report keeps the note from showing twice.
While the console is off, the note waits.

### Records worth knowing

Every mascot draw of the launcher writes one Debug record with the target
`torchsnap_app::mascot`. Its fields say why the launcher shows this
costume: `pool` and `share`, `character` and `variant`, `occasions` (the
conditions that held), `recent` and `excluded` (the characters left out as
recently shown) and `decode`, the time it took to decode. Filter the
console for `mascot` to see them.

### How a message reads

Somebody reads a record to learn what happened, often from the file alone.
So a message says what came of something, not only that a call ran:
`Searched 7 gadgets`, `Checked for updates: 0.19.0 is the newest`,
`Skipped version 1.2.0 of the gadget: it runs on macOS only`.

- Start with a verb in the past tense and a capital letter: `Opened`,
  `Dropped`, `Skipped`. A proper name may stand first. A failure starts
  with `Could not`: `Could not read the icon file /a.png: permission
  denied`.
- Name the thing, and give the reason where a reader would ask why:
  `Passed over a clipboard copy marked as secret`.
- Write every name, id, count and reason as a field too, even when the
  text says it, so a reader can filter by it:

  ```rust
  log::warn!(
      path:% = path.display(), reason:% = error;
      "Could not read the icon file {}: {error}", path.display()
  );
  ```

- Leave the gadget's name out of the text. The record of a gadget shows
  its id as the source.
- One failure is one record, and an Error record carries the cause. Where
  an `Operation` covers the work, fail the operation and write nothing
  beside it.
- Use the words a user knows, such as "open view" for a view session.
- Read or compute nothing only for a record that nobody takes.

### Rules for a new record

What reaches the log file, `torchsnap.log`, follows a few rules
(ADR 98). They matter whenever you write a log record.

By default the file gets every `warn` and `error` record of the host and
of the gadgets, also while the developer console is off. The setting
`log_file.level` changes the lowest level it takes. The record of a start,
`Started Torchsnap <version>`, is in the file at every level but `off`, so
you know which version wrote it (ADR 211).

Records of what a user did often hold a URL, and a URL often holds a key or
a token. Pass such a text through `console::urls_without_secrets`, and
never put clipboard contents in a record.

Write through `Log::write`, `record!` or an `Operation`, or through the
`log` crate, which reaches the file by the same rules. Don't read the log
setting yourself: ask the collector's `wants` or the logger's `enabled`
before you format. With the level `off`, no record reaches the file. The
first steps of a start are an exception: the setting isn't read yet, so the
file takes their warnings and errors at any level.

Every variable part of a line goes through `console::file_text`, which
escapes control characters and cuts the text to a cap. A record's fields
reach the file as the console shows them (`console::file_fields`). A new
place that writes to the file takes its text from these two functions.

An operation is one call, with its records. A thread groups the records
of one thing that spans several calls, such as a gadget's request, an
open view, an install or an update (ADR 88). The file line shows them
as one field, `thread=request:12,session:3`. To put a record in a thread,
write through `Log::with_thread(key)` or `Operation::with_thread(key)`
with a `ThreadKey`. A crate that only uses the `log` crate writes
`log::info!(thread = key.as_str(); "...")`. A new kind of thread is a
new variant of `ThreadKind`. A gadget's own records can't set threads.

A gadget must not be able to push the host's own records out of the
file. So the host limits two kinds of lines for each gadget:

- the lines the gadget writes itself;
- the host's records the gadget can cause as often as it likes: those of
  its capability calls, such as an HTTP request, and the warnings about
  its answers, such as a refused effect or catalog.

Each kind may take 600 lines and 320 KiB per minute and gadget, and its
messages are cut to 1 KiB. Warnings and errors have a budget of their own,
so a flood of `info` lines can't push them out. All other host records are
cut to 4 KiB and have no limit.

The host tells the second kind by two things: the record is written for a
gadget (`Log::for_gadget`), and its target says what it's about. A target
under `gadget.cap.`, such as `gadget.cap.http`, is a capability call. A
warning about an answer uses one of the targets that `file_limit.rs` lists,
such as `gadget.effect`. So when you add a host record that a gadget can
cause, write it for that gadget and give it such a target. Otherwise the
limit doesn't apply, and the gadget could fill the file with it.

In a test that needs the file's records, call `Collector::set_file_mirror`
on the test's own collector.

## Platform services

The app never calls the operating system directly. Every service it
needs, such as opening a URL or registering a global shortcut, is a trait
in `crates/torchsnap-platform/src/lib.rs`, with one implementation per
system. That keeps the rest of the code the same on every system and
lets tests swap in a fake.

`Platform` holds the services any thread may call, such as `Opener`,
`Clipboard` or `Trash`. `MainThreadPlatform` holds the ones that must
stay on the main thread, such as `Hotkeys`, `Tray` or `OverlayWindow`.
Events that start in the operating system, such as a hotkey press or a
forwarded launch, leave through the `PlatformSinks` the platform is
built with.

A new service is a trait plus an implementation per system, one file
each:

- `macos/<service>.rs`, compiled on macOS only.
- `linux/<service>.rs`, compiled on Linux only. A new service gets its
  Linux implementation right away, and `linux::build` in `linux/mod.rs`
  puts it in place.
- `unsupported/<service>.rs`, which answers every call with
  `PlatformError::Unsupported`, and a query as a system without the
  service would.
- `fake/<service>.rs`, for tests.

A service whose code is the same on every system lives once at the
crate root and gets what differs as a value. `resources.rs` is one, with
each system's install layout passed in. A shared implementation that
needs Unix calls lives in `unix/`, such as the guard against a second
instance of the app.

Some features exist on one system and not on another, such as the Dock
or a login item. `Platform::features` says which ones the platform has.
The UI builds a row, a start step or a launcher entry only for a feature
that exists, so a missing feature never shows up as an error. Add a
field only when a row, a start step or a launcher entry reads it.

macOS has every feature (`Features::ALL`). On Linux, `linux::build`
starts from `Platform::unsupported()` and puts in each service that has
a Linux implementation, such as the opener, the tray or the launcher
window. The system commands, such as locking the screen or emptying the
trash, depend on the desktop. There `linux::build` turns a feature on
when the session has a way for that command, so the launcher only offers
what works.

The app compiles for macOS and Linux. Its code branches on
`cfg(target_os = "macos")` and `cfg(target_os = "linux")`, with no
branch for other systems (ADR 151). The crates of the host logic,
`torchsnap-platform` and `torchsnap-clipboard` also compile on Windows,
and a CI job checks that. So a dependency or an import that only exists
on Unix shows up early.

Tests build a `Fake`, take `platform()` or `main_thread()` from it and
hand those to the code under test. `Fake::state()` scripts what the
services answer, `Fake::calls()` lists what the code did, one
`Trait::method args` string per call, and `Fake::fail("Trait::method")`
makes an operation fail. The fake has tests of its own only for the
rules it copies from a real service, such as how hotkeys pause and
resume. The tests of the code that uses the fake cover the rest.

### Linux desktops

On Linux, a service can work differently from one desktop to the next.
To keep that from spreading through the code, one function chooses:
`linux::build` in `linux/mod.rs` is the only place that picks a Linux
implementation (ADR 156). It reads what the desktop session offers from
a `LinuxSession` (`linux/session.rs`), built once at start. It holds
facts such as the programs on `PATH` and the names that programs hold on
the session's D-Bus. Each
implementation that depends on the session has
`fn from_session(&LinuxSession) -> Option<Self>`, which returns `Some`
when the session has what it needs.

A Linux service meets a difference between desktops in one of three
ways, and its module doc names which one:

1. **Value.** Only data differs, such as a theme name or a path.
   `linux::build` works it out once from the session, and one
   implementation takes it.
2. **Split.** The behaviour differs. There is one implementation per
   mechanism, each with `from_session`, and `linux::build` takes the
   first that returns `Some`, or the unsupported one when none does. The
   general way, such as a freedesktop standard, comes first. Where it does
   the wrong thing on a desktop, that desktop's own way goes before it, with
   the reason in a comment: on Plasma, `gio trash` is installed but fails.
3. **Chain.** A fallback that is only known when the call runs. The
   method tries its steps in order, each step a function of its own, at
   most two steps in one method. A step runs only if the one before
   can't have had the effect.

A few things never happen in this code:

- a branch on `XDG_CURRENT_DESKTOP` or a desktop name, except where a
  specification defines its use, and in logs;
- a read of the session's environment outside `linux/session.rs`;
- a check of what the session offers outside a `from_session`;
- a `Features` field set from a field of the session. A feature is on
  because `linux::build` found a way for it;
- a trait whose implementations copy a method that doesn't differ
  between them.

We look again before it lands when a chain would get a third step, an
implementation would copy a sibling's method unchanged, or a value would
need code instead of data. A commit that adds a desktop's way names
which of the three it is.

| Service | Way | Implementations |
|---|---|---|
| `OverlayWindow` | split | `X11Overlay` (X11), `DialogOverlay` (Wayland), `Unsupported` |
| `Opener` | chain, when it reveals a file | `XdgOpener` |
| `UserSession`, `DarkMode`, `Trash`, `ScreenSaver`, `DiscDrive` | split, for each command | one file per way in `linux/system_actions/` |
| `Clipboard` | split | `DataControlClipboard` (Wayland with data-control), `X11Clipboard` (X11, and Xwayland on other Wayland desktops), `Unsupported` |

The two clipboards, and the one of macOS, live in
[`torchsnap-clipboard`](../crates/torchsnap-clipboard/README.md) (ADR 164),
so the check of the session is a function in `linux/clipboard.rs` and not
a `from_session` of theirs.

The system commands are split further than the other services, because a
desktop can lock the screen in one way and restart in another. Each file
in `linux/system_actions/` is one way, such as logind or GNOME's session
manager, and names the calls it makes. `system_calls` in `linux/mod.rs`
takes the first way that exists for each command. To support another
desktop, add a file for its way and pick it there. A test hands
`system_calls` a made-up session and compares the calls, so nothing
happens to your computer.

### The launcher window

The launcher isn't an ordinary window. It has no frame and no title bar,
it comes up over your other windows when you press its shortcut, and it
takes the keyboard at once. On macOS it does that without making
Torchsnap the active app, so the app you came from stays active. Each
system has its own way to get such a window, so the launcher goes
through a service of its own, `OverlayWindow`.

The service knows nothing of GPUI. `creation()` says what kind of window
to open, a pop-up or a dialog. `place` says whether the platform already
moved and sized the window, or whether the app has to size it through
GPUI. `crates/torchsnap-app/src/shell/overlay.rs` is the one place that
turns both answers into GPUI calls.

On macOS, the launcher is a pop-up that AppKit places. On Wayland, it's
a dialog without a parent, which the desktop places, and the app only
sizes it. GNOME, for example, centres it. On X11, it's the same kind of
dialog, and the app moves it to the monitor under the pointer (ADR 158).

On Wayland, GPUI learns which display the window is on only once the
window is shown. So the registry fits the window again when its display
turns out smaller (`refit_when_the_display_shrinks` in
`shell/registry.rs`).

## Threads, ports and adapters

The app's code runs in two places, and much of `torchsnap-app` is about
getting from one to the other. This section explains the two places,
the ways between them and the pattern the windows use to reach the host
logic.

The first place is GPUI's main thread. Every window and every model
lives there. A model is the state behind a window, such as the list of
gadgets that Settings shows. GPUI's state isn't `Send`, so no other
thread may touch it.

The second place is the tokio runtime of the host logic
(`torchsnap_base::runtime`). The gadgets, the updater and the installer
do their work there, as async tasks or as jobs on a pool for blocking
work. The main thread must never wait for that work, or every window
would freeze while it runs.

So every call between the two places crosses threads. The app has one
crossing for each direction, both in `src/bridge/`.

### From a model to the host logic

A model starts work in the host logic through its `BlockingPool` (in
`bridge/call.rs`), which takes a blocking job. The job runs on the host
logic's runtime. The model gets a GPUI `Task` back and awaits the result
on the main thread. Dropping the task cancels a job that hasn't started
yet. A job that already runs goes on to its end, and nobody hears its
result.

Some results arrive over time, such as each change of the settings. A
model usually follows such a stream with `bridge::pump`, which hands every
item to the model on the main thread.

Pictures that a gadget or a website supplies are decoded off the main
thread as well, through `call_image_decode`. They run on a pool of their
own that no gadget call uses. When that pool is full, it refuses the job
with `BridgeError::PoolFull` instead of letting it wait.

The same pool runs the transformations that gadgets start through the
`images` interface, each in the gadget's share of it.

A gadget can also store pictures in its database. The UI does not get the
bytes of such a picture, only an object it can read them from. The decode job
does that reading too, so the main thread never waits for the database.

### From the host logic to the UI

Sometimes the host logic needs the UI, such as when it asks the app to
open a window. The platform also reports events from threads of its own,
such as a hotkey press. Both go through `MainThread`
(`bridge/main_thread.rs`), which takes a closure from any thread and runs
it on the main thread.

- `post` queues the closure and returns at once.
- `ask` waits up to two seconds for the closure's answer. Once the app
  has begun to quit, it fails at once with `ShuttingDown`.
- After a `TimedOut`, you don't know whether the closure ran.

`ask` blocks the thread that calls it. So call it from the blocking pool
or from a plain thread. Never call it from an async task, where the wait
would hold a thread of the runtime.

### Ports and adapters

Most models don't name the host logic at all. Each one reaches it
through a trait of its own in `src/ports/`, its port. A port takes and
returns plain data, never a GPUI type. A call that opens something with a
lifetime, a search or a view, returns a handle to it instead, and dropping
the handle cancels the search or closes the view.

The adapters in `src/adapters/` implement the ports over the host logic. In
tests, a model gets a fake port from `src/test_support/` instead. Windows
never name an adapter or the bridge, and the architecture test makes sure
of it.

The maintenance model and the Welcome window's model are the
exceptions. They hold the stores of the host logic they show and have no
port.

A port call that takes its time, because it reads a file or waits for a
gadget, blocks its caller. The model or service that makes the call keeps
it off the main thread: it runs the call on a `BlockingPool`, usually the
one `AppPool::of` hands out, and gets a GPUI task back. Dropping the task
cancels a call that no thread has taken yet.

A page that loads something keeps the task in a field. When the page closes,
the load goes with it, as nobody waits for its answer. Something the user
asked for, such as clearing a cache, has to happen even when the page closes
first. So the model or view awaits it in a task it calls `detach` on. The weak
handle in that task finds nothing to update once the page is gone.

For a call that can fail there is `BlockingPool::run_port`. A job that
didn't finish, because it panicked or the runtime shut down, comes back
as a `PortError` with the sentence the model gave.

### Test seams instead of test-only code

Production code carries no test-only variant, field or hook. A test
steers a production path through a seam the app uses as well, or it
reads a result the path already returns.

`BlockingPool` is the main example. The app runs it on the host logic's
pool or on the image pool. A test hands in a `JobRunner` of its own from
`test_support::pools`, which can run a job on GPUI's executor, lose it
or hold it back. The crates below the app follow the same rule, such as
`WasmGadgetBridge` with its `StartProbe`, which a test installs to see
how far a start has got.

## Opening and closing windows

All windows of the app open and close through one registry,
`src/shell/registry.rs`. A window implements `WindowSpec`
(`src/shell/spec.rs`) and registers with it.

- A new window is created on a later turn. `registry::open` returns once
  the request is taken, and `registry::open_then` calls back once the
  window is shown or the open failed. A second request for a window
  that is still being created doesn't create a second one.
- When the user closes a window, the close goes through `registry::close`,
  which asks the window's `may_close`. That holds for the close button the
  app draws and for the system's ways to close a window, such as Alt+F4.
  Quitting closes every window without asking.

The auxiliary windows, such as Settings or the console, draw a title bar
of their own in Torchsnap's look, on every system (ADR 155). We do that
for two reasons. First, the windows look the same everywhere. Second,
some desktops draw no frame around a window at all. GNOME, for example,
doesn't offer the Wayland protocol through which a window asks the
desktop for a frame. Without a bar of its own, a window there couldn't
be moved or closed with the mouse. So on Linux, the app asks every
desktop to leave the frame to it.

`shell::chrome::window_chrome` gives a window its bar, a `WindowChrome`
of `torchsnap-ui`. `WindowChrome` asks GPUI who draws the frame of that
window. Where the system draws it, as macOS always does, the bar has no
buttons of its own, and the system's buttons sit in it. Where the app
draws it, the bar adds close, minimize and maximize buttons, and
dragging the bar moves the window.

`src/shell/testing.rs` holds the checks that every window's tests share:
its key bindings have handlers, a closed window leaves nothing behind,
and Tab walks the controls in order. A test opens a window through its
`testing::open`, which opens it and runs the executor until nothing is
left to do.

## Searchable lists

The developer console filters its records as you type. The matching
behind it lives in `torchsnap_base::search`, so that other lists can use
it too.

The item type implements `Searchable`, which only hands out the parts to
search. The text the user typed, the needle, becomes a
`CaselessNeedle`, and its `matches` looks for it in those parts. A value that costs something to
turn into text, such as a number or a duration, comes as a `LazyText`.
Its `may_contain` says whether the needle can occur in it at all, so the
search writes the value out only when it has to.

The list also keeps a `Narrowing` and tells it about every change of the
filters. While you type on, the new text still contains the old one, and
the list checks only the rows it already shows. The console's `Record`
and `View` in `torchsnap-base` are the example to follow.

> [!IMPORTANT]
> If you build a list that filters as the user types, use this module
> instead of matching text yourself. It's built for speed: the needle is
> lower-cased once, an ASCII needle takes a byte search, and searching an
> item allocates nothing, which
> `crates/torchsnap-base/tests/search_allocations.rs` checks.
> When the search has to get faster, that work goes here, and every list
> that uses it gains.

## Accessibility

We aim for best effort (ADR 90). These are the rules the code follows
today, and new UI code follows them too.

- GPUI reports an element to the screen reader only when it has an id
  and a role. `Accessible` (`crates/torchsnap-ui/src/a11y.rs`) carries
  the role and the rest, such as a label, a value or the disabled state,
  and `apply` sets them on an element. Use `Accessible::new(role)` for a
  control that a visible text names, and `Accessible::labelled(role,
  label)` for one without such a text.
- A control that repeats on a page, such as Uninstall, takes
  `Button::aria_label` with the thing it acts on. `Button::icon` requires
  the label.
- States that several controls share have one spelling, a trait of
  `torchsnap_ui::prelude`: `Disableable::disabled`,
  `Selectable::selected` and `Sizable::small`.
- A plain string child is drawn as text the screen reader doesn't see.
  `a11y_text` (`crates/torchsnap-ui/src/a11y_text.rs`) makes a text the
  screen reader reads (`text`), a heading with its level (`heading`) or
  an alert (`alert`).
- These helpers derive the id of each text from the id of its owner, so
  give each string of one owner its own `part`. GPUI's own `text!` macro
  derives the id from the source location instead, so a function that
  several owners share would give them all the same id.
- A modal sets `modal` on its `Accessible` and traps focus with
  `FocusTrap`.

## Helper processes

Some work shouldn't run in the app's own process, such as compiling a
gadget's component. It runs in a helper process (ADR 146). The generic
part is `torchsnap_base::helper`, whose module docs describe the wire
format and the supervisor. The one helper today,
`torchsnap-helper-compile`, compiles one component per process.

The app finds each helper next to its own executable. So a debug run
needs the helpers in `target/<profile>/`, built in the same cargo call as
the app, and `just start` builds them that way. A plain
`cargo run -p torchsnap-app` builds no helper, and every gadget that
needs a compile then fails to start.

`torchsnap --check-helpers` is a hidden mode of the app that compiles a
small component in the compile helper, then exits with 0, or with 1 and
the reason. `tools/verify-bundle --check-helpers` runs it in a bundle.

> [!IMPORTANT]
> Consider a helper process for work that can take a lot of memory,
> crash or hang. In a helper, the memory goes away with the process, and
> a crash or a hang ends only the helper. Compiling a gadget is the case
> we have: without the helper, the compiler's memory would stay in the
> app until it quits. Running a gadget's SQL is the next candidate, so
> that a statement that runs too long can be stopped.

### Adding a new helper

1. Create the crate `crates/torchsnap-helper-<name>` with a library that
   implements `Helper` and `Serve`, and a `src/main.rs` that calls
   `torchsnap_base::helper::serve`. Send large bytes as the payload next
   to a request or an answer rather than in its fields.
2. Add its row to `packaging/helpers.toml`: `name`, `package` and the
   code signing `identifier`. The bundle recipes and tools read that
   table, and `just test-tools` fails for a helper crate with a
   `main.rs` that the table doesn't list.
3. Give the crate its row in `CORE_FAMILY_LAYERS` of the architecture
   test and its line in `tools/draw-crates`. Give it a README like every
   other crate.
4. Start the helper where the app needs it. This is how the runtime uses
   the compile helper (`runtime/compiler.rs` of
   `torchsnap-gadget-runtime`), shortened:

   ```rust
   let program = Program::bundled::<Compile>()
       .context("find the compile helper next to the app")?;
   let mut helper = Supervisor::<Compile>::start(
       &program,
       &engine_hash,
       Limits::new(MAX_FRAME, MAX_ANSWER),
       None,
   )
   .context("start the compile helper")?;
   helper
       .call(&(), Payload::new(wasm, length), &mut cwasm, deadline)
       .context("compile the component in the helper")?;
   helper.close(CLOSE_WAIT);
   ```

   In tests, the test binary itself serves as the helper:
   `Program::test_binary(<test path>, env)` runs one test whose body
   calls `serve_test_entry`.

## Environment variables

A few environment variables change how the app or the recipes behave.
Most are for development and tests.

| Variable | Effect |
|----------|--------|
| `TORCHSNAP_REPO_ROOT` | Debug builds only. The checkout the app reads the mascots from, by default the one it was built from. |
| `TORCHSNAP_RESOURCE_DIR` | A directory laid out like the resource directory of an install, read before the install's own. For a binary that runs outside an install. |
| `TORCHSNAP_REQUIRE_GADGET_BUILDS` | `1`: tests that load the built gadgets fail for a gadget without a build instead of skipping it. See [Gadget builds in the tests](#gadget-builds-in-the-tests). |
| `TORCHSNAP_CONTAINER` | The container engine of the recipes that build in a Linux container. By default podman, or Docker when podman is missing. |
| `TORCHSNAP_BANG_URL` | The URL `just asset-bang-data` downloads the bang database from. |
| `TORCHSNAP_GPUI_SHOW` | Any value. The launcher shows 300 ms after it is set up. |
| `TORCHSNAP_GPUI_QUERY` | The text put into the search field after that first show. Only read together with `TORCHSNAP_GPUI_SHOW`. |
| `TORCHSNAP_PROFILE_DIR` | An absolute path. Settings, data, cache and logs of the instance live below it. See [Test instances](https://docs.torchsnap.app/control-api/#test-instances). |
| `TORCHSNAP_TEST_INSTANCE` | Turns the control API and its view trace on without a setting and registers no global shortcut. Refused without `TORCHSNAP_PROFILE_DIR`. |
| `TORCHSNAP_UPDATE_FEED` | An https URL the updater reads instead of the release feed. Start an installed app with `open --env TORCHSNAP_UPDATE_FEED=<url>`, since `launchctl setenv` does not reach apps opened from Finder. |
| `TORCHSNAP_UPDATE_INTERVAL` | Seconds between two automatic update checks, instead of 24 hours. |
| `TORCHSNAP_UPDATE_PUBKEY` | Only in a build with the `test-update-trust` feature: the public key the updater trusts instead of the release key. |
| `TORCHSNAP_UPDATE_REFERENCES` | Any value. The visual tests store what they render as the new references. `just test-visual-update` sets it. |
| `TORCHSNAP_DOCS_GALLERY_DIR` | The directory `just docs-gallery` writes to, by default `target/docs-gallery/`. Give an absolute path. |

Some tests read variables of their own, such as
`TORCHSNAP_REAL_UPDATE_ARCHIVE` for the ignored tests that check a real
release archive, which `just release-real-archive-tests` sets up. The
variables of the release recipes are in [releasing.md](releasing.md).

## Adding a dependency

A new dependency is quick to add, but its licence needs a look first.

1. Check the licence of the exact version that lands, and of every crate
   it pulls in. `cargo metadata --format-version 1` has a `license` field
   per package. "Dependencies" in `AGENTS.md` lists which licences are
   fine and which need a decision first.
2. Add it to the crate that uses it with `cargo add -p <crate>`. The GPUI
   crates are the exception: they pin each other to one exact version,
   so they live once in `[workspace.dependencies]` of the root
   `Cargo.toml`.
3. Commit the root `Cargo.lock` with it.
4. Run `cargo test -p torchsnap-architecture`, which fails for a
   dependency that breaks a rule above.

## Adding a runtime file

A file the app reads at run time, such as a font or a licence text,
ships in the resource directory of the install: `Contents/Resources` in
the macOS bundle, `share/torchsnap/` on Linux. It needs a line in a few
lists:

1. A `<source> <destination>` line in `packaging/macos/resources.manifest`
   and in `packaging/linux/resources.manifest`. `tools/bundle-app` copies
   the source into the bundle, and a source that doesn't exist fails the
   assembly. `just test-tools` checks that the shared files of the macOS
   list ship on Linux too.
2. If the code looks the file up, its path in
   `packaging/macos/required-resources.txt` and
   `packaging/linux/required-files.txt`. `tools/verify-bundle` checks
   each listed path in a built bundle.
3. A new directory the app resolves by name gets a `ResourceName` in
   `crates/torchsnap-platform/src/resource_name.rs`. A unit test checks
   that the lists name it.

The mascots are the exception to one file per line. A bundle holds them
as the single file `mascots.pack` (ADR 67), which `just stage-mascot-pack`
builds from `assets/mascot/`, and `just bundle` runs that first. A debug
build outside a bundle reads `assets/mascot/` directly, so a changed
mascot file needs no pack build there.

## Licences of the Rust crates

Every bundle ships the licences of the Rust crates it contains.
`just stage-rust-licences` writes them: it fetches the crates of both
workspaces, then runs cargo-about through `tools/generate-licences`
(ADR 104). `just bundle` runs it before its build. `just install`
installs the cargo-about version pinned in
`packaging/licences/cargo-about-version`.

The licences we accept are in `packaging/licences/about.toml`. A crate
whose licence isn't on that list fails the run, and adding a licence
needs a decision first ("Dependencies" in `AGENTS.md`). A new crate in
either workspace declares its `license` in its manifest. `tools/verify-bundle`
checks the app's part of the file, too. It has to name the SQLite crates
that only a native build links, so a file collected for the wrong target
fails the bundle.

A crate that builds C code may name only its own licence in its manifest, while
the C code has another one. `libwebp-sys` is such a crate. Its entry under
`[libwebp-sys.clarify]` in `about.toml` adds the licence file of libwebp, so
the bundle ships that text too. Add an entry of this kind when you add such a
crate, because the run passes without it.

`just stage-acknowledgements` then joins the third-party notices, the
licences of the fonts and icons and the crate licences into one
`ACKNOWLEDGEMENTS.txt`, which Settings opens from its About section.

## Bundle and release files

`packaging/macos/` holds what `tools/bundle-app` and
`tools/verify-bundle` read for the macOS bundle:

- `Info.plist.in` is the template of the bundle's `Info.plist`.
  `tools/bundle-app` fills in the version and the minimum macOS version.
  A new key goes into the template.
- `path-allowlist.txt` lists path prefixes that may appear in the release
  binary and in the gadgets that ship with it. `tools/verify-bundle
  --check-paths` fails on any other path below the home directory or the
  checkout.

`packaging/linux/` holds the Linux counterparts, such as the desktop
entry and the icons.

`.github/workflows/ci.yml` checks every push to `main` and every pull
request:

- `fullcycle` runs `just fullcycle` and `just test-tools` on macOS.
- `visual` runs `just test-visual` on Linux.
- `portable` checks that the crates without a UI toolkit compile on Linux
  and Windows.

The workflow runs only while the repository is public. It needs no
secrets, since releases are built on a maintainer's machine.

## Visual tests

The visual tests compare what a component or a window draws with a
picture we keep in the repository. They catch the changes a unit test
doesn't see, such as a padding that moved.

There are two kinds:

- A story is one state of one component of `torchsnap-ui`. Each story
  is a `Story` in a module under
  `crates/torchsnap-ui/tests/visual/stories/`, listed in `SOURCES` of
  `stories/mod.rs`. The module docs there have the steps to add one.
- The windows of `torchsnap-app` have screenshot tests, in
  `windows/*/screenshots.rs`.

Both render each picture in light and dark and compare it with a PNG in
the crate's `tests/references/`. A story `Button` / `primary` has the
references `button-primary-light.png` and `button-primary-dark.png`.
Linux draws glyphs a little differently from macOS, so its references
live apart, in `tests/references/linux/`.

On Linux the tests always draw with lavapipe, Mesa's software Vulkan
driver, whatever GPU your machine has. GPUs round colours a little
differently, while lavapipe draws the same pixels everywhere. Install it
with your distribution's Mesa Vulkan package, `mesa-vulkan-drivers` on
Fedora, Debian and Ubuntu. The `just` test recipes select it, so run the
tests through them.

Two things set these tests apart from other UI tests:

- **They draw with the real renderer into an off-screen texture.** The
  glyphs and pixels are the ones the app would show. On macOS that's
  Metal, on Linux lavapipe through wgpu.
- **No window opens.** Nothing appears on the screen, on macOS or on
  Linux. On Linux the tests don't even need a display server.

On Linux, the tests draw emoji with `assets/fonts/TorchsnapEmoji.ttf`,
the emoji font that a Linux install ships.

The comparison is exact to the pixel unless a test gives a `Tolerance`,
and a different size always fails. A failed run names each changed
picture and writes it to `target/screenshots/`. If only pixels differ,
`<name>.diff.png` next to it shows them in red. A picture that matches
leaves no file there.

`just test` runs the visual tests with everything else, and
`just test-visual` runs only them. After you change a component, run
`just test-visual-update`, look at the changed PNGs and commit them with
the change. The recipe also deletes
the references of stories that no longer exist. Window references have
no such check, so remove those of a deleted window test by hand.

A few helpers in `torchsnap_ui::test_support` are worth knowing:

- GPUI's test platform says that the system never hides idle
  scrollbars. A test that needs the other answer holds a
  `scrollbars::SystemScrollbars::hiding(true)` while it runs.
- A test that reads the painted quads of a frame takes them from
  `quads::painted_quads(window)`, which joins the pieces GPUI splits a
  rounded or bordered quad into.

> [!NOTE]
> CI compares the Linux references only, in the job `visual`. A failed
> run has the pictures that don't match and their differences as the artifact
> `screenshots`. GitHub's macOS runner draws glyph edges differently from
> the Mac that made the macOS references, so run `just test-visual` on a
> Mac for those.

## The docs gallery

The docs site and the website show pictures of the app. We don't take
them by hand: `just docs-gallery` renders them with the renderer of the
visual tests, in light and dark, into `TORCHSNAP_DOCS_GALLERY_DIR`
(default `target/docs-gallery/`). The gallery compares nothing, so a
changed scene fails no test, and its tests are ignored, so `just test`
leaves them out.

The pictures of the UI kit reference show each building block in the
launcher, named `<group>-<block>`, such as `controls-dialog`. Their
scenes live in
`crates/torchsnap-app/src/windows/launcher/screenshots/docs_gallery.rs`
and the folder of the same name. A scene builds its view with the kit's
public builders, as a gadget author would, so its code can stand as the
example on the page. Every scene also goes through the host's check of a
gadget view before it is drawn, so a picture shows only what a gadget can
send. To add a picture, add a `GalleryScene` and a line in
`gallery_tests!`.

The screenshots of the docs site go into the `site/` folder of the
gallery directory, under the names the site uses, so one copy of that
folder fills the site's `src/assets/screenshots/`. They show the app's
real behaviour:

- Launcher pictures with result rows are a `RowsScene` and a line in
  `site_tests!`. The rows come from the real gadgets on a real gadget
  host. Only what leaves the process is replaced, such as a website the
  Open URL gadget asks or the system clipboard.
- Settings pictures are a `DocsWindow` and a line in `site_windows!`, in
  `windows/settings/screenshots/`. The gadgets, their permissions and
  their settings pages come from the repository's manifests.
- The Update, Welcome and console windows have their gallery scenes next
  to their own screenshot tests.

Pictures with the icons of real apps and settings panes need macOS,
which draws those icons. Elsewhere such a scene writes nothing and says
why in `skipped/<name>.txt` of the gallery directory. The docs use the
pictures rendered on macOS.

`just docs-gallery-web` renders only the gadget pictures of the website,
from `docs_gallery/web.rs`, into `web-gadgets/` of the gallery
directory.

`just docs-gallery` stages the bundled gadgets and bundles ZeroTier
first. A scene whose gadget has no build fails and names the command. It
never skips, since a picture without the gadget would show an older one.

## Test executables and kache

If you use [kache](https://crates.io/crates/kache) (see
[A build cache: kache](#a-build-cache-kache)), `.kache.toml` keeps it
from storing test executables
(`cache.cache_executables = false`). A test executable of a crate you
just changed never gets a cache hit, so storing it is only writes. After
a change to one file, `cargo test --workspace --no-run` wrote 3.04 GB in
58 s with executables stored and 0.62 GB in 33 s without. The catch is
that tests can't rely on a dSYM next to the executable, so a test that
checks a frame of its own crate's code accepts it without file and line
(`tests/crash_hook.rs`).

`tools/nextest` also leaves kache's test runner out, when the target
runner of the host names it. kache's runner paces every test process
through its own scheduler, which made the workspace's tests about four
times slower. Any other runner stays.

## Gadget builds in the tests

Some tests load the real gadgets of the repository, just as a build
leaves them. The interface check of `torchsnap-gadget-runtime` is one,
and the app's tests that run real gadgets are others. Such a test only
means something against a current build. A gadget built before a change
of the gadget interface (the WIT) would test old code.

`just test` takes care of that. Before the tests run, it builds the
gadgets with `just build-gadgets` and stages the ones that ship with the
app with `just stage-bundled-gadgets`. When no gadget changed, this
takes a few seconds.

`just test` also sets `TORCHSNAP_REQUIRE_GADGET_BUILDS=1`. With it, a
test fails when a gadget has no build. So a build step that left nothing
behind can't pass as a run that simply loaded no gadget.

A plain `cargo test` builds no gadget and doesn't set the variable. The
tests then skip each gadget without a build and leave a note on stderr.

A build that no longer fits the gadget interface doesn't start. The tests
that wait for such a gadget fail at once with the host's reason and name
the command that builds it again, usually
`just build-gadgets stage-bundled-gadgets`.

The first `just test` needs the network. Staging the bangs gadget
downloads its bang data, which the next section explains.

## Bang data

The bangs gadget turns a shortcut such as `!g` or `!yt` in your search
into a search on the matching site. It keeps its list of these bangs in
its database. The first time you turn it on, it fills the database from
`gadgets/app-torchsnap-bangs/assets/bang.json`, and then refreshes it from DuckDuckGo.

The file isn't tracked in git. `just asset-bang-data` downloads it from
DuckDuckGo, and `just install` runs that recipe for you. The recipe
replaces an existing file only when the download is a valid list of
bangs, so an error page can't overwrite a good file.

`just bundle-gadget app-torchsnap-bangs` downloads the file only when
it's missing. An old file stays until you run `just asset-bang-data`
again.
`tools/verify-bundle` fails a bundle whose bangs gadget lacks the file.

## Control channel tests

The control channel lets a test drive a running app from outside, such
as showing the launcher, running an entry, opening a window or taking a
screenshot of one.
The tests in `crates/torchsnap-app/tests/control.rs` use it against the
built app, on a throw-away profile (see
[Test instances](https://docs.torchsnap.app/control-api/#test-instances)).

These tests are ignored, so `cargo test --workspace` and `just test`
leave them out. `just test-control` runs them, on macOS only. We recommend
a run when you change something they cover, such as showing the launcher or
the control API itself.

The tests start real app processes, and those open windows on your
screen. So only one run can go at a time. The recipe holds a lock, and a
second run waits for the first. The lock goes away when a run ends or is
killed, so there's nothing to clean up.

> [!IMPORTANT]
> Run `just test-control` in the logged-in session, such as in the
> Terminal app. Over ssh, GPUI renders every window fully
> transparent, and the screenshot test fails with "the screenshot has no
> opaque pixel".

You can also drive a running build by hand. Start it with
`TORCHSNAP_PROFILE_DIR` and `TORCHSNAP_TEST_INSTANCE` set. Then talk to
the socket that `info.socket_path` reports.

## Profiling with Instruments

On macOS, you profile Torchsnap with Instruments, attached to the
bundle that `just bundle` builds.

Time Profiler works with that bundle as it is. Allocations doesn't, and
stops with "Failed to attach to target process". It needs an app signed
with the entitlement `com.apple.security.get-task-allow`, which the
bundle doesn't have. So sign a copy of the bundle with it:

    /usr/libexec/PlistBuddy -c 'Add :com.apple.security.get-task-allow bool true' /tmp/get-task-allow.plist
    ditto target/bundle/Torchsnap.app /tmp/Torchsnap-profile.app
    codesign -s - -f --entitlements /tmp/get-task-allow.plist /tmp/Torchsnap-profile.app/Contents/MacOS/torchsnap

Leave out `--options runtime` when you sign. Under the hardened runtime,
gadget code would also need the entitlements in
`packaging/macos/Entitlements.plist`. The copy doesn't change with later
builds, so sign it again after each `just bundle`.

To record, start the copy as a test instance (see
[Test instances](https://docs.torchsnap.app/control-api/#test-instances)). Attach Instruments to
its process by its pid. If you also have your everyday Torchsnap
running, the process list shows both, and the pid tells them apart.
While Instruments records, drive the instance over its control socket.

> [!NOTE]
> Instruments asks for an administrator password the first time a
> process records. Instruments.app keeps the permission while it runs.
> Each `xcrun xctrace record` is a new process and asks again. Over ssh
> the password dialog can't appear, so `xctrace` fails with
> authorization error -60007.

A timing problem can disappear while Allocations records. So a clean
recording doesn't prove that a race is gone.
