# Developing Torchsnap

This page is for contributors to the Rust workspace at the repository
root. The [README](../README.md#getting-started) has the four commands
that set up a fresh checkout. Gadget authors read
[`docs/api/gadget-development.md`](api/gadget-development.md).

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
them to regenerate the tray icon, for `just audit` and for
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
the emblem only inside a bundle.

### Bundles

A bundle is the app as users install it. `just bundle` builds one for the
system you're on:

1. It copies the gadgets listed in `gadgets/bundled.toml` into
   `target/bundled-gadgets/` (`just stage-bundled-gadgets`). An archive
   whose content didn't change stays untouched, so a bundle build without
   a changed gadget doesn't recompile the app (ADR 31).
2. It builds the release binary and the helpers.
3. It puts the bundle together and checks it with `tools/verify-bundle`.

On macOS you get `target/bundle/Torchsnap.app`, unsigned. Signing is
covered in [releasing.md](releasing.md#signing-macos-builds). On Linux
you get the install prefix `target/bundle/torchsnap/` (ADR 0078), and
`just tarball` packs it.

If `just bundle` refuses its build directory, here's why. It builds the
release binary outside your home directory, so no path of your machine
ends up in the binary: in `/private/tmp/torchsnap-release-<uid>-<hash>/`,
or wherever `TORCHSNAP_RELEASE_TARGET_DIR` points. The build stops when
that directory or a parent is a symlink, belongs to another account or is
writable by others. Point the variable at a directory of your own, and
it builds.

For a quicker check, `just bundle-smoke` puts a bundle together from the
debug binaries, in `target/bundle-smoke/`. `just fullcycle` ends with it.

### Linux release builds

A Linux binary runs only on systems whose glibc is at least as new as the
one it was linked against. That's why the Linux files we publish aren't
built on a developer's machine but in a Debian 12 container:
`just linux-container bundle` (podman or Docker, see
`packaging/linux/Containerfile`). There the checks also fail a binary
that needs a glibc newer than 2.35, so it runs on Debian 12 and newer
systems. `just appimage` runs in the container as well.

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

`just test` runs everything: the workspace tests under cargo-nextest, the
doctests, and the gadget and tool tests. `just fullcycle` runs it too.
That's the run you want once before a change lands. While you're working
on something, though, it's much faster to run only what answers your
question:

| You want | Run | It calls |
|---|---|---|
| The unit tests of one crate | `just test-unit torchsnap-ui keys::` | `cargo test -p torchsnap-ui --lib keys::` |
| One integration test file of `crates/*/tests/` | `just test-target crash_hook` | `cargo test --workspace --test crash_hook` |
| The tests of every crate your change reaches | `just test-affected torchsnap-ui` | `cargo nextest run --workspace -E 'rdeps(torchsnap-ui)'` |
| The same tests many times | `tools/test-repeat 10 torchsnap-base paths::tests::platform_recognizes_own_variables` | `cargo test --no-run`, then the test executable once per run |
| The tests of one gadget | `just test-gadget calculator` | `cargo test` of `gadgets/calculator/` on the host target |
| Only the screenshot tests | `just test-visual` | the visual tests against the tracked references |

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
(ADR 0051), through `tools/nextest`. nextest runs the tests of all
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
- Tests of gadget bridges share one compile-cache directory per gadget
  under `target/<profile>/test-compile-cache/`
  (`torchsnap_test_support::compile_cache::dir_for`). Tests of
  persistence, WAL and the file layout stay on temporary directories.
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

The root workspace has 17 members: 15 crates under `crates/` and two
tools, `tools/gadget-tool` and `tools/sign-update`. They depend on six
crates of `gadgets/`, a second workspace with its own lockfile. The
fixture crates in `crates/torchsnap-gadget-runtime/tests/fixtures` are
standalone wasm crates, each with a `[workspace]` of its own. ADR 0033
sets the split and its layering.

### What depends on what

![The crates of the root workspace in bands by role, with the crates of gadgets/ they depend on](development/crates.svg)

An arrow points from a crate to a crate it depends on. The bands group
the crates by role: the app, the gadget host, the foundation, the crates
of `gadgets/` that host and gadgets share, and the tools. The picture
counts normal dependencies only, resolved for `aarch64-apple-darwin`, as
the architecture test does. An arrow that a longer path implies is left
out: the app depends on `torchsnap-base` directly, but the picture draws
no arrow from `app` to `base`, since `app` reaches it through
`gadget-host`. `CORE_FAMILY_LAYERS` (below) lists the direct dependencies
each crate of the host logic may have.

`just docs-crate-pictures` redraws the picture from `cargo metadata`. It
needs Graphviz (`dot`). Run it after a crate or a dependency between
crates changed and commit what it writes to `docs/development/`. A new
member of the root workspace needs a band and a line in `CRATES` of
`tools/draw-crates`; `just test-tools` fails until it has them. Graphviz
places each crate in its band below the crates it depends on. The SVG
embeds the Inter subsets of `docs/development/fonts/` (SIL Open Font
License, `Inter-OFL.txt` there), so it shows the same text without Inter
installed.

### What each crate holds

| Crate | Holds | A crate of its own because |
|-------|-------|----------------------------|
| `torchsnap-base` | Error chains, best-effort helpers, panic marks, paths, app directories, bounded file reads, text search, the runtime handle. `console`: the dev console and log file records, `Log`, `record!`, the collector. `settings`: the store behind `settings.json`, the typed keys, the change notifier. `helper`: helper processes, their protocol and their supervisor. | It is the bottom layer of the host logic and depends on no other crate of it, so every crate above can use it, the leaves too. |
| `torchsnap-storage` | Sharded file storage, SQLite storage and the guarded database of a gadget (`GuestDatabase`). | It is the layer above `base`. It and `gadget-sql` are the only crates that link `rusqlite`. |
| `torchsnap-gadget-services` | What the host gives a gadget. `host_api`: the contract with the gadgets (the `Gadget` trait, commands, views, host services, frecency, status notes). `images`: decode pool, icon cache, application icons. `network`: the guarded HTTP client, website metadata. `gadget_source`: a gadget's files and path safety. `caps`: the capabilities a gadget can be granted. | It is the layer above `storage` that the WASM runtime and the built-in gadgets both take, and `install` too. |
| `torchsnap-gadget-runtime` | The runtime of WASM gadgets: the wasmtime host, the host imports, lanes, the bridge, and the fixtures its tests load. | It runs the gadgets on wasmtime. Only `gadget-host` and the app depend on it, and `builtin-gadgets` in its tests. |
| `torchsnap-helper-compile` | The compile helper: the helper kind that compiles a gadget component, the wasmtime configuration the app and the helper share, and the `torchsnap-helper-compile` binary. | The helper binary links only what compiling needs: `base` and wasmtime, no GPUI. The architecture test holds every `torchsnap-helper-*` crate to its row in `CORE_FAMILY_LAYERS`. |
| `torchsnap-builtin-gadgets` | The gadgets compiled into the app (commands, system commands, app launcher, system preferences, clipboard manager) and the platform traits they take. | It sits beside the runtime, and neither depends on the other. The app implements its platform traits over `torchsnap-platform`. |
| `torchsnap-gadget-host` | Registration, lifecycle, settings dispatch, shortcuts, search routing and actions of all gadgets, and `gadget_loader`, which registers the built-in gadgets and loads the WASM gadgets. | It is the top layer, the one crate of the host logic that depends on both kinds of gadget. |
| `torchsnap-updates` | The updater (feed, download, signature check, extraction, state machine) and the welcome state. | It is a leaf: no crate of the host logic depends on it, and it depends on `base` alone. |
| `torchsnap-control` | The control server: JSON-RPC over a Unix socket that drives a running app. | It is a leaf that depends on `base` and `gadget-manifest`. |
| `torchsnap-install` | Gadget installation: the queue, staging, the permission review, replace and uninstall. | It is a leaf that depends on `base`, `gadget-manifest` and `gadget-services`. |
| `torchsnap-platform` | One trait per operating system service, the macOS implementation, a recording fake and an `Unsupported` implementation. | It is the only crate that links `objc2`, and no crate of the host logic may depend on it. |
| `torchsnap-markdown` | The Markdown subset parsed into blocks. No UI toolkit. | The ui crate and the host logic both use it, so it depends on neither. Of the product it uses only `torchsnap-link`. |
| `torchsnap-ui` | GPUI components, the theme, text editing and the Markdown view. | It knows no product: of the `torchsnap-*` crates it may use only `link`, `markdown` and `ui-kit`. |
| `torchsnap-app` | The windows, their models, the ports and the adapters over the host logic, the main-thread bridge, the mascot selection and the `torchsnap` binary. | It is the program, and the only crate that sees the host logic, `platform` and `ui` together. |
| `torchsnap-test-support` | Test helpers: a capturing logger, a read-only directory guard, the compile-cache directories of the gadget bridge tests. | It depends on no other `torchsnap-*` crate, so every crate can take it as a dev-dependency, and only dev-dependencies name it. |
| `torchsnap-architecture` | The architecture rules, as one integration test. | It reads the workspace as files and as `cargo metadata` output and depends on no crate of it. |
| `torchsnap-gadget-tool` | `cargo torchsnap build` and `cargo torchsnap bundle` for gadget authors. | It is a program of its own. Of the product it uses only `gadget-manifest`, to check a manifest with the host's rules. |
| `torchsnap-sign-update` | Signs the update archive of a release. | It is a program of its own, for releases, and depends on no other `torchsnap-*` crate. |
| `torchsnap-ui-kit` (`gadgets/ui-kit`) | The layout primitives of gadget UI, the `Ui` trait and the components host and gadgets share, without GPUI. | Every gadget builds it for `wasm32-wasip2` through the SDK, and the host links it. It depends on no other `torchsnap-*` crate. |
| `torchsnap-link` (`gadgets/link`) | The rule a link target must pass before the host shows or opens it. | Every gadget compiles it through `gadget-ui`, and `markdown` takes it too. |
| `torchsnap-gadget-ui` (`gadgets/gadget-ui`) | The model of gadget UI: commands, effects, result rows. | The host and every gadget share it. |
| `torchsnap-gadget-ui-host` (`gadgets/gadget-ui-host`) | The host's side of gadget UI: the validator of an untrusted tree. | No gadget may depend on it (ADR 0050). Only the SDK's `testing` feature names it. |
| `torchsnap-gadget-sql` (`gadgets/gadget-sql`) | What a gadget's SQL may use: allowlists, function replacements, limits, the size bound. | The host and the SDK's SQL fake share it. |
| `torchsnap-gadget-manifest` (`gadgets/gadget-manifest`) | The schema and the checks of a gadget's `manifest.toml`. | The host, the SDK's test harness and the author tool share it. |

### One search through the crates

One keystroke in the launcher, through a WASM gadget that reads its
database. Solid arrows are calls, dashed ones answers.

```mermaid
sequenceDiagram
    autonumber
    participant App as app
    participant Host as gadget-host
    participant Runtime as gadget-runtime
    participant Gadget as WASM gadget
    participant UiHost as gadget-ui-host
    participant Services as gadget-services
    participant Storage as storage
    Note over App,Storage: When the app starts
    App->>Host: register built-in gadgets, load WASM gadgets
    Host->>Services: build each gadget's caps
    Host->>Runtime: WasmGadgetBridge::new(caps)
    Note over App,Storage: When a gadget is turned on
    Runtime->>Services: open the database through the SQL cap
    Services->>Storage: GuestDatabase::open
    Note over App,Storage: Every keystroke
    App->>App: LauncherPort::search
    App->>Host: GadgetHost::search(query, sink)
    Host->>Host: route by prefix, or fan out
    Host->>Runtime: search_ordered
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

The numbers are the diagram's. A path is below the `src/` of the crate
that runs the step.

| Step | Where |
|------|-------|
| 1 | `start` in the app's `adapters/core.rs` calls `register_builtin_gadgets` and `load_wasm_gadgets` in `gadget_loader.rs` of `torchsnap-gadget-host`. |
| 2 | `register_with_caps` and `build_provisioned_caps` in `lib.rs` build a `caps::ProvisionedCaps`. |
| 3 | `gadget_loader.rs` creates the `WasmGadgetBridge`, which implements `Gadget`. |
| 4 | `open_database` in `bridge.rs` calls `SqlStorageCap::open_cut_by`. |
| 5 | `GuestDatabase::open` in `guest_sql/mod.rs` runs the migrations and keeps the connection on a worker thread. |
| 6 | `start_search` in `windows/launcher/mod.rs`. |
| 7 | `CoreLauncher::search` in `adapters/launcher.rs` spawns the search on `torchsnap-base`'s runtime. |
| 8 | `GadgetHost::search` in `lib.rs`, one `spawn_blocking` per gadget. The entry store drops the answers of an older search. |
| 9 | `search_ordered` belongs to `ErasedSearch`, the supertrait of `Gadget`, in `host_api/gadget_contract.rs` of `torchsnap-gadget-services`. |
| 10 | `WasmGadgetInstance::search` in `runtime/instance.rs`, on wasmtime. |
| 11 | The `sql-storage` host import in `runtime/host/sql.rs` of `torchsnap-gadget-runtime`. |
| 12 | `GuestDatabase::query` in `guest_sql/mod.rs`, on the worker, under the rules of `torchsnap-gadget-sql`. The runtime holds the `GuestDatabase` itself, so a query does not pass through `torchsnap-gadget-services`. |
| 15 | The gadget builds the tree with `torchsnap-gadget-ui` and `torchsnap-ui-kit` through the SDK. |
| 16 | `convert_answer` in `ui_tree.rs` calls `validate_results_with` of `torchsnap-gadget-ui-host`. |
| 18 | `ResultSink` is in `host_api/sinks.rs` of `torchsnap-gadget-services`. |
| 19 | `convert_message` in `adapters/launcher.rs`, `apply_message` in `windows/launcher/mod.rs`. |

The SQL import uses the database the bridge opened when the gadget was
turned on. The HTTP, filesystem, opener and settings imports call the
gadget's capabilities in `torchsnap-gadget-services` instead:
the files in `runtime/host/` take them from the instance's `caps`. A
built-in gadget implements `Search` of `host_api/gadget_contract.rs`, and
the host calls it through the same `search_ordered`, with no runtime in
between.

### The crates' READMEs

Each crate has a README for a first look: what it is, how it works and
where to start. Gadget authors find one in each gadget directory too.

- [`torchsnap-app`](../crates/torchsnap-app/README.md)
- [`torchsnap-ui`](../crates/torchsnap-ui/README.md)
- [`torchsnap-platform`](../crates/torchsnap-platform/README.md)
- [`torchsnap-markdown`](../crates/torchsnap-markdown/README.md)
- [`torchsnap-test-support`](../crates/torchsnap-test-support/README.md)
- [`torchsnap-updates`](../crates/torchsnap-updates/README.md)
- [`torchsnap-control`](../crates/torchsnap-control/README.md)
- [`torchsnap-base`](../crates/torchsnap-base/README.md)
- [`torchsnap-storage`](../crates/torchsnap-storage/README.md)
- [`torchsnap-gadget-services`](../crates/torchsnap-gadget-services/README.md)
- [`torchsnap-gadget-runtime`](../crates/torchsnap-gadget-runtime/README.md)
- [`torchsnap-helper-compile`](../crates/torchsnap-helper-compile/README.md)
- [`torchsnap-builtin-gadgets`](../crates/torchsnap-builtin-gadgets/README.md)
- [`torchsnap-gadget-host`](../crates/torchsnap-gadget-host/README.md)
- [`torchsnap-install`](../crates/torchsnap-install/README.md)
- [`torchsnap-architecture`](../crates/torchsnap-architecture/README.md)
- [`torchsnap-ui-kit`](../gadgets/ui-kit/README.md)
- [`torchsnap-link`](../gadgets/link/README.md)
- [`torchsnap-gadget-ui`](../gadgets/gadget-ui/README.md)
- [`torchsnap-gadget-ui-host`](../gadgets/gadget-ui-host/README.md)
- [`torchsnap-gadget-sdk`](../gadgets/gadget-sdk/README.md)
- [`torchsnap-gadget-manifest`](../gadgets/gadget-manifest/README.md)
- [`torchsnap-gadget-sql`](../gadgets/gadget-sql/README.md)
- [`torchsnap-gadget-tool`](../tools/gadget-tool/README.md)
- [`torchsnap-sign-update`](../tools/sign-update/README.md)

### The architecture rules

`crates/torchsnap-architecture/` fails when a rule below is
broken. Each rule is a function over a parsed file (`syn`) or plain data
with a planted violation in the same module, so you can see what it
matches. The calls that only named places may make are clippy lints
instead (`clippy.toml` of the crate).

Dependencies, from `cargo metadata` for `aarch64-apple-darwin` (add a
target to `SHIPPED_TARGETS` when another one ships). Only normal
dependencies count, not dev-dependencies and build-dependencies.

| Crate | Must not depend on, even transitively | Must not depend on directly |
|-------|---------------------------------------|-----------------------------|
| every crate of the core family | `gpui*`, `torchsnap-platform`, `torchsnap-ui`, `torchsnap-app` | `objc2*`, except `torchsnap-gadget-runtime`, `torchsnap-builtin-gadgets` and `torchsnap-gadget-host` |
| `torchsnap-platform` | `gpui*`, `torchsnap-gadget-host`, `torchsnap-ui`, `torchsnap-app` | |
| `torchsnap-markdown` | `gpui*`, every `torchsnap-*` crate but `torchsnap-link` | |
| `torchsnap-link` | `gpui*`, every `torchsnap-*` crate | |
| `torchsnap-ui` | every `torchsnap-*` crate but `torchsnap-link`, `torchsnap-markdown` and `torchsnap-ui-kit` | `objc2*` |
| `torchsnap-app` | | `objc2*` |
| `torchsnap-ui-kit` | `gpui*`, every `torchsnap-*` crate | |
| `torchsnap-gadget-ui` | `gpui*`, every `torchsnap-*` crate but `torchsnap-link` and `torchsnap-ui-kit` | |
| `torchsnap-gadget-ui-host` | `gpui*`, every `torchsnap-*` crate but `torchsnap-gadget-ui`, `torchsnap-link` and `torchsnap-ui-kit` | |
| `torchsnap-gadget-sql` | `gpui*`, every `torchsnap-*` crate but `torchsnap-gadget-ui`, `torchsnap-link` and `torchsnap-ui-kit` | |
| `torchsnap-gadget-manifest` | `gpui*`, every `torchsnap-*` crate | |
| `torchsnap-gadget-tool` | `gpui*`, every `torchsnap-*` crate but `torchsnap-gadget-manifest` | |

So `torchsnap-app` is the only crate that sees core, platform and ui
together, and calls into the operating system go through
`torchsnap-platform`. GPUI itself depends on `objc2`, which is why the
ban is on direct dependencies only.

The crates of the core family depend directly only on the crates of their row
in `CORE_FAMILY_LAYERS` (`crates/torchsnap-architecture/tests/architecture/dependencies.rs`), which is the
layering of ADR 0033: `base` at the bottom, `torchsnap-gadget-host` on top, and
`updates`, `control` and `install` as leaves. A new dependency between them
fails the test until its row names it. The test has no rules between the
modules of one crate, such as `console` and `settings` of `torchsnap-base`.

The ui crate bans `torchsnap-*` and may use only the crates of its
`may_use` list, `UI_MAY_USE` in `tests/architecture/dependencies.rs`:
`torchsnap-link`, `torchsnap-markdown` and `torchsnap-ui-kit`. The
Markdown crate, the model crate, the host's side of gadget UI, the SQL
rules and the author tool have a `*_MAY_USE` list of their own. A new
`torchsnap-*` crate is banned for all six without an edit to their
rules. To let one of them use it, add it to that crate's list. Every
name in a `may_use` list must be a crate of the workspace, so a list
cannot keep the name of a crate that is gone.

Other rules the test checks:

- No gadget depends on `torchsnap-gadget-ui-host` (ADR 0050). The graph
  above holds no gadget, so `tests/architecture/manifests.rs` reads the
  `Cargo.toml` of every crate in `gadgets/`. Only `gadget-sdk` may name it,
  as an optional dependency that its `testing` feature alone turns on.
- No normal dependency and no `default` feature of any crate enables
  GPUI's `test-support` or the `window-screenshot` feature, and only the
  `test-control` recipe in `just/` names `window-screenshot`.
- A window module under `torchsnap-app/src/windows/<name>/` does not name
  another window, `crate::adapters` or `crate::bridge`. Files under
  `src/shared/` name none of `crate::windows`, `crate::adapters` and
  `crate::bridge`. `windows/mod.rs` re-exports nothing, because the check
  reads the segments a path is written with and a re-export would hide a
  path from it.
- Outside `test_support/`, `theme/`, `lib.rs`, `assets.rs` and
  the test module of each file, `torchsnap-ui` names none of the words
  Torchsnap, gadget, launcher, React and Tailwind, except in the names of
  the crates it may use (`torchsnap_markdown`). Components take their
  strings as parameters and know no product.
- Files under `torchsnap-app/src/shared/` name `crate::ports` or
  `crate::models` only if they are on the list in `tests/architecture/imports.rs`,
  each entry with its reason. The list may only shrink. Sources under
  `src/ports/` name neither `torchsnap_ui` nor `gpui`.
- The app's windows and shared components hold no literal
  `text_size(px(<number>))`, and neither they nor the ui components hold a
  `rounded(px(<number>))`: a corner names a step (`metrics.radius_md`).
  `torchsnap-ui` and `torchsnap-app` keep no constant whose name is or ends
  in `RADIUS`, `HEIGHT` or `SIZE` and that holds a number, except those
  listed with their reason in `ALLOWED_SIZE_CONSTANTS`; a control's height
  is a `Metrics.control_*` token and an icon's side a `Metrics.icon_*`
  token. The `px(<number>)` gaps, paddings and margins of the two crates
  have a ceiling of 117 that may only go down, so new code takes
  `Metrics::space`. All of it is in `tests/architecture/sizes.rs`. Text takes its size and line height from the type
  scale, the nine `Metrics.text_*` tokens: `Label` draws one string at a
  `TextSize` in a wire `Color`, and `.text_scale(size, &metrics)` sets a size
  on a container. `torchsnap-ui` has a ceiling of its own for the glyph
  sizes of icons.
- The layout engine sizes everything drawn inside a window (ADR 0049). Four
  source rules in `tests/architecture/geometry.rs` ban a `room` name, a
  sum of `*HEIGHT` constants, arithmetic in a size call and a measured
  value written back into one. What stays is on the list
  in that file, each entry with its reason; the list may only shrink. The
  accepted numbers are the list excerpt and the launcher window's size.
- Only `src/shell/registry.rs` calls `.remove_window()`. Clippy's
  `disallowed-methods` in `crates/torchsnap-app/clippy.toml` enforces it,
  and the registry's call carries the `#[expect]`. The same list keeps
  `UserActivation::from_user_input` to the launcher's key and click
  handlers.
- No source of `torchsnap-platform`, `torchsnap-ui` or `torchsnap-app`
  contains `orderOut`.
- Every `.rs` file of the five crates starts with the MPL header, after
  a shebang line if there is one.
- No file under `src/` of the five crates prints with `println!`,
  `eprintln!`, `print!`, `eprint!` or `dbg!`, except `src/single_instance.rs`
  of the app, which runs before the logger exists. Use the `log` crate.

## Lints

`just lint-workspace` runs `cargo clippy --workspace --all-targets -- -D
warnings`, then `cargo clippy --workspace --release -- -D warnings`, then
a scan for colour literals, then the test-support check, then
`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
--document-private-items`.

- The first pass lints the screenshot tests too, which are ordinary
  test code. A pass over `--package torchsnap-app --package torchsnap-ui`
  would resolve the features of those two packages alone and build much
  of the dependency graph once more; on a Linux machine with four cores
  that second pass took 60 s, so the passes stay workspace-wide.
- The release pass is there for code under `#[cfg(debug_assertions)]`
  or `#[cfg(not(debug_assertions))]` and the imports only one of them
  uses. Three places in the workspace have such code (2026-11-25:
  `torchsnap-gadget-services/src/gadget_source/discovery.rs`,
  `torchsnap-platform/src/resources.rs` and its tests). It also
  lints the libraries without the test features, which the first pass
  turns on. It checks the whole dependency graph in the release profile,
  the first time on a machine cold (153 s on that Linux machine). A gate
  that picks its steps by the diff may leave it out when no changed
  file names `debug_assertions`, as long as it runs once per round.

- `torchsnap-platform`, `torchsnap-ui` and `torchsnap-app` each have a
  `clippy.toml` next to their manifest. Clippy reads it for that crate
  when run from the root. The crates of the core family and
  `torchsnap-markdown` have none.
- All three disallow `std::process::Command::{status, output, spawn}`,
  `std::thread::sleep`, `std::sync::mpsc::Receiver::{recv, recv_timeout}`,
  `tokio::time::sleep` and the macros `println!`, `eprintln!` and `dbg!`.
  The app also disallows `torchsnap_base::runtime::block_on` and the
  core handle types (`GadgetHost`, `FileSettingsStore`,
  `SettingsNotifier`, `FrecencyStore`, `IconCache`,
  `WebsiteMetadataService`, `FaviconStore`). Only
  `adapters/` names them, through one `#![expect]` in `adapters/mod.rs`.
- `unwrap_used` is denied in platform, markdown, ui and app
  (`[lints.clippy]` in their manifests). Use `expect()` with the reason
  it cannot fail.
- `let_underscore_must_use`, `map_err_ignore` and `unused_result_ok` are
  denied in all five crates, tests included. A result nobody needs goes
  through `torchsnap_base::best_effort::discard` (with the reason),
  `best_effort::remove_file` or `remove_dir_all` (leftovers), or
  `torchsnap_ui::released::ignore_released` (an update of a view that may
  be gone). The lints do not see an `Option` dropped with `.ok()`; a
  reviewer checks those. Errors follow ADR 0041: thiserror types at crate
  boundaries, `anyhow` with a `.context()` before every `?` inside.
- A justified exception is an `#[expect(lint, reason = "...")]`, never an
  `#[allow]`.
- The colour scan fails on `rgb(`, `rgba(`, `hsl(`, `hsla(` and on struct
  literals of `Hsla` and `Rgba` in the app, ui and platform crates, except
  under `crates/torchsnap-ui/src/theme/` and in the app's
  `src/tokens.rs`, which holds the few colours only the app uses (the
  console's log levels and gadget dots). Colours come from the theme,
  tests included.
- The rustdoc step fails on any rustdoc warning, such as a broken or
  redundant doc link or text in angle brackets that rustdoc reads as an
  HTML tag (write it in backticks). It checks the docs of every item,
  private ones included. The five crates allow
  `rustdoc::private_intra_doc_links` (`[lints.rustdoc]` in their
  manifests), so a public item's docs may link a private item. A doc link
  to an item that exists only under `cfg(test)` does not resolve; name it
  in backticks without a link. `just lint-gadgets` runs the same step
  over the gadget workspace (`just lint-gadgets-docs`), on the host
  triple like its clippy run. The gadget crates keep the private-link
  lint, since gadget authors read the SDK's public docs.

## Errors

ADR 0041 sets the structure. These points belong to it.

- The texts a user or a gadget reads keep their wording: the system
  commands footer, the install review, the WIT errors a gadget receives
  and the launcher footer. A context step goes into logs and copied
  details, never into those texts.
- `could not start <tool>` (`macos/bundle.rs`, for codesign and diskutil),
  `could not start open` (`macos/opener.rs`) and `could not create`,
  `could not write` and `could not remove` (`macos/login_item.rs`) keep
  the wording users saw before the refactor. They are not a violation of
  the imperative-context rule.
- The launcher footer shows the trap reason of a gadget that crashes
  during an action, in one line: ``call the gadget's update(): wasm trap:
  wasm `unreachable` instruction executed``. The wasm backtrace is the
  `trap` field of the call's record, in the console and in the log file.
  The `trapping-execute-gadget`
  fixture pins both.
- Settings shows only the OS reason for a shortcut the system refused. The
  chain goes to logs and copied details.
- A `PortError` holds the sentence for the user and the cause as a
  `SharedError`. `PortError::detail()` renders the chain when a view draws
  it or a log line is written, and a bridge failure converts into the cause
  with `From<BridgeError> for SharedError`.
- A capability call that fails for a gadget writes a warn record to the
  developer console, as that gadget, with the whole chain. The WIT error
  the gadget receives keeps its short text.
- No test covers the best-effort logs of the platform crate (the kill and
  wait of a timed-out child, unregistering hotkeys, the single instance
  drop), since each needs an OS failure. The spawn failures of `codesign`
  and `diskutil` are tested through `run_tool` with a program that does
  not exist, since the three callers hard-code `/usr/bin/codesign` and
  `/usr/sbin/diskutil`.

### Names of error types

The suffix says what the type is for. The variants inside follow one
vocabulary, so a match reads the same in every crate.

- `Error` is what an operation returns in `Err`, with `thiserror`:
  `FilesystemCapError`, `BridgeError`, `HttpCapError`, and also a broken
  rule that a check returns, such as `DisplayNameError`. The twin of an
  SDK error in `torchsnap-gadget-services`'s `caps` carries `Cap` (`FilesystemCapError` next
  to the SDK's `FsError`), so an import cannot pick the wrong one.
  `HostError` is no twin and has no `Cap`.
- `Problem` names what a check found wrong in a value that was written
  down, such as a manifest page (`PageProblem`), a search prefix
  (`PrefixProblem`), a shortcut (`ShortcutProblem`) or the install
  location (`LocationProblem`).
- `Refusal` names a party that declined a request under its policy: the
  SVG policy (`Refusal` in `torchsnap-ui`), the gadget UI validator
  (`gadget_ui_host::Refusal`), the HTTP grant, the request table
  (`StartRefusal`). `OpenRefused` and `LinkRefused` say the same for a
  view session.
- `Failure` is a classified failure kept as data and not returned through
  `?`: the kinds the file log tells once (`file_log::Failure`), what a
  statement reports to a gadget (`SqlFailure`), a gadget the loader
  skipped (`LoadFailure`), the audit record of a command
  (`host::command::Failure`).
- `Outcome` is what a finished piece of work holds or how it ended,
  successful or not (`requests::Outcome`, `InstallOutcome`,
  `CheckOutcome`, `StoreOutcome`). Where a value came from is an
  `Origin` (the compile cache's).
- `Reason` is a closed set of causes for a state that is not an error
  (`EndReason` of a view session).

Variants use these words for limits and denials:

| Word | Means | Carries |
| --- | --- | --- |
| `TooLarge { limit }` | bytes | the limit in bytes |
| `TooMany { limit }` | a count | the limit |
| `TooLong { limit }` | text | the limit in characters, or in bytes where the message says so |
| `Denied` | a rule does not allow it | nothing, or the text of the rule |
| `TimedOut` | a deadline passed | nothing |

A variant that names its subject (`TooManyNodes`, `ActionTooLarge`,
`TooManyRequests`) stays where one enum holds several limits of the same
kind. The variants that mirror the WIT keep the WIT's names (`Denied`,
`TimedOut`, `OutputTooLarge`, and `TooLarge` with the limit).

## The log file

ADR 0040 set what reaches `torchsnap.log`. Code that
writes records follows these points.

- The level `off` of `log_file.level` (ADR 0040) writes nothing: the
  collector's `file_level()` and the logger's chosen level are `None`, and
  `Collector::wants` and the `log` macros take no record for the file.
  Ask `wants` or `enabled` before you format, as before; do not read the
  setting yourself.

- Core builds a `FileRecord` for every `warn` and `error` record of the
  host and of gadgets and hands it to the app's file mirror, also with
  the console off. Write through `Log::write`, `record!` or an
  `Operation`; the `log` crate reaches the file too, through the same
  text rule.
- Every variable part of a line goes through `console::file_text`, which
  escapes control characters and cuts to a cap. It leaves URLs as they are
  (ADR 0040). A new place that writes to the file takes its text from
  there.
- A record's fields and duration reach the file as the console shows
  them (`console::file_fields`). Every value is written as it is, the
  value of `query`, `command` and `argv` too (ADR 0040). Keys are cleaned
  to `[A-Za-z0-9_.-]` and a record shows every field.
- A host import that starts a request goes through
  `GadgetState::start_request`. It notes the id, and the record of the
  guest call that started it is put into the thread `request:<id>`. So
  are the update call that takes the completion and the audit record of a
  command, which `Work::with_id` builds from the id the table mints.
- The records of a view session are in the thread `session:<id>`
  (`views::session_thread`): the `gadget.ui.open`, `gadget.ui.update` and
  `gadget.ui.close` operations, which `Instance::ui_*` start with the
  thread, and the warnings and refusals `take_view` and `take_images` write
  about the session's tree and images, for guest and native views alike.
  An update that takes completions is in the session's thread and in each
  request's.
- The install queue puts every record of a request into `install:<id>`
  (`InstallRequestId::thread`): the queueing in `add_request`, the staging
  and the review in `process`, the result and its failure in `confirm`, the staging failure in
  `process`, and the warning of `decide`. The update machine and the feed backend put theirs into
  `update:<version>` (`backend::update_thread`): the check that found a
  version, the download, the swap, the restart and the failures. Both
  crates only use the `log` crate, so they write
  `log::info!(thread = key.as_str(); "...")`. A record with no id or no
  version to name (an ignored input, a check that found nothing or failed)
  has no thread. `BundleSwap::install` and `BundleInstaller::install` take
  the thread key as a parameter, so the records of the swap in the
  platform crate carry it.
- A trap is exactly one call, so its records get that call's operation, not
  a thread. `GuestCallFailed::op` holds the id of the operation the call ran
  under, `quarantine` writes the `gadget.crash` record under it and hands
  it to the `CrashHook`, which writes the warning about a switch that could
  not be saved under it too. The operation chip and the `O` key then find
  the failed call and its crash records together. A call that started while
  the console was off has no id, and its crash records have none.
- The records a guest call causes after it ended carry its operation. The
  `Instance::update_traced`, `ui_open_traced` and `ui_update_traced` calls
  hand out the id (`Traced::op`), `LaneTarget::update` passes it on as
  `Called::op`, and `settle` and `settle_late` write the task record, the
  failure warning, the effect drops and the late-answer record under it. A
  caller that waited gets it in `GuestUpdate::op` and in
  `NativeOutcome::op`, so `apply_effects` of the host writes its drops under
  it too. `outcome_of` takes the id as a parameter. `SessionOutcome::op`
  carries the id of a view call to `LaneTarget::honour_view_effects`, which
  writes the host's records about the effects a view asks of the gadget as a
  whole under it. A call started while the console was off and a search's
  effect drops have no operation.
- A timer tick is in the thread `timer:<key>` (`lane::timer_thread`):
  `Instance::update_traced` adds the thread of each such event to the
  `gadget.update` operation, as it adds `request:<id>` for a completion. The
  warning about a tick the gadget could not take is in the thread too. A view's own timers (`UiEvent::Tick`) set no thread, as their keys
  belong to the session. Setting or stopping a timer writes no record.
- The open of a gadget's database is the operation `gadget.database`
  (`WasmGadgetBridge::open_database`), which the guest's `enable` does not
  cover. The `gadget.cap.sql` notes about its migrations carry it.
- The lane tells its target a warning about one session with
  `LaneTarget::warn_session`, which `GuestTarget` and `NativeUiTarget` write
  in `session:<id>`. These are the warnings of `subscribe`, the held footer
  lines (`HeldLines`, also those named when the gadget goes off), the drops
  of a view call's effects and `native.warnings`. A warning about the lane
  as a whole (a notify that dropped messages for several sessions, a
  runaway of wakes) goes through `warn` and is in no thread.
- A record can be in threads (ADR 0037): the records of one thing across
  calls, such as a request or an install, where an operation is one call.
  Code that knows the console writes through `Log::with_thread(key)` or
  `Operation::with_thread(key)` with a `ThreadKey` of a `ThreadKind`. A
  producer that needs a thread of a new kind adds a variant to
  `ThreadKind`. Crates that only use the `log` crate write
  `log::warn!(thread = "install:abc"; "...")`, and the console's bridge
  lifts the value (several keys with commas, or the key repeated) into the
  record. The file line shows them as one field,
  `thread=request:12,session:3`. A gadget's records cannot set threads.
- A gadget's lines and the host records of its capability calls
  (`gadget.cap.*` targets) are limited to 600 lines and 320 KiB per 60 s
  and gadget, counted apart for the two classes, with 200 bytes charged
  for every line besides its text, and their messages are cut to 1 KiB.
  Other host records are cut to 4 KiB and not limited. Give a record that
  a gadget can provoke at will a `gadget.cap.` target.
- A test that needs the mirror calls `Collector::set_file_mirror` on its
  own collector; the app's tests leak a `Logger` and call `mirror_into`.

## Helper processes

Work that should not run in the app's process runs in a helper process
(ADR 73). The generic part is `torchsnap_base::helper`; its module docs
describe the wire format and the supervisor. The compile helper,
`torchsnap-helper-compile`, compiles gadget components, one process per
compile.

The app finds each helper next to its own executable
(`Program::bundled`). A debug run therefore needs the helpers in
`target/<profile>/`, built in the same cargo call as the app: the compile
helper's identity is the engine hash, which covers wasmtime's cargo
features, and cargo unifies features only within one call. `just start`
builds that way, and the headless example's docs show the command for
it. A plain `cargo run -p torchsnap-app` builds no helper, and every
gadget that needs a compile fails its start with the reinstall text.

`torchsnap --check-helpers` is a hidden mode of the app. It compiles a
small component in the compile helper, maps the result and calls it,
then exits with 0, or with 1 and the reason. `tools/verify-bundle
--check-helpers` runs it in a bundle.

### Adding a helper kind

1. Create the crate `crates/torchsnap-helper-<name>` with a library that
   implements `Helper` (`NAME = "<name>"`, `PROTOCOL`, `Identity`,
   `Request`, `Answer`) and `Serve`, and a `src/main.rs` that calls
   `torchsnap_base::helper::serve::<YourKind>(server)`. Large bytes go
   as the payload next to a request or an answer rather than into its
   fields: `Serve::handle` takes and returns them, and
   `Supervisor::call` streams them from a reader and into a writer.
2. Add its row to `packaging/helpers.toml`: `name`, `package`
   (`torchsnap-helper-<name>`) and the code signing `identifier`.
   `tools/list-helpers` checks the row, and the recipes, `tools/bundle-app`,
   `just signed-bundle`, `tools/verify-bundle` and the update rehearsal read
   the table. `tools/tests/test_list_helpers.py` fails for a helper crate
   with a `main.rs` that the table does not list.
3. Add the crate to the architecture rules (`CORE_FAMILY_LAYERS` in
   `crates/torchsnap-architecture/`), to `tools/draw-crates` and to the
   crate table above.
4. The app finds it with `Program::bundled::<YourKind>()` and starts it
   with `Supervisor::<YourKind>::start`, which waits for the helper's
   `Hello`. Tests start the test binary itself as the helper, behind the
   `test-support` feature: `Program::test_binary(<test path>, env)` runs
   one test whose body calls `serve_test_entry`.

`TORCHSNAP_HELPER_TEST_ENTRY` is set by `Program::test_binary` for the
test that serves as the helper; it is not for you to set.

## Environment variables

| Variable | Effect |
|----------|--------|
| `TORCHSNAP_REPO_ROOT` | Debug builds only. The checkout the app reads the mascot export and the bundled gadgets from, by default the one it was built from. A release build has no checkout fallback. |
| `TORCHSNAP_RESOURCE_DIR` | A directory laid out like the resource directory of an install (`Contents/Resources` on macOS, `share/torchsnap` on Linux), read before the install's own. For a binary that runs outside an install. |
| `TORCHSNAP_REQUIRE_GADGET_BUILDS` | `1`: the tests of `torchsnap-gadget-runtime` and the app that load the built gadgets fail for a gadget without a build instead of skipping it. `just test` and `just coverage` set it. See [Gadget builds in the tests](#gadget-builds-in-the-tests). |
| `TORCHSNAP_BANG_URL` | Read by `just asset-bang-data`: the URL it downloads the bang database from, instead of `https://duckduckgo.com/bang.js`. The recipe tests point it at a local server. |
| `TORCHSNAP_GPUI_SHOW` | Any value. The launcher shows 300 ms after it is set up. |
| `TORCHSNAP_GPUI_QUERY` | The text that is put into the search input after that first show. Read only together with `TORCHSNAP_GPUI_SHOW`. |
| `TORCHSNAP_PROFILE_DIR` | An absolute path. Settings, data, cache and logs of the instance live below it. See [Test instances](control-api.md#test-instances). |
| `TORCHSNAP_TEST_INSTANCE` | Turns the control API on without a setting and registers no global shortcut. Refused without `TORCHSNAP_PROFILE_DIR`. |
| `TORCHSNAP_UPDATE_FEED` | An https URL the updater reads instead of the release feed. |
| `TORCHSNAP_UPDATE_INTERVAL` | Seconds between two automatic update checks, instead of 24 hours. |
| `TORCHSNAP_UPDATE_PUBKEY` | Only in a build with the `test-update-trust` feature: the public key the updater trusts instead of the release key. A feed on `http://127.0.0.1` is accepted in that build as well. |
| `TORCHSNAP_UPDATE_REFERENCES` | Any value. The visual tests store what they render as the new references instead of comparing. `just test-visual-update` sets it. |
| `TORCHSNAP_DOCS_GALLERY_DIR` | The directory `just docs-gallery` writes its pictures to. Default `target/docs-gallery/`. Give an absolute path: the tests run in `crates/torchsnap-app/`. |

`TORCHSNAP_GIT_HASH` is not for you to set: `crates/torchsnap-app/build.rs`
writes it at build time from `git rev-parse --short HEAD`, and `info.git_hash`
of the control API reports it.

Some tests read variables too: `TORCHSNAP_REAL_UPDATE_ARCHIVE` (a real
release archive for ignored tests of the updater's verification and extraction;
`just release-real-archive-tests` downloads the 0.16.0 archive and runs them),
`TORCHSNAP_SI_ROLE` and `TORCHSNAP_SI_ARGS` (child processes of the
single-instance tests), `TORCHSNAP_CRASH_TEST_DIR` and
`TORCHSNAP_CRASH_TEST_MODE` (the crash hook test) and
`TORCHSNAP_CONSOLE_NOTE_DIR` (the console crash note test). The release
recipes' variables are in `docs/releasing.md`, "Releasing".

## Adding a dependency

1. Check the licence for the exact version that lands, together with
   the crates it pulls in: `cargo metadata --format-version 1` has a
   `license` field per package. AGENTS.md, "Dependencies", lists which
   licences are acceptable and what needs a decision first.
2. Add it to the crate that uses it with `cargo add -p <crate>`. The
   GPUI crates are the exception: they pin each other to one exact
   version, so they live once in `[workspace.dependencies]` of the root
   `Cargo.toml`, all at that version.
3. Commit the root `Cargo.lock` with the dependency.
4. Run `cargo test -p torchsnap-architecture`. A dependency
   against the table above fails there.

## Adding a runtime file

A file the app reads at run time from `Contents/Resources` needs entries
in three places:

1. `packaging/macos/resources.manifest`: a `<source> <destination>` line.
   `tools/bundle-app` copies the source into the bundle, and a source
   that does not exist fails the assembly.
2. `packaging/macos/required-resources.txt` and `REQUIRED_RESOURCES` in
   `crates/torchsnap-platform/src/resource_name.rs`, when the code looks
   the file up. The two lists must be equal, and a unit test compares
   them. `tools/verify-bundle` checks each listed path against a built
   bundle. A directory ends in a slash and must hold at least one file.
3. `ResourceName` in the same Rust file, for a new directory the app
   resolves by name. It has the place in the bundle (`bundle_path`) and
   in a checkout (`checkout_path`), and a test checks that every name has
   a manifest destination and a required path.

The mascot set is the exception to the one-file-per-line rule: the
bundle holds it as the single file `mascots.pack` (ADR 27). `just
stage-mascot-pack` builds it from `assets/mascot/` with
`tools/build-mascot-pack` into `target/mascot/mascots.pack`, and `just
bundle` and `just bundle-smoke` run that recipe first. The pack holds
the `snappy-*.webp` images, `mascots.json`, `mascot-groups.json` and
`timezone-coordinates.json`, all stored uncompressed.
`tools/verify-bundle` fails when an image `mascots.json` implies is
missing or one it does not list is present. A debug build outside a
bundle reads `assets/mascot/` directly, so changing a mascot file needs
no pack build there.

## Licences of the Rust crates

`just bundle` and `just bundle-smoke` run `just stage-rust-licences`
before their builds, as part of the resources they depend on. It fetches
the crates of every platform first, since cargo-about runs offline, then calls `tools/generate-licences`, which runs
cargo-about for the app crate and the `gadgets/` workspace and writes
`target/licences/rust-crates.txt`, shipped as
`licenses/Rust-crates.txt` (ADR 42). `just install` installs the pinned
cargo-about, as does `just install-cargo-about` alone; the version is in
`packaging/licences/cargo-about-version`. The allow-list is
`packaging/licences/about.toml`. A crate whose licence is not on it fails
the run. Adding a licence needs the maintainer's decision (AGENTS.md,
"Dependencies"). A new crate in the workspaces declares its `license`.

`just stage-acknowledgements` runs after it. `tools/compose-acknowledgements`
joins `THIRD-PARTY-NOTICES`, the Inter, Geist Mono and Heroicons
licences and the crate licences into `target/acknowledgements/ACKNOWLEDGEMENTS.txt`, shipped
as `ACKNOWLEDGEMENTS.txt` in `Contents/Resources`. The "Acknowledgements"
row in the About section of Settings, General has an "Open" button that
opens that file in the default viewer. The separate files stay in the
bundle unchanged. Outside a bundle a debug build opens the checkout's
`THIRD-PARTY-NOTICES`; a release binary outside a bundle leaves the About
section out.

## Bundle and release files

`packaging/macos/` holds what `tools/bundle-app` and `tools/verify-bundle`
read:

- `Info.plist.in` is the template of the bundle's `Info.plist`.
  `tools/bundle-app` replaces `@VERSION@` (the short and the build
  version) and `@MIN_MACOS@` (the content of `min-macos`). The template
  also registers `.torchsnap` archives as a type Torchsnap owns, names the
  app icon in `Assets.car` and sets `LSUIElement`. A new key goes into the
  template, and `tools/verify-bundle` checks the keys it knows.
- `path-allowlist.txt` lists literal path prefixes. `tools/verify-bundle
  --check-paths` fails on every path below the home directory or the
  checkout in the release binary's strings, except a path that starts
  with one of the entries. The file has no entries now. `just bundle`
  builds with `--remap-path-prefix` for both directories, outside the
  home directory.
- `resources.manifest` also copies `crates/torchsnap-ui/assets/fonts/LICENSE.txt`
  to `licenses/Inter-OFL.txt` and `GeistMono-OFL.txt` from the same
  directory to `licenses/GeistMono-OFL.txt`. The fonts embedded in the
  binary are under the SIL Open Font License 1.1, which asks for its text
  to travel with them, and `required-resources.txt` lists both files.

`.github/workflows/ci.yml` runs `just fullcycle` on every push to `main`,
on pull requests and on demand, on a `macos-latest` runner. It runs only
while the repository is public. The workflow has read access to the
contents and no secrets, since releases are built on a maintainer's Mac.
A newer push to the same branch cancels a running check.

## Platform services

Every operating system service is a trait in
`crates/torchsnap-platform/src/lib.rs`. `Platform` holds the `Send +
Sync` services (`Opener`, `Clipboard`, `LoginItem`, `SystemAppearance`,
`Resources`, `SingleInstance`, `BundleInstaller`, `AppDiscovery`,
`AppLauncher`, `SystemSettings`, `Icons`, `SystemInfo`).
`MainThreadPlatform` holds the ones that must stay on the main thread
(`Screens`, `OverlayWindow`, `AppActivation`, `AuxiliaryWindow`,
`Hotkeys`, `Tray`, `KeyCapture`, `Alerts`). `MainThreadPlatform::install`
makes them the calling thread's, and `MainThreadPlatform::current`
returns them. Events
that start in the operating system (hotkey presses, tray events,
forwarded launches) leave through `PlatformSinks`, which is given once at
construction.

A new service is a trait plus three implementations, one file each:

- `macos/<service>.rs`, compiled on macOS only.
- `unsupported/<service>.rs`, which answers every call with
  `PlatformError::Unsupported` and a query as a system without the
  service would.
- `fake/<service>.rs`, an implementation on the shared `Fake`.

`linux::build` in `linux/mod.rs` builds the Linux `Platform` and
`MainThreadPlatform` from the services Linux has and takes the rest from
the unsupported ones (ADR 83). A service whose code
is the same on both systems lives once at the crate root and gets what
differs as a value: `resources.rs` is the `Resources` of both, and each
system's `platform()` passes its `InstallLayout` (`Contents/MacOS` with
`Contents/Resources`, `bin/` with `share/torchsnap/`, ADR 78). A shared
implementation that needs Unix calls lives in `unix/<service>.rs`,
compiled on both: the single instance guard, whose only per-system code
is how it reads the user id of a connecting process (`getpeereid` on
macOS, `SO_PEERCRED` on Linux).

`Platform::features` (`Features`) says which features the platform has:
the Dock, the login item, global shortcuts the app registers itself, and
the system actions of the system commands gadget (the session, dark
mode, the trash, the screen saver and the disc drive). The UI builds a
row, runs a start step or lists a launcher entry for a feature only where
it exists, so a missing one never shows as an `Unsupported` error. macOS has
`Features::ALL`, `Platform::unsupported()` has `Features::NONE`, and a
platform that builds on `unsupported()` names the features it
implements. The fake has every feature until a test changes
`FakeState::features`. A field is added only when a row, a start step
or a launcher entry reads it.

Tests build a `Fake`, take `platform()` or `main_thread()` from it and
hand those to the code under test. `Fake::state()` scripts what the
services answer (`FakeState` has a field per service) and `Fake::calls()`
lists what the code did, one `Trait::method args` string per call.
`Fake::fail("Trait::method")` makes that operation fail.

A fake gets tests only for the rules it copies from the real service: the
hotkey pause, replace and resume semantics, the whole-path-component match
of a mount point, a tray item's relabel and hide. That it records a call,
returns the error or answer a test chose or refuses as `Unsupported` is not
tested in the fake's own module. The tests of the code that uses the fake
read the same records and fail with a name that says what broke. The same
holds for the other test doubles (`torchsnap-app/src/test_support/`,
`torchsnap-control/src/host_testing_tests.rs`).

The app calls the operating system only through these traits. A direct
`objc2` dependency of `torchsnap-app` or `torchsnap-ui` fails the
architecture test.

The app branches for exactly macOS (`cfg(target_os = "macos")`) and Linux
(`cfg(target_os = "linux")`), with no placeholder for other systems: it
is not compiled for them. The library crates compile on every target CI
checks, Windows included, through `cfg(unix)` and
`cfg(target_os = "linux")` gating and `Platform::unsupported()`, without
code written ahead for Windows. Windows gets its own branch when it is
supported (ADR 78).

### Linux desktops

Linux services differ between desktops, and the code that chooses
between them is in one place (ADR 83). `LinuxSession`
(`linux/session.rs`) holds what the desktop session offers the process,
built once at start; the app fills `display` from GPUI's
`compositor_name()`. `linux::build` is the only place that chooses a
Linux implementation. Each implementation that depends on the session
has `fn from_session(&LinuxSession) -> Option<Self>`, which returns
`Some` when the session has what it needs.

A Linux service meets a difference between desktops in one of three
ways, named in the service's module doc:

1. **Value.** Only data differs (a theme name, a path). `linux::build`
   computes it once from the session and one implementation takes it.
   Several sources are a list walked by `find_map`.
2. **Split.** The behaviour differs. One implementation per mechanism,
   each with `from_session`. `linux::build` takes the first that returns
   `Some`, in a fixed order: the freedesktop or portal standard, then
   desktop-specific ways, then the unsupported one.
3. **Chain.** A fallback that is only known at call time. The method
   tries its steps in order, each step its own function, at most two
   steps in one method. A step runs only if the one before cannot have
   had the effect.

Never:

- a branch on `XDG_CURRENT_DESKTOP` or a desktop name, except where a
  specification defines its use, and in logs;
- a read of the desktop session's environment outside
  `linux/session.rs`;
- a check of what the session offers outside a `from_session`;
- a `Features` field set from the session;
- a trait whose implementations copy a method that does not differ
  between them.

Looked at again before it lands: a chain that would get a third step or
reach a second method; an implementation that would copy a sibling's
method unchanged; a value that would need code instead of data. A commit
that adds a desktop's way names which of the three it is.

| Service | Way | Implementations |
|---|---|---|
| `OverlayWindow` | split | `X11Overlay` (X11), `DialogOverlay` (Wayland), `Unsupported` |

### The launcher window

The launcher opens through `OverlayWindow`, which lives in the platform
crate and knows nothing of GPUI. `creation()` says how the window opens
(`OverlayCreation::Popup` or `Dialog`), and `place` answers with
`Placed`: `Done` when the platform moved and sized the window itself,
`ResizeTo` when the app must size it through GPUI.
`crates/torchsnap-app/src/shell/overlay.rs` is the one translation of
both into GPUI. `MacPanelOverlay` opens a pop-up and places it through
AppKit. `DialogOverlay` (Wayland) opens a dialog without a parent, which
Mutter centres, and leaves the size to the app; its work area is the
window's display without GNOME's top bar. `X11Overlay` opens the same
kind of dialog and moves it to the frame with x11rb (ADR 88); its work
area is the monitor under the pointer cut by `_NET_WORKAREA`. On Wayland
GPUI learns the window's display only after the window is shown. Until then the fit takes the
tallest display GPUI knows, and the registry places a dialog again when
the work area of its display turns out lower
(`refit_when_the_display_shrinks` in `shell/registry.rs`).

## Searchable lists

A list that is filtered by typed text implements `Searchable` from
`torchsnap_base::search` on its item type. It only hands out the parts to
search as `Haystack`s, and a value that costs something to write as text
(a number, a duration) as a `LazyText` that says through `may_contain`
which needles it can hold. `CaselessNeedle::matches` does the rest. The list
also holds a `Narrowing`, reports each change of the filters to it, and
calls `refilter` to catch up, so that an extended text checks only the rows
already shown. The console's `Record` and `View` are the example.

## Threads, ports and adapters

GPUI state lives on the main thread and is not `Send`. Core runs on its
own tokio runtime and calls the app from its threads. Two crossings
connect them, both in `torchsnap-app/src/bridge/`:

- `MainThread` (`bridge/main_thread.rs`) takes a closure from any thread
  and runs it on the GPUI foreground. `post` does not wait. `ask` waits
  for an answer for two seconds, fails at once when called on the thread
  that created the queue (the GPUI foreground, or a test's own thread for
  `recording()`), and fails with `ShuttingDown` after the app began
  quitting. Call `ask` from the blocking pool or a plain thread, never
  from an async task: the wait parks an executor thread. After a
  `Timeout` the closure may still have run.
  `MainThread::recording()` gives tests a queue they drain with
  `run_pending` or `run_next`.
- Models reach core through `bridge::call` (`call`, `call_blocking`),
  which runs a future or a blocking job on core's runtime and returns a
  GPUI `Task`. Dropping the task aborts a future. Decoding a picture that
  a gadget or a website supplied goes through `call_image_decode`, onto
  `ImagePool::shared()`: three threads that no gadget call uses, at most 64
  jobs, and a job beyond that answers `BridgeError::PoolFull`. A gadget has
  two decodes in flight at once and a website one. Core's streams come
  back through `bridge::pump` (`pump`, `broadcast_stream`,
  `watch_stream`). A broadcast that lagged arrives as
  `Broadcast::Lagged(n)`.

Each model reaches core through one trait in `src/ports/` that takes and
returns plain data and core data types, never a GPUI type. The adapters in
`src/adapters/` implement the ports over core's handles, and `src/test_support/`
has fakes of the ports for model and window tests (behind the
`test-support` feature). The maintenance model and the welcome window have
no port: they hold core's frecency store, website metadata service and
`WelcomeState`, and `test_support::maintenance::MaintenanceStores` builds the
stores over a temporary directory. Windows never name an adapter or the
bridge, as the architecture test requires.

A model runs a port call that returns `Result<_, PortError>` through
`BlockingPool::run_port`, which turns a job that did not finish into a
`PortError` with the sentence it is given.

Production types carry no test-only variant, field, counter or hook. A
test steers a production path through a seam that the app also uses, or
reads a result the path already returns:

- `BlockingPool` is `Core`, `ImageDecode` or `Runner(&dyn JobRunner)`.
  Only tests implement `JobRunner`, in `test_support::pools`:
  `BlockingPool::TEST_EXECUTOR` runs a job on GPUI's executor, `FAILING`
  loses it, `DEFERRED` keeps it until `run_deferred_jobs`, and a
  `PrivatePool` is an image pool of the test's own. `Counting` wraps a
  runner and counts the jobs asked of it. A runner that returns
  `Dispatch::Inline` lets the awaited task run the job itself, because
  GPUI's `Task` cannot be mapped and a second task adds an executor turn
  that a test stepping the executor by hand would see.
- The platform start step installs what windows and models read:
  `platform::install_app_services` sets `AppState`, the `AppPool` that
  `OpenerJobs::new` and `LoginItemModel::new` run their calls on, and the
  `Surface` through which `present::activate_app` and the menu code call
  GPUI. The readers (`AppPool::of`, `Surface::of`) panic when nothing is
  installed. A test installs `test_support::app::on_test_executor` or
  `on_core`, or a `test_support::surface::Recorder` that counts
  activations and keeps the Dock menus that GPUI's test platform drops.
- `OverlayWindow::handle_of` and `AuxiliaryWindow::handle_of` give the
  raw handle of a window. The fake platform returns a stand-in for the
  windows of GPUI's test platform, which have none.
- `LogFile::with_parts` takes a `Renamer` and a `CompressionWatcher`, so a
  test can fail a rename or hold the writer inside a compression. The
  static logger sets the `log` level only after `log::init` installed the
  setter.
- `VirtualList::count_built_rows` wraps the row builder and counts the
  rows the list asks for.

The crates below the app follow the same rule, with these seams:

- `WasmGadgetBridge` tells a `StartProbe` where a start has got to: before
  the instance exists, before the database opens, while the component is
  instantiated, after the guest's `start` and after the last guest call of
  the start, and when a search has registered its order. The app runs with
  `Unobserved`; a test installs a probe through `with_start_probe` before the
  bridge's first start, as `TestProbe` in `bridge_tests.rs` does.
- Where a test must place an event between two steps of production code,
  the code takes the step as a parameter that production fills with a no-op:
  `Waiting::wait_with` (the moment before a caller abandons a call),
  `Watching::finish_with` (before the end of a slow call takes the call's
  lock). `EpochTicker::start_joinable` returns the ticker's thread, which
  `start` detaches.
- `GuestDatabase::open_with` takes the worker's `WorkerSeams`: the
  `LockWait` that waits one step for a lock, and the `SchemaLook` that runs
  after a statement of the guest. `FilesystemCap::below_root` swaps the
  `DiskLocation` of a cap for one below a test root. The migration time limit
  of a gadget's database is `ProvisioningContext::migration_limit`.
- A test sees that a markdown node was not parsed again by the identical
  `Arc` that `MarkdownIntake::take` returns.

`src/shell/registry.rs` opens, focuses and closes the windows. A window
implements `WindowSpec` (`src/shell/spec.rs`) and registers with the
registry. Every close goes through `registry::close`, which asks the
window's `may_close`: the drawn close button, and the system's close
(the close button the system draws, Alt+F4, the window menu's Close),
which the registry refuses to GPUI and carries out on a later turn. An auxiliary
window takes its options from `shell::chrome::auxiliary_options` and draws
its frame with `shell::chrome::window_chrome` (ADR 81): the
`WindowChrome` of `torchsnap-ui` asks GPUI per window whether the system
or the app draws the frame, and draws the title bar, and where the app
draws the frame, the window buttons, the resize border, the rounded
corners and the shadow. A new window is created on a later turn: `registry::open`
returns once the request is taken, and `registry::open_then` calls back
once the window is shown or the open failed. A second request for a
window that is still being created creates no second window; the latest
one is applied once the window exists, and a close in the meantime
drops the pending open. `src/shell/testing.rs` holds the checks every
window's tests share: its key bindings have handlers, a closed window
leaves nothing behind, and Tab walks the controls in order. Tests open a
window through its `testing::open`, which opens and runs the executor
until it is parked.

## Visual tests

A story is one state of one component, a `Story` in a `STORIES` slice of
a module under `crates/torchsnap-ui/tests/visual/stories/`, listed in
`SOURCES` in `stories/mod.rs` (its module documentation has the steps).
The harness that renders a story is `tests/visual/harness.rs`. The
library holds no stories.

`just test` runs them with every other test. They render every story in
light and dark and the screenshot tests of the windows of
`torchsnap-app` (`windows/*/screenshots.rs`), and compare each image with
the PNG tracked in the crate's `tests/references/`. A
story `Button` / `primary` has the references `button-primary-light.png`
and `button-primary-dark.png`. The comparison is pixel-exact unless a call
gives a `Tolerance`, and a different image size always fails. A failed run
lists each changed image and writes `<name>.diff.png` next to the
rendered image in `target/screenshots/`, with the differing pixels in red.

A window's screenshot test builds its scene with `Scene::new(size,
appearance, setup, build, drive)` and `capture`, and compares both
appearances with `check_both(name, |appearance| image)` from
`crate::test_support::screenshots`, which reads `<name>-light.png` and
`<name>-dark.png` from `tests/references/`. It renders and compares both
appearances before it fails and names every image that differs.

On macOS the renderer is GPUI's Metal one, drawing into an off-screen
texture, so the machine needs Metal. No window opens and a locked screen
does not matter. On Linux the harness draws emoji with
`assets/fonts/TorchsnapEmoji.ttf`, the font file a Linux install ships, and
panics when the checkout lacks it.

`just test-visual` runs only these tests. They are in no cargo feature,
so `cargo test --workspace` runs them as well. In nextest they form the
test group `screenshots` of `.config/nextest.toml`, which lets two run at
a time: a story run peaks at about 2.9 GB, and each test is a process of
its own. The profile `without-screenshots` of the same file leaves them
out. CI selects it with `NEXTEST_PROFILE` while it is open whether the
references hold on GitHub's macOS runner (todos
`01M7MPMVC996MQC4XAK63K65WZ` and `01M7MPP9AJ3SEHZ2WE4M3T4RNR`).

GPUI's test platform answers that the system never hides idle scrollbars,
so a window that follows the system draws its bars always, with a strip. A
test that needs the other answer holds a
`torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(true)`
for its length. A bar set to `ScrollbarVisibility::OnHover`, as the
launcher's are, shows nothing at rest in either case, so the launcher's
references draw none.

A test that reads the quads of a frame takes them from
`torchsnap_ui::test_support::quads::painted_quads(window)`, not from
`Window::painted_quads`. GPUI hands the scene several quads for one painted
quad that has a border or rounded corners (a square interior and up to four
strips under their own masks), and drops a quad whose colours are all
transparent. The helper joins the pieces again; `paints_border` tells a
border from the rectangles GPUI draws for a border without rounded
corners.

After you change a component, run `just test-visual-update`, look at the
changed PNGs and commit them with the change. The recipe also deletes
story references of this platform that no story produces any more. The
references of the app crate's windows have no such check, so remove those
of a deleted window test by hand. The recipe skips the app crate's
tests that plant a changed pixel, since an update would store the planted
pixel as the reference.

## The docs gallery

The UI kit reference of the docs site shows each building block in a
picture of the launcher with a view that uses it. There is one picture
per block, grouped as the reference's pages are (layout, text,
collections, controls, facts) and named `<group>-<block>`, for example
`collections-list-with-detail` or `controls-dialog`. `just docs-gallery`
renders them with the renderer of the visual tests, in light and dark, and
writes `<name>-light.png` and `<name>-dark.png` into
`TORCHSNAP_DOCS_GALLERY_DIR` (default `target/docs-gallery/`). A picture
shows the launcher as it appears on screen: the default Snappy standing on
the card, the search field above and the footer below. The window's margin
is cut off and everything outside the card and the figure is transparent.

The gallery compares nothing and has no references, so a change of a
scene's text fails no test. Its tests are `#[ignore]`d, which keeps them
out of `just test` and `just test-visual`; the recipe runs them with
`--run-ignored only`. The mechanism is in
`crates/torchsnap-app/src/windows/launcher/screenshots/docs_gallery.rs`
and the scenes of each group in the folder of the same name. They build
their trees with the kit's public builders, as a gadget author would, so a
scene's code can stand as the example on the page. Every scene also passes
the host's check of a gadget view: the tree is encoded to the JSON a gadget
sends and checked with `from_wire(.., Root::View, &Caps::HOST)`, as the
gadget runtime does, and only the checked tree is rendered. A refusal
fails the scene's test with the refusal text, so each picture shows what a
gadget can send. The small helpers at
the top of `docs_gallery.rs` (`glyph`, `row`, `cell`, `stacked`) only
shorten the primitives' struct literals and are not kit API. To add a
picture, add a `GalleryScene`, a line in `gallery_tests!` and nothing
else. A scene that shows placeholders calls `.loading()`, which takes the
picture after the wait the host holds them back for. The docs use pictures
rendered on macOS, since Linux draws other glyphs and emoji.

The group `primitives` (`docs_gallery/primitives.rs`) shows the primitives
that no kit component stands for, named `primitives-<name>`. A scene can
also send pictures with the view (`with_images`, keyed as an `image` node
names them), press keys before the picture (`pressing`, for the focus ring
of a tab group) and put the pointer down on a place of the card
(`pointer`). `decode_budget` lowers the pixels a gadget's pictures may take
in a second, so a later picture waits for its turn and its `image` shows
the placeholder of a picture on its way. The pictures cannot show motion:
`animate` is drawn as the still frame the host draws under Reduce Motion.

The pictures of the docs site's app screenshots go into the `site/` folder
of the gallery directory, under the file names the site uses
(`site/launcher-light.png`, `site/mascot-cosplay-dark.png`), so one copy of
that folder fills the site's `src/assets/screenshots/`. They come from the
second kind of scene, `RowsScene` in `docs_gallery/rows.rs`: the plain
launcher with a query typed, result rows from a fixture backend, an icon
table that maps the rows' asset icon paths to picture bytes, the selected
row and a figure on the card. A `FigureSpec` names the figure's variant and
mode: `FigureSpec::DEFAULT` is the plain Snappy in the centre, and the
sidekick mode shows the half size figure mirrored on the right edge, with
its pixels mirrored too so that the crop above the card follows the figure.
A scene is a `RowsScene` const and a line in `site_tests!`.

The rows of a native gadget (`search`, `gadget-app-launcher`,
`gadget-system-preferences`, `gadget-builtin-commands`,
`gadget-system-commands`) are not written into the scene. `Rows::Native`
runs the app's `CoreLauncher` over a real `GadgetHost` that holds the
built-in gadgets, registered as the app registers them, on a recording
fake platform (`test_support/builtin_launcher.rs`, driven by
`docs_gallery/native_rows.rs`). The scene lists the apps
and settings panes of a made-up system (`SystemFixture` in
`docs_gallery/system_fixture.rs`), so ranking, match highlights, titles,
subtitles and the files of the icons are what the gadgets produce. The
search runs once, before the window opens, and the window replays its
messages.

The icons of the listed apps and panes are the ones macOS draws, and a
pane's bundle is found among the system's own by its id. A listed app that
is not installed, a pane the Mac lacks (the failure lists the ids it has)
or an icon the system cannot draw fails the scene with a message that names
it, so no picture shows a generic icon in place of the real one. Other
systems cannot draw these icons: a scene that needs them, or the System
Commands gadget, which lists commands on macOS only, writes nothing there.
It says why in `skipped/<name>.txt` in the gallery directory.
`docs_gallery_stand_in_native_rows` renders the layout of the icon scenes
with a stand-in icon into `stand-in/` of the gallery directory, to check
them away from a Mac; those pictures never belong on the site.

The rows and views of the gadgets built as WASM, and of the clipboard
history, come from the same launcher and host. `Rows::Gadgets` runs a
`Setup` (`test_support/builtin_launcher.rs`) that adds the built components
to the host, and `docs_gallery/views.rs` opens a gadget's view in the
window itself: it types the view's prefix, or asks for the view of a gadget
without a prefix as a shortcut does, and waits until the gadget's tree has
arrived and stays the same. The gadgets are registered with
`GadgetHost::register_with_caps`
(`test_support/wasm_gadgets.rs`), so the host provisions each gadget's
capabilities from its manifest, as it does in the app. Only what reaches out
of the process is replaced, by the gadget's `Edge`:

| Picture | Gadget | What stands in |
|---|---|---|
| `gadget-calculator` | Calculator | Nothing. Its history is written by the gadget's own copy action, run through `execute_inline`, and each record is dated back with one `UPDATE`, since the gadget stamps a record with the moment it writes it. |
| `gadget-emoji-picker` | Emoji Picker | Nothing. |
| `gadget-calendar` | Calendar | Nothing. The gadget reads the host's clock, so the picture shows the month of the day it is rendered on. |
| `gadget-clipboard-manager` | Clipboard (built in) | `ClipboardGadget::seeded` (feature `test-support` of `torchsnap-builtin-gadgets`): the gadget watches the system clipboard through clipboard-rs, which has no seam, so a seeded gadget writes its history through the store's own `store_entry`, dates it back and watches nothing. Otherwise the clipboard of the machine that renders would end up in the picture. |
| `gadget-open-url` | Open URL | The website metadata service, pointed at a made-up site (`Site` in `test_support/local_services.rs`) that serves torchsnap.app's title and icon. The icon is a copy of the website's `favicon-32.png` (`test_support/fixtures/`). |
| `gadget-bangs` | Bangs | An HTTP capability that permits no origin, so it downloads nothing, and a site without pages, so the row keeps the gadget's own icon and no third-party favicon. |
| `gadget-awake` | Awake | `Edge::Amphetamine`: Amphetamine's bundle below a made-up filesystem root and an `osascript` that answers "running, no session". Awake looks for a backend on macOS only, so the scene is skipped elsewhere (`skipped/gadget-awake.txt`); the icon of Amphetamine comes from the Mac's application lookup. |
| `gadget-zerotier` | ZeroTier | `ZeroTierService`, a server on a free port that answers `/status` and `/network` with one made-up network. `Edge::LocalService` gives the gadget an HTTP capability built from its manifest that sends requests for the granted `localhost:9993` to that port, so the scene renders while a real ZeroTier holds 9993. The gadget gets a made-up token through its `manual_token` setting. |

The `view-height-*` pictures are no docs pictures and land in the gallery
directory itself. They show the card's height under ADR 0071: the Emoji
Picker with a few matches (`emoji-few`), the Calculator with one answer
(`calculator-fresh`), the clipboard history of three entries, which asks
for the whole area (`clipboard-short`), and the Calculator's view before
its first tree, under its one placeholder row (`placeholder`).

The Dictionary's launcher picture needs imported data, which no scene
installs. `gadget-dictionary` is a `GalleryScene` over the tree that the
launcher screenshot tests draw for `dict laufen`
(`screenshots/dictionary.rs`, which mirrors the gadget's view). It runs no
gadget and lands in the gallery directory itself.

The gadget pictures of the website's landing page come from
`docs_gallery/web.rs`. A `WebScene` is a rows or view scene of the kinds
above with the figure the website chose for the gadget:

| Picture | Query | Figure |
|---|---|---|
| `emoji-picker` | `:part` | `pirate-nsfw` |
| `calculator` | `2^32 - 1` | `round-shades-two-pills` |
| `bangs` | `pantine !crates` | `battle-scarred-cyborg-2-nsfw` |

They go to `web-gadgets/light/<name>.png` and `web-gadgets/dark/<name>.png`
in the gallery directory, the layout of the website's
`web/src/assets/gadgets/`. Unlike the docs' pictures they keep the card's
shadow on a transparent margin, framed as the pictures of the Tauri app
were: the figure's head at the top edge, 52 points beside the card and 68
below it, so a picture is 1568 pixels wide. The shadow fades out over the
last 16 points of the margin. The renderer draws the window over opaque
black, which hides the shadow, so `web.rs` draws an empty `Card` of the
launcher card's place and size twice more, over black and over white, and
takes the colour and coverage of the border and the shadows from the
difference of the two. Bangs lists five System Settings panes below the
bang (`WEB_BANGS_SYSTEM`), so its picture needs macOS like the other
scenes with pane icons; `docs_gallery_stand_in_web_bangs` renders its
layout with stand-in icons into `stand-in/web-gadgets/`. `just
docs-gallery-web` renders only the website's pictures.

`just docs-gallery` stages the bundled gadgets (`just stage-bundled-gadgets`)
and packs ZeroTier (`just bundle-gadget zerotier`) first. A scene whose
gadget has no build fails and names the command; it never skips, since a
picture made without the gadget would show an older one. The tests that run
a built gadget (`build_for_test`) skip it in a checkout that built none, as
the gadget runtime's tests do, and fail under
`TORCHSNAP_REQUIRE_GADGET_BUILDS=1`, which `just test` sets after the build.
A picture's times (`2 min ago`) are relative to the moment it is rendered and
stay within the half hour that lists as minutes, so the time of day does not
change them.

The same recipe renders the window samples of the docs
(`window-welcome-*`), each in two framings: `plain`, the window as the
renderer draws it with the corners of a macOS window, and `framed`, with
the edge lines, the shadow and the three window buttons macOS draws round
it. The drawing is in `crates/torchsnap-app/src/test_support/docs_window.rs`,
outside the renderer, and its numbers are measured from two screenshots of
a real macOS window (the file's documentation names them). The frame has no
bar of its own: every window opens with a transparent title bar and draws
its own (ADR 81). A window's own `screenshots.rs` holds its sample as an ignored
`docs_gallery_window_*` test that gives `write_window_samples` the window's
picture and the place of its buttons.

The Settings pictures of the docs site (`site/settings-*.png`) are the whole
Settings window in the framed variant only, light and dark
(`write_framed_samples`). They live in
`windows/settings/screenshots/docs_gallery.rs`: a `DocsWindow` names the
section, the window's width, the gadgets that were installed and those that
install on restart, the permission lists that show open, the settings the
user changed, the statistics the gadgets answer, what a gadget's own settings view draws
(`settings_view`, used for the dictionary's status view, scripted by
`dictionary.rs` of the visual tests) and what the host's history and cache
hold. A scene is a `DocsWindow` and a line in `site_windows!` in
`docs_gallery_tests.rs`.

- The window is as tall as its page. `fit` draws it at a height, reads how
  many points the page overflows by from the last frame and draws it again
  that much taller, so no picture shows a window that scrolls.
- The gadgets come from `gadgets/*/manifest.toml` and the native gadgets'
  metadata through `adapters::gadgets::describe`, the function the app lists
  its gadgets with: names, versions, permissions, settings pages and their
  defaults are the repository's. The permission lines name the paths of the
  system that renders, so the Gadgets picture belongs on a Mac.
- The statistics of the host's pages are real: `usage_history` fills a
  frecency store and a website metadata cache with invented usage, and the
  maintenance model reads them. The statistics of the gadgets are scripted
  with `FakeGadgets::script_stats`. The clipboard's block comes from
  `torchsnap_builtin_gadgets::clipboard::statistics_block`, the function the
  gadget builds its answer with, and its page from `declared_settings_page`.
- A permission list opens through `StartOpenPermissions`, a test-only global
  the Gadgets page reads when a row first draws, since an offscreen window
  has no pointer and the headless context cannot look up an element's
  bounds.
- `install-review` and `install-review-replace` are the same window with the
  install review over the dimmed Gadgets page (`DocsWindow::review`). The
  review is ZeroTier's own manifest through `build_review`
  (`screenshots/docs_review.rs`); the replacement edits that manifest into an
  invented 0.2.0 that reads one more file, `${xdg-config}/ZeroTier/One/local.conf`,
  which the review marks New. The review's body takes the height the window
  leaves the modal and scrolls only when that is not enough, so a picture of
  the window's height shows every permission as the app draws it.
  The path lines name the system that renders, so these pictures belong on a
  Mac too.

The pictures of the Update window (`update-available`, `update-failed`), the
Welcome window (`welcome-start`, `welcome-startup-updates`, `welcome-done`)
and the developer console (`devtools-console`) are written by
`docs_gallery_site_*` tests next to the windows' own screenshot tests, in
`windows/{update,welcome,console}/screenshots/docs_gallery.rs`. They use
fixtures of their own (an offer from 0.17.0 to 0.18.0 whose notes hold no
link, a console session with invented records), so no reference changes.
Welcome's last page needs the mascot pack in the scene's resource directory
(`Variant::WithMascot`).

## Test executables and kache

`just test-target`, `just test-unit` and `tools/test-repeat` build only the
test executable a run needs, and `just test-affected` runs only the
crates a change reaches; [Testing efficiently](#testing-efficiently)
has the measurements.

`just test-workspace` and `just test-affected` run the tests under
cargo-nextest through `tools/nextest` (ADR 0051). nextest starts each
test as a process of its own, so a test cannot rely on state another
test of the same executable left behind, and a lock that keeps two tests
apart works only inside one process. `tools/nextest` leaves kache's test
runner out when the target runner variable of the host names it, since
kache's scheduler then paces every test process; any other runner stays.

`.kache.toml` sets `cache.cache_executables = false`, so kache, the rustc
wrapper, does not store linked test executables or run `dsymutil` on
them. A test executable of a crate that just changed never gets a cache
hit, so storing it is a pure write: after a one-file change,
`cargo test --workspace --no-run` wrote 3.04 GB in 58 s with executables
cached and 0.62 GB in 33 s without. Tests therefore cannot rely on a
dSYM next to the executable. A frame of a test crate's own code can show
its symbol without file and line, so a test that checks such a frame
accepts the symbol form too (`tests/crash_hook.rs`).

## Gadget builds in the tests

`torchsnap-gadget-runtime`'s interface gate
(`every_built_workspace_gadget_loads_on_the_hosts_track` in
`src/interface_gate_tests.rs`) and
`crates/torchsnap-gadget-runtime/tests/bundled_gadget_wasm.rs` load the gadgets as
`gadgets/target/wasm32-wasip2/release/` and `target/bundled-gadgets/`
hold them. `just test` (through `just test-workspace`) runs
`just build-gadgets` and `just stage-bundled-gadgets` first, so they
never meet a build from before a WIT change, and sets
`TORCHSNAP_REQUIRE_GADGET_BUILDS=1`, so a gadget without a build fails
them. When no gadget changed, the step takes a few seconds. The first
run needs the network to download `bang.json` (see
[Bang data](#bang-data)); later runs work offline.

A plain `cargo test` builds no gadget. Without the variable, each of
these tests passes with a note on stderr for a gadget that has no build
(`-- --show-output` shows it). The test of the downloaded bang list
skips without `bang.json` also with the variable set.

## Bang data

The bangs gadget reads `gadgets/bangs/assets/bang.json` as its offline
fallback. The file is gitignored. `just asset-bang-data` downloads it
(`just install` runs it) and replaces an existing file only when the
download is a non-empty list of bangs with the `t`, `s`, `u` and `d`
strings the gadget reads. `just bundle-gadget bangs` downloads it only
when it is missing, so a stale file stays until `just asset-bang-data`
refreshes it. `tools/verify-bundle` opens the archives named in
`packaging/macos/required-gadget-assets.txt` and fails a bundle whose
`bangs.torchsnap` lacks the file or holds other data.

## Control channel tests

`just test-control` runs `crates/torchsnap-app/tests/control.rs` against
the built binary on a throw-away profile (see
[Test instances](control-api.md#test-instances)). The binary is built with
`window-screenshot`, so `window.screenshot` works. The tests start real
GPUI processes and open a launcher panel and status items on the screen,
so the recipe runs under `tools/with-lock`, which holds a lock on
`torchsnap-test-control.flock` in the per-user temporary directory
(`getconf DARWIN_USER_TEMP_DIR`), and a second run waits for the first
(up to 900 seconds). The kernel frees the lock when the run ends or is
killed, so there is no stale lock to clean up. The test processes inherit
the lock, so a process that outlives the run keeps it until it ends. The tests carry
`#[ignore]`, so `cargo test --workspace` does not run them. Run the recipe in the logged-in GUI
session, such as the Terminal app: over ssh GPUI renders every window as a
fully transparent image, so `a_window_screenshot_writes_a_png` fails with "the
screenshot has no opaque pixel".

To drive a running build by hand, start it with
`TORCHSNAP_PROFILE_DIR` and `TORCHSNAP_TEST_INSTANCE` set and talk to the
socket that `info.socket_path` reports.

## Profiling with Instruments

The bundle that `just bundle` builds is ad-hoc signed by the linker and
carries no entitlements. Time Profiler attaches to a process signed like
this, but Allocations does not: attached or launched, it stops with
"Failed to attach to target process". Allocations needs a target signed with
`com.apple.security.get-task-allow`. Sign a copy of the bundle with it:

    /usr/libexec/PlistBuddy -c 'Add :com.apple.security.get-task-allow bool true' /tmp/get-task-allow.plist
    ditto target/bundle/Torchsnap.app /tmp/Torchsnap-profile.app
    codesign -s - -f --entitlements /tmp/get-task-allow.plist /tmp/Torchsnap-profile.app/Contents/MacOS/torchsnap

Leave out `--options runtime`: under the hardened runtime, gadget code
also needs the entitlements of `packaging/macos/Entitlements.plist`
(ADR 0017). The copy is a snapshot, so sign it again after each `just
bundle`.

Start the copy as a test instance (see [Test
instances](control-api.md#test-instances)) and attach Instruments to its
pid; the process list also shows a Torchsnap in use, so pick by pid.
Drive the instance over its control socket while Instruments records.

Instruments asks for an administrator password on the screen
(authorization right `com.apple.dt.instruments.process.analysis`) the
first time a process records. Instruments.app keeps the authorization
while it runs, so later recordings from the same app do not ask again;
each `xcrun xctrace record` is a new process and asks again. Over ssh the
dialog cannot appear, and `xctrace` fails with authorization error
-60007. Instruments.app also needs Xcode's system components: when it
shows "Install Required", click Install; `xcodebuild
-checkFirstLaunchStatus` exits 0 once they are in place.

A timing race can vanish under Allocations with "Record reference
counts". The settings window's layer that stays alive after a close
(todo
`01M965Z8C9DBWMFZ3NVVR0F3T8-a-closed-settings-window-sometimes-keeps-its-metal-layer-and-up-to-52.md`)
stayed alive at the first close of a copy signed as above, but not once
in 66 closes of the same copy under the recorder.

## Accessibility

The goal is best effort (ADR 0038). The rules below are what the code
does today.

- GPUI reports an element to the screen reader only when it has an id and
  a role. `Accessible` (`crates/torchsnap-ui/src/a11y.rs`) carries the
  role, a label, a value, a description, a position in a set, the modal,
  hidden and disabled flags, the selected and toggled states and a
  placeholder, and `apply` sets them on an element.
  `Accessible::new(role)` is for a control that a visible text names.
  `Accessible::labelled(role, label)` is for one that has no such text,
  and a control that repeats on a page, such as Uninstall, takes
  `Button::aria_label` with the thing it acts on. `Button::icon` requires
  the label.
- The states that several controls share have one spelling, a trait of
  `torchsnap_ui::prelude` that a caller imports with
  `use torchsnap_ui::prelude::*;`: `Disableable::disabled`,
  `Selectable::selected` and `Sizable::small` (`ButtonSize`). A control
  has no inherent method of that name. A control that holds an
  `Accessible` keeps its disabled state in it, and `interactive`
  (`controls/interaction.rs`) reads it from there to drop focus and
  handlers and to flag the node disabled. `Icon::size` takes a pixel side
  and is not part of `Sizable`.
- A string child is drawn as text that the screen reader does not see.
  `a11y_text` (`crates/torchsnap-ui/src/a11y_text.rs`) makes a text node
  with an id (`text`), a heading with its level (`heading`,
  `heading_node`) or an alert (`alert`).
- Text ids are keyed by owner. The helpers take the owner's id and derive
  the id of each text from it, so every owner gets its own ids. GPUI's own
  `text!` macro derives the id from the source location, and a function
  that several owners share would give all of them the same id: the second
  node panics in a debug build and is dropped from the tree in a release
  build. Give each string of one owner its own `part`.
- A modal sets `modal` on its `Accessible`, as GPUI has no setter for
  it, and traps focus with `FocusTrap`.
- The window buttons a drawn title bar shows (`Button::window_control`)
  are no tab stops, an exception to the rule that every interactive
  component is one (ADR 81). They keep their role and their labels.
