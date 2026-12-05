# 73. Build the UI in GPUI and split the host into four crates without Tauri

Date: 2026-11-15

## Status

Accepted

Amended by [98. Harden the ui crate in place and guard its boundary](0098-harden-the-ui-crate-in-place-and-guard-its-boundary.md)

Amended by [133. Split torchsnap-core into crates with a fixed layering](0133-split-torchsnap-core-into-crates-with-a-fixed-layering.md)

Supersedes [4. Use multi-page Vite build for launcher and settings](0004-use-multi-page-vite-build-for-launcher-and-settings.md)

Supersedes [70. Build the host library as rlib only](0070-build-the-host-library-as-rlib-only.md)

Amends [6. Use cross-window settings store with event-based sync](0006-use-cross-window-settings-store-with-event-based-sync.md)

Amends [11. Use Tauri channels for streaming search results from catalog and query plugins](0011-use-tauri-channels-for-streaming-search-results-from-catalog-and-query-plugins.md)

Amends [69. Ask the launcher frontend for its state through the control channel](0069-ask-the-launcher-frontend-for-its-state-through-the-control-channel.md)

Supersedes [5. Use Tailwind CSS v4 with CSS-based configuration](0005-use-tailwind-css-v4-with-css-based-configuration.md)

## Context

Torchsnap's windows are React pages in Tauri WebViews, built by a
multi-page Vite build (ADR 4). `torchsnap-core` holds the host logic
without a UI toolkit. An experiment crate rendered the launcher with
GPUI over `torchsnap-core` in one binary crate.

The rewrite replaces the Tauri app and its React windows with GPUI
windows written in Rust. Its packages are built by several agents at
once, each in its own part of the tree.

## Decision

The GPUI build of Torchsnap consists of four crates in a Cargo workspace
at the repository root:

- `torchsnap-core`: host logic, without a UI toolkit.
- `torchsnap-platform`: operating system services, each behind a trait
  with a macOS implementation, a recording fake and an implementation
  that refuses every call. Services that AppKit ties to the main thread
  (windows, hotkeys, the status item, key capture) form a separate
  bundle from the `Send + Sync` ones.
- `torchsnap-ui`: GPUI components and the theme.
- `torchsnap-app`: windows, models, ports, the adapters over core, the
  bridge between core's threads and the GPUI foreground, and the binary
  `torchsnap`.
- `torchsnap-gadget-ui` (in `gadgets/gadget-ui`): the model of gadget UI
  that core, the app and the gadget SDK share, which every gadget builds
  for `wasm32-wasip2`.
- `torchsnap-markdown`: the Markdown parser that core and the ui crate
  both use, host-only and without GPUI.

Allowed dependencies:

| Crate | Must not depend on, transitively | Must not depend on, directly |
|---|---|---|
| `torchsnap-core` | `gpui*`, `tauri*`, `torchsnap-platform`, `torchsnap-ui`, `torchsnap-app` | |
| `torchsnap-platform` | `gpui*`, `tauri*`, `torchsnap-core`, `torchsnap-ui`, `torchsnap-app` | |
| `torchsnap-ui` | `tauri*`, `torchsnap-core`, `torchsnap-platform`, `torchsnap-app`, `torchsnap-gadget-ui`, `torchsnap-sign-update` | `objc2*` |
| `torchsnap-app` | `tauri*` | `objc2*` |
| `torchsnap-gadget-ui` | `gpui*`, `tauri*`, `torchsnap-*` | |
| `torchsnap-markdown` | `gpui*`, `tauri*`, `torchsnap-*` | |

`gpui` itself depends on `objc2`, so `objc2` is banned only as a direct
dependency. Of the `torchsnap-*` crates, `torchsnap-ui` may depend on
`torchsnap-markdown` only. Every other `torchsnap-*` crate of the
workspace is one of its bans by name, and a crate in neither list fails
the test.

Inside `torchsnap-app`, a window module under `windows/` imports no
other window, no adapter and nothing of the bridge; `shared/` imports
no window. Only `adapters/` names core handle types such as
`GadgetHost` or the settings store, except in a model over a core handle
that needs no fake, which carries an `#[expect]` with its reason. Only the window registry calls
GPUI's `remove_window`.

`crates/torchsnap-app/tests/architecture/` checks the dependency table
over `cargo metadata` and the module rules over the source parsed with
`syn`. Each
GPUI crate has a `clippy.toml` with `disallowed-methods` (blocking
process, sleep and channel calls, GPUI's `Window::remove_window` and
`UserActivation::from_user_input`), `disallowed-macros` (`println!`,
`eprintln!`, `dbg!`) and, in the app crate, `disallowed-types` for the
core handle types; every exception is an `#[expect]` with a reason.
`unwrap_used` is denied. `just lint-workspace` also fails on colour
literals outside `crates/torchsnap-ui/src/theme/`.

`src-tauri` stays a workspace of its own with its own lockfile and
depends on `torchsnap-core` by path until it is removed. Until then
core inherits nothing from the root workspace. The GPUI revision is
pinned once, in the root `Cargo.toml`. Only `torchsnap-app`'s version
is Torchsnap's version.

## Consequences

- ADR 4: the multi-page Vite build ends with the React windows; the GPUI
  build has no web build.
- ADR 70: the crate it constrains, the Tauri host library, ends with
  `src-tauri`. Every library of the root workspace is a plain Rust
  library; `tools/tests/test_host_crate_types.py` checks both.
- ADR 5: Tailwind and its CSS tokens end with the React windows. The
  theme is light or dark by the window's appearance, there is no theme
  setting, and the colours live in `torchsnap-ui/src/theme/`.
- ADR 6: the TypeScript settings layer and its cross-window events end
  with the React windows; the Rust settings store stays.
- ADR 11: search results reach the GPUI launcher through the
  `LauncherPort`'s result sink instead of a Tauri channel.
- ADR 69: the control channel's launcher state comes from the GPUI
  launcher window instead of the React frontend; the protocol stays.
- `just fullcycle` runs the root workspace's gates
  (`just/rewrite.just`) next to the Tauri, gadget and frontend gates;
  the `src-tauri` recipes cover only the Tauri host.
- The repository-root `target/` is the root workspace's build directory
  and also holds the bundled-gadget staging directory.
- The dependency check resolves the graph for `aarch64-apple-darwin`,
  the one shipped target. A crate that only another platform pulls in
  is not checked until that target is added to `SHIPPED_TARGETS` in the
  architecture test.
