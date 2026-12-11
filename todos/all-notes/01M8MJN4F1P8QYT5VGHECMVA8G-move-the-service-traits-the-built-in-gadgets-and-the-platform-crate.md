---
title: "Move the service traits the built-in gadgets and the platform crate share into a small trait crate"
kind: refactor
component: platform
status: blocked
origin: review
tags: [gpui-rewrite, review-2026-11-29, simplification, api-design]
---
# Move the service traits the built-in gadgets and the platform crate share into a small trait crate

The operating system services the built-in gadgets need are declared twice: once as traits of `torchsnap-platform` and once as traits next to the gadgets, with twin data structs. `torchsnap-app` holds adapters that convert one into the other. Five trait pairs, two struct pairs, about 260 lines of adapters and about 400 lines of adapter tests exist only because the core family may not name `torchsnap-platform`. Jakob decided on 2026-11-30 to keep that rule and remove the twins by a third crate: a small crate that holds the traits and plain structs, which `torchsnap-platform` implements and the built-in gadgets and the icon cache name.

## Finding

The pairs (first the gadget side, then the platform side in `crates/torchsnap-platform/src/lib.rs`), counted 2026-11-29:

- `InstalledApps` with `DiscoveredApp` (`crates/torchsnap-builtin-gadgets/src/platform/installed_apps.rs`, before 2026-12-11 `AppDiscovery` in `app_discovery.rs:31-93`) and `AppDiscovery` with `DiscoveredApp` (`lib.rs:325-335`). The gadget's struct has two more fields, `id` (the path as a string) and `icon_path`.
- `SettingsDiscovery` with `SettingsPane` (`platform/settings_discovery.rs:30-78`) and `SystemSettings` with `SettingsPane` (`lib.rs:337-353`, named `SettingsDiscovery` before 2026-12-11).
- `ClipboardPlatform` (`platform/clipboard.rs:23-41`) and `Clipboard` (`lib.rs:158`).
- `ScriptRunner` (`platform/scripts.rs:9`) and `Scripts` (`lib.rs:176`).
- `AppLookup` (`crates/torchsnap-gadget-services/src/images/icons/app_icon.rs`) and `ApplicationLookup` plus `Icons` (`lib.rs:167`, `lib.rs:355`).

The adapters: `crates/torchsnap-app/src/adapters/discovery.rs` (137 lines: `PlatformApps`, `PlatformPanes`) and `adapters/system.rs` (121 lines: `PasteboardMarks`, `PlatformAppLookup`, `PlatformScripts`), with `discovery_tests.rs` (213 lines) and `system_tests.rs` (189 lines). `PlatformApps` keeps a `Mutex<HashMap<String, PathBuf>>` of app paths only because the gadget launches an app by its id and the platform's `AppLauncher` takes the path. `crates/torchsnap-gadget-host/examples/headless.rs` implements the four gadget traits a third time as `NoDesktop`.

The rule behind it is ADR 33: `CORE_FAMILY_BANS` in `crates/torchsnap-architecture/tests/architecture/dependencies.rs:112-118` lists `torchsnap-platform`, and the ADR says the traits that gadgets and the icon cache need from the system are defined next to their users and `torchsnap-app` implements them over the services of `torchsnap-platform`. The two sides also differ in method names and fields, so the merge is a small redesign and not a rename.

## Proposal

A new crate without operating system dependencies and without `torchsnap-*` dependencies beyond what the data structs need. It holds the five traits and the plain structs they pass (one `DiscoveredApp`, one `SettingsPane`, and so on). `torchsnap-platform` depends on it and implements the traits over the OS, its `Fake` and `Unsupported` services included; `torchsnap-builtin-gadgets` and the `images` module of `torchsnap-gadget-services` depend on it and take the traits directly. The core family still never links `torchsnap-platform`, so the rule of ADR 33 stays and only its list of crates grows by one.

- Delete `crates/torchsnap-builtin-gadgets/src/platform/`, `AppLookup` and the adapters `discovery.rs` and `system.rs` with their tests. What the adapters do beyond forwarding moves to the one user: the icon decode (`file_icon`) into the gadgets or the icon cache, the pasteboard type names (`CONCEALED_TYPE`, `SELF_WRITE_TYPE`) into the clipboard gadget, the `id` and `icon_path` fields into a gadget-side struct that wraps the shared `DiscoveredApp`.
- The gadget tests that use local fakes (5 test implementations of `ClipboardPlatform`, 7 of `InstalledApps`, 5 of `SettingsDiscovery`) move onto the platform's `Fake` or onto one fake in the trait crate.
- Keep the long doc comment on `InstalledApps::discover` about embedded bundles and empty Spotlight answers, as the contract.
- Name the crate and the traits it holds in a new ADR that amends ADR 33, and add the crate to `torchsnap-architecture`'s rules and to `docs/development.md` where it lists crates.

## Done when

- Each service exists once as a trait; no adapter converts between twin traits or structs; `headless.rs` passes the platform's `Unsupported` services instead of `NoDesktop`.
- The architecture tests state the allowed edges of the new crate, and `just fullcycle` passes on both machines (the macOS adapters are code under `cfg(target_os = "macos")`, to be built on the Mac).

## Open questions

- Which traits of `torchsnap-platform` belong in the small crate: only the five pairs above, or every service trait? Only what the gadgets and the icon cache name is the smaller cut.
- The crate restructure (decided 2026-12-09) keeps `torchsnap-builtin-gadgets` until the WASM move; this crate is the one new crate and is decided here.

## Decisions

- Jakob, asqr round 95, 2026-11-30: a small trait crate that both sides use, instead of letting the built-in gadgets depend on `torchsnap-platform`.
- Jakob, asqr round 100, 2026-12-01: wait for the investigation into turning the native gadgets into WASM gadgets; if they move, these traits go with them and the crate is not needed. Build it only for the gadgets that stay native.

## Relations

- Depends on: [Work out what each native gadget needs to become a WASM gadget](01M8PK5RVBMFC425XYDTZQZ6ZV-work-out-what-each-native-gadget-needs-to-become-a-wasm-gadget.md)

Found by Fable in the review of 2026-11-29 (simplification).
