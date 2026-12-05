# 133. Split torchsnap-core into crates with a fixed layering

Date: 2026-11-25

## Status

Accepted

Amends [73. Build the UI in GPUI and split the host into four crates without Tauri](0073-build-the-ui-in-gpui-and-split-the-host-into-four-crates-without-tauri.md)

## Context

`torchsnap-core` was one crate. Every change rebuilt all of it, including
every mutant of a mutation run, and its tests could not run apart. Its
macOS code called `objc2` itself, and `torchsnap-platform` held a second
macOS clipboard, because ADR 73 forbids core to depend on
`torchsnap-platform`.

## Decision

`torchsnap-core` is split into the crates below. Each is named
`torchsnap-<module>` and has a `README.md` in its directory.

| Crate | Holds |
|---|---|
| `torchsnap-base` | error chains, best-effort helpers, panic marks, path resolution, unicode helpers, the app directories, bounded file reads, the runtime handle |
| `torchsnap-console` | the console and log file records, the `record!` macro, the collector |
| `torchsnap-storage` | sharded file storage, SQLite storage and the guarded database of a gadget |
| `torchsnap-settings` | the settings store, the typed keys, the change notifier, the console start |
| `torchsnap-host-api` | the contract between the host and its gadgets: commands, views, host services, the `Gadget` trait, frecency, status notes |
| `torchsnap-images` | the image decode pool, the icon cache, the application icons |
| `torchsnap-network` | the guarded HTTP client and the website metadata service |
| `torchsnap-gadget-source` | where a gadget's files come from, path safety, the argument rules of commands |
| `torchsnap-caps` | the capabilities a gadget can be granted |
| `torchsnap-gadget-runtime` | the WASM gadget runtime (the former `wasm` module) with its fixtures |
| `torchsnap-builtin-gadgets` | the gadgets compiled into the app and the platform traits they take |
| `torchsnap-gadget-host` | registration, lifecycle, settings dispatch, shortcuts, search routing and actions of all gadgets |
| `torchsnap-updates` | the updater and the welcome state |
| `torchsnap-control` | the control server |
| `torchsnap-install` | gadget installation |
| `torchsnap-test-support` | helpers shared by the tests of the crates |

`torchsnap-core` stays as the facade and the composition root. It keeps
`gadget_loader` and `mascot`, and re-exports the modules of the other
crates under their former paths. The app imports `torchsnap-updates`,
`torchsnap-control` and `torchsnap-install` directly.

**Layering.** Each crate may depend on the `torchsnap-*` crates of its row
in `CORE_FAMILY_LAYERS` (`crates/torchsnap-app/tests/architecture/dependencies.rs`)
and on no other. The order from the bottom is `base`, then `console`,
`storage` and `gadget-source`, then `settings`, `host-api`, then `images`
then `network`, then `caps`, then `gadget-runtime` and
`builtin-gadgets`, then `gadget-host` and last `torchsnap-core`. `updates`, `control` and `install`
are leaves that no crate of the family depends on. `test-support`
depends on no other `torchsnap-*` crate and only dev-dependencies name
it.

**The ban table of ADR 73 applies to every crate of the family.** None
may depend transitively on `gpui*`, `tauri*`, `torchsnap-platform`,
`torchsnap-ui` or `torchsnap-app`, and none may depend directly on
`objc2*`.

**Platform services reach core through traits.** `torchsnap-platform`
stays free of the crates of the family. The traits that gadgets and the
icon cache need from the system (`ClipboardPlatform`, `ScriptRunner`,
`AppDiscovery`, `SettingsDiscovery`, `AppLookup`) are defined next to
their users, and `torchsnap-app` implements them over the services of
`torchsnap-platform` (`ApplicationLookup`, `Scripts`, `Clipboard`,
`Icons`, the discoveries) and hands them to `register_builtin_gadgets`.
The macOS code that core held is replaced by these services. The icon
of an application comes from `Icons::file_icon_png`, which draws the
representation AppKit picks for 256 points, in place of the natural size
of the `NSImage` that core converted from a `CGImage`.

**Test seams.** A seam that other crates' tests need is a `test-support`
feature of the crate that owns the code. Only dev-dependencies enable
it, which the manifest rule of the architecture test and the recipe
`lint-workspace-test-features` check. Helpers that need no type of
another crate of the family live in `torchsnap-test-support`.

## Consequences

An edit in the gadget runtime rebuilds `torchsnap-gadget-runtime`,
`torchsnap-gadget-host`, `torchsnap-core` and the app. The tests of each
crate run alone with `cargo test -p <crate>`.

Several items that were `pub(crate)` are `pub` where another crate of the
family uses them.

`torchsnap-core` and `torchsnap-builtin-gadgets` have no direct `objc2*`
dependency.
