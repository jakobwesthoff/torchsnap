# 33. Build the UI in GPUI and split the host into crates with a fixed layering

Date: 2026-10-23

## Status

Accepted

Amends [3. Keep settings in one store that announces every change, and migrate old keys while the file is read](0003-keep-settings-in-one-store-that-announces-every-change-and-migrate-old-keys-while-the-file-is-read.md)

Amends [8. Route a search to the catalog and to every gadget, and stream the answers](0008-route-a-search-to-the-catalog-and-to-every-gadget-and-stream-the-answers.md)

Amends [32. Drive the GPUI app over the control channel in an isolated test instance](0032-drive-the-gpui-app-over-the-control-channel-in-an-isolated-test-instance.md)

Amended by [74. Keep the clipboard implementations of macOS and Linux in a crate of their own](0074-keep-the-clipboard-implementations-of-macos-and-linux-in-a-crate-of-their-own.md)

Amended by [75. Watch and write the clipboard of macOS and Linux through one platform service](0075-watch-and-write-the-clipboard-of-macos-and-linux-through-one-platform-service.md)

Amended by [76. Let the core crates use the shortcut type of global-hotkey for now](0076-let-the-core-crates-use-the-shortcut-type-of-global-hotkey-for-now.md)

Amended by [85. Drop the list of allowed size constants and the ceiling on raw spacing](0085-drop-the-list-of-allowed-size-constants-and-the-ceiling-on-raw-spacing.md)

## Context

Torchsnap's windows were React pages in Tauri WebViews, built by a
multi-page Vite build. An experiment crate rendered the launcher
with GPUI over the host logic in one binary crate.

The rewrite replaces the Tauri app and its React windows with GPUI
windows written in Rust.

`torchsnap-core` was one crate. Every change rebuilt all of it,
including every mutant of a mutation run, and its tests could not run
apart. Its macOS code called `objc2` itself, and `torchsnap-platform`
held a second macOS clipboard, because core must not depend on
`torchsnap-platform`.

`torchsnap-ui` is the crate for Torchsnap's reusable components.
GPUI Kit (Longbridge, formerly `gpui-component`, Apache-2.0) is a
maintained component library for GPUI. Its 0.11.0 depends on the
crates.io snapshots of Zed's GPUI (`gpui-pre`) with an exact version
requirement (`=0.3.14`), which its weekly releases move forward.
Measured against Kit 0.11.0:

- No Kit component replaces one of ours as it is. Kit's components are
  more general and larger: its button module has 2 094 lines of
  production code, ours 197. Using Kit for our look means overriding its
  styling in every component.
- About 3 400 lines of `torchsnap-ui` (text field, select, slider,
  scrollbar, popover, tooltip, modal) could build on Kit's primitives,
  for an estimated saving of 2 000 to 2 500 lines, about 2 % of the
  application's code.
- Kit's dialogs and tooltips need Kit's root view as every window's
  root.
- A trial port to Kit 0.8.1 added 4.9 to 5.4 MB of resident memory to
  the app.

GPUI has a repository of its own, `zed-industries/gpui`, and publishes
all its crates to crates.io under Apache-2.0, since release 0.3.0 of
2026-12-09. The crates pin each other with an exact version (`=0.3.0`).

## Decision

### Crates

The GPUI build of Torchsnap is a Cargo workspace at the repository root.
`gadgets/` is a workspace of its own with its own lockfile.

- `torchsnap-platform`: operating system services, each behind a trait
  with a macOS implementation, a recording fake and an implementation
  that refuses every call. Services that AppKit ties to the main thread
  (windows, hotkeys, the status item, key capture) form a separate
  bundle from the `Send + Sync` ones.
- `torchsnap-ui`: GPUI components and the theme.
- `torchsnap-ui-kit` (in `gadgets/ui-kit`): the layout primitives, the
  `Ui` trait and the components built from them, without GPUI. The ui
  crate, the model crate and every gadget build on it. It depends on no
  other `torchsnap-*` crate.
- `torchsnap-app`: windows, models, ports, the adapters over core, the
  bridge between core's threads and the GPUI foreground, the mascot
  draw, and the binary `torchsnap`.
- `torchsnap-gadget-ui` (in `gadgets/gadget-ui`): the model of gadget UI
  that core, the app and the gadget SDK share, which every gadget builds
  for `wasm32-wasip2`. It may depend on `torchsnap-ui-kit` and
  `torchsnap-link` and on no other `torchsnap-*` crate.
- `torchsnap-link` (in `gadgets/link`): the rule a link target must pass
  before the host shows or opens it, which `torchsnap-markdown` and
  `torchsnap-gadget-ui` both apply. It depends on no other
  `torchsnap-*` crate.
- `torchsnap-gadget-ui-host` (in `gadgets/gadget-ui-host`): the host's
  side of gadget UI. It reads what `torchsnap-gadget-ui` writes and
  depends on no other `torchsnap-*` crate except `torchsnap-gadget-ui`
  and `torchsnap-ui-kit`.
- `torchsnap-gadget-sql` (in `gadgets/gadget-sql`): the SQL rules of a
  gadget's connection, which the SDK's fake takes as well. It may depend
  on `torchsnap-gadget-ui` for its limits and on `torchsnap-ui-kit`, and
  on no other `torchsnap-*` crate.
- `torchsnap-gadget-manifest` (in `gadgets/gadget-manifest`): the rules of
  a gadget's manifest, which the SDK's test harness takes as well. It
  depends on no other `torchsnap-*` crate.
- `cargo-torchsnap` (in `tools/cargo-torchsnap`): the author tool. It
  checks a gadget's manifest with the host's own rules, so it may depend
  on `torchsnap-gadget-manifest` and on no other `torchsnap-*` crate.
- `torchsnap-markdown`: the Markdown parser that core and the ui crate
  both use, host-only and without GPUI. It may depend on
  `torchsnap-link` and on no other `torchsnap-*` crate.
- The app imports every crate of the host logic by its own name, and no
  facade crate re-exports them. The gadget loader is in
  `torchsnap-gadget-host`, the mascot draw in `torchsnap-app`.

The host logic is split into crates named `torchsnap-<module>`, each
with a `README.md` in its directory:

| Crate | Holds |
|---|---|
| `torchsnap-base` | error chains, best-effort helpers, panic marks, path resolution, unicode helpers, the app directories, bounded file reads, the runtime handle; `console`: the console and log file records, the `record!` macro, the collector; `settings`: the settings store, the typed keys, the change notifier, the console start |
| `torchsnap-storage` | sharded file storage, SQLite storage and the guarded database of a gadget |
| `torchsnap-gadget-services` | `host_api`: the contract between the host and its gadgets (commands, views, host services, the `Gadget` trait, frecency, status notes); `images`: the image decode pool, the icon cache, the application icons; `network`: the guarded HTTP client and the website metadata service; `gadget_source`: where a gadget's files come from, path safety, the argument rules of commands; `caps`: the capabilities a gadget can be granted |
| `torchsnap-gadget-runtime` | the WASM gadget runtime with its fixtures |
| `torchsnap-builtin-gadgets` | the gadgets compiled into the app and the platform traits they take |
| `torchsnap-gadget-host` | registration, lifecycle, settings dispatch, shortcuts, search routing and actions of all gadgets, and the gadget loader, which registers the built-in gadgets and loads the WASM gadgets |
| `torchsnap-updates` | the updater and the welcome state |
| `torchsnap-control` | the control server |
| `torchsnap-install` | gadget installation |
| `torchsnap-helper-compile` | the compile helper: the helper kind that compiles gadget components in a process of its own, the wasmtime configuration the app and the helper share, and the `torchsnap-helper-compile` binary |
| `torchsnap-test-support` | helpers shared by the tests of the crates |

The architecture test has no rules between the modules of one crate.

### Layering and bans

Each crate of the family may depend on the `torchsnap-*` crates of its
row in `CORE_FAMILY_LAYERS`
(`crates/torchsnap-architecture/tests/architecture/dependencies.rs`) and
on no other. The order from the bottom is `base`, then `storage`, then
`gadget-services`, then `gadget-runtime` and `builtin-gadgets`, and last
`gadget-host`.
`updates`, `control` and `install` are leaves that no crate of the
family depends on. `test-support` depends on no other `torchsnap-*`
crate and only dev-dependencies name it.
`helper-compile` sits on `base`, and `gadget-runtime` depends on it for
the engine configuration it shares with the helper. Every helper crate
(`torchsnap-helper-*`, ADR 63) needs a row of its own and may reach only
the crates of its row and what those depend on, and no GPUI crate.

Allowed dependencies of the other crates:

| Crate | Must not depend on, transitively | Must not depend on, directly |
|---|---|---|
| every crate of the core family | `gpui*`, `tauri*`, `torchsnap-platform`, `torchsnap-ui`, `torchsnap-app` | `objc2*`, except `torchsnap-gadget-runtime`, `torchsnap-builtin-gadgets` and `torchsnap-gadget-host` |
| `torchsnap-platform` | `gpui*`, `tauri*`, `torchsnap-gadget-host`, `torchsnap-ui`, `torchsnap-app` | |
| `torchsnap-ui` | `tauri*`, every `torchsnap-*` crate except `torchsnap-link`, `torchsnap-markdown` and `torchsnap-ui-kit` | `objc2*` |
| `torchsnap-app` | `tauri*` | `objc2*` |
| `torchsnap-gadget-ui` | `gpui*`, `tauri*`, every `torchsnap-*` crate except `torchsnap-link` and `torchsnap-ui-kit` | |
| `torchsnap-ui-kit` | `gpui*`, `tauri*`, `torchsnap-*` | |
| `torchsnap-link` | `gpui*`, `tauri*`, `torchsnap-*` | |
| `torchsnap-gadget-ui-host` | `gpui*`, `tauri*`, every `torchsnap-*` crate except `torchsnap-gadget-ui`, `torchsnap-link` and `torchsnap-ui-kit` | |
| `torchsnap-gadget-sql` | `gpui*`, `tauri*`, every `torchsnap-*` crate except `torchsnap-gadget-ui`, `torchsnap-link` and `torchsnap-ui-kit` | |
| `torchsnap-gadget-manifest` | `gpui*`, `tauri*`, `torchsnap-*` | |
| `cargo-torchsnap` | `gpui*`, `tauri*`, every `torchsnap-*` crate except `torchsnap-gadget-manifest` | |
| `torchsnap-markdown` | `gpui*`, `tauri*`, every `torchsnap-*` crate except `torchsnap-link` | |
| `torchsnap-test-support`, `torchsnap-architecture` | `gpui*`, `tauri*`, `torchsnap-*` | |

`gpui` itself depends on `objc2`, so `objc2` is banned only as a direct
dependency. `torchsnap-ui` depends on `torchsnap-markdown` and
`torchsnap-ui-kit`, and through the Markdown crate on `torchsnap-link`,
and on no other `torchsnap-*` crate. For `torchsnap-ui`,
`torchsnap-markdown`, `torchsnap-gadget-ui`, `torchsnap-gadget-ui-host`,
`torchsnap-gadget-sql` and `cargo-torchsnap` the test bans
`torchsnap-*` except the crates of the crate's allowed list (`UI_MAY_USE`,
`MARKDOWN_MAY_USE`, `MODEL_MAY_USE`, `UI_HOST_MAY_USE`,
`SQL_RULES_MAY_USE`, `GADGET_TOOL_MAY_USE`), so a new crate is banned for
them until a list names it. A name in a list that is not a crate of the
workspace fails the test.

Platform services reach core through traits. `torchsnap-platform` stays
free of the crates of the family. The traits that gadgets and the icon
cache need from the system (`ClipboardOrigin`, `SystemActions`,
`AppDiscovery`, `SettingsDiscovery`, `AppLookup`) are defined next to
their users, and `torchsnap-app` implements them over the services of
`torchsnap-platform` (`ApplicationLookup`, `Clipboard`, `Icons`, the
discoveries, the system action services) and hands them to
`register_builtin_gadgets`.
The icon of an application comes from `Icons::file_icon_png`, which
draws the representation AppKit picks for 256 points.

A seam that other crates' tests need is a `test-support` feature of the
crate that owns the code. Only dev-dependencies enable it, which the
manifest rule of the architecture test and the recipe
`lint-workspace-test-features` check. Helpers that need no type of
another crate of the family live in `torchsnap-test-support`.

### Rules inside `torchsnap-app`

A window module under `windows/` imports no other window, no adapter and
nothing of the bridge; `shared/` imports no window. Only `adapters/`
names core handle types such as `GadgetHost` or the settings store,
except in a model over a core handle that needs no fake, which carries
an `#[expect]` with its reason. Only the window registry calls GPUI's
`remove_window`.

### Checks

`crates/torchsnap-architecture/tests/architecture/` checks the
dependency table over `cargo metadata` and the module rules over the
source parsed with `syn`. Each of `torchsnap-ui`, `torchsnap-app` and
`torchsnap-platform` has a `clippy.toml` with `disallowed-methods`
(blocking process, sleep and channel calls, GPUI's
`Window::remove_window` and `UserActivation::from_user_input`),
`disallowed-macros` (`println!`, `eprintln!`, `dbg!`) and, in the app
crate, `disallowed-types` for the core handle types; every exception is
an `#[expect]` with a reason. `unwrap_used` is denied. `just
lint-workspace` also fails on colour literals outside
`crates/torchsnap-ui/src/theme/`.

The GPUI crates come from their crates.io releases, all at one version,
listed once in `[workspace.dependencies]` of the root `Cargo.toml`. A
fix that only GPUI's `main` branch has goes in through
`[patch.crates-io]` for all GPUI crates together. GPUI is not patched or
forked to open windows synchronously (ADR 2). Only `torchsnap-app`'s
version is Torchsnap's version.

### The ui crate

`torchsnap-ui` is hardened in place for Torchsnap's own sake. Seams that
only another project needs (icon and font injection, per-platform
keymaps, a rename, the gallery behind a feature) are added when a second
consumer exists, since moving the crate later is a path move.

Torchsnap does not depend on GPUI Kit. Its components stay in
`torchsnap-ui`. Where a Kit component solves a problem Torchsnap also
has, its pattern may be copied in under the terms of Kit's Apache-2.0
licence and adapted to Torchsnap's components.

- Keys have one vocabulary in `torchsnap_ui::keys`. A key is named by the
  accelerator (W3C code) name the platform's key capture produces. Caps,
  spoken names, accelerator strings and GPUI keystrokes derive from that
  name, the keystroke through an explicit table because GPUI names
  punctuation by its character. The launcher draws `ShortcutKeys`.
  Punctuation keys show their character on a cap, so the settings
  recorder shows `,` instead of `Comma`.
- `Theme::install(ThemeSet, cx)` replaces the colours of both
  appearances. `ThemeSet` holds colours only; metrics and fonts stay the
  standard ones. Colours that only the app uses (the console's log levels
  and gadget dots) live in the app's `tokens.rs`, which the colour scan
  exempts. The ui crate's card tokens are generic `elevation_*` tokens.
  The ui crate's own components read the installed colours through
  `theme::palette`.
- Generic parts live in ui with gallery stories and references: `Card`,
  `highlight_ranges`, a filled `Tag`, `RowNote`, `ErrorDetails`,
  `selectable`, and image decoding with a bounded `ImageCache`
  (`torchsnap_ui::image`, on `gpui::ImageFormat`). The launcher keeps its
  domain wiring, and the ports keep their own icon types.
- `ShortcutRecorder` takes a `RecorderText` for every string it shows or
  speaks. The key names of a spoken combination stay English in
  `torchsnap_ui::keys`.
- The launcher's notice stays its own component: `Banner` is a rounded,
  tinted box that wraps its message, and the notice is a flat bar of one
  truncated line with two buttons, so reusing `Banner` changes the
  launcher's look.

The architecture test guards the boundary. The ui crate names none of
the words Torchsnap, gadget, launcher, React and Tailwind outside its
gallery, test support, theme, `lib.rs`, `assets.rs`, `released.rs` and
test modules. `src/shared` of the app names `crate::ports` or
`crate::models` only in listed files, each with a reason, and the list
may only shrink. `src/ports` names neither `torchsnap_ui` nor `gpui`. The
app's windows and shared components hold no raw
`text_size(px(<number>))`, and the ui components hold none either. Neither
holds a raw `rounded(px(<number>))`. `torchsnap-ui` and `torchsnap-app` keep
no constant named for a radius, a height or a size that holds a number,
except the listed ones, each with a reason. Their `px(<number>)` gaps,
paddings and margins have a ceiling, `MAX_RAW_SPACING_SITES`, that may only
go down.

## Consequences

- The multi-page Vite build ends with the React windows. The GPUI build has no
  web build.
- Every library of the root workspace is built with the default crate type
  (`lib`, an rlib) only. The app links the libraries statically into one
  binary, so a `cdylib` or a `staticlib` would only add build time.
  `tools/tests/test_host_crate_types.py` checks it.
- Tailwind and its CSS tokens end with the React windows. The theme is light
  or dark by the window's appearance, there is no theme setting, and the
  colours live in `torchsnap-ui/src/theme/`.
- ADR 3: the TypeScript settings layer and its cross-window events end
  with the React windows; the Rust settings store stays.
- ADR 8: search results reach the GPUI launcher through the
  `LauncherPort`'s result sink instead of a Tauri channel.
- ADR 32: the control channel's launcher state comes from the GPUI
  launcher window instead of the React frontend; the protocol stays.
- `Cargo.lock` holds no git source; wgpu and naga come as 31.0.1 from
  crates.io.
- GPUI's version follows GPUI's own releases as the root `Cargo.toml`
  sets it, not the release cadence of a component library. Kit features Torchsnap lacks, such as selectable
  rendered text, are built when needed or not at all.
- The repository-root `target/` is the root workspace's build directory
  and also holds the bundled-gadget staging directory.
- The dependency check resolves the graph for `aarch64-apple-darwin`,
  the one shipped target. A crate that only another platform pulls in
  is not checked until that target is added to `SHIPPED_TARGETS` in the
  architecture test.
- An edit in the gadget runtime rebuilds `torchsnap-gadget-runtime`,
  `torchsnap-gadget-host` and the app. The tests of
  each crate run alone with `cargo test -p <crate>`.
- Several items are `pub` instead of `pub(crate)` where another crate of
  the family uses them.
- One place changes a key name, glyph or spoken name, and the launcher
  hint strip, the console strip and the recorder agree.
- Boundary drift shows up as a failing test instead of in review.
  Allowlists and the size ceiling record today's exceptions.
