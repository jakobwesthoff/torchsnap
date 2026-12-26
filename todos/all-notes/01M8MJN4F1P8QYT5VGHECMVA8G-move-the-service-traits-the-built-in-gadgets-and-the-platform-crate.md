---
title: "Move the service traits the built-in gadgets and the platform crate share into a small trait crate"
kind: refactor
component: platform
status: blocked
origin: review
tags: [gpui-rewrite, review-2026-11-29, simplification, api-design]
---
# Move the service traits the built-in gadgets and the platform crate share into a small trait crate

The operating system services the built-in gadgets need are declared twice: once as traits of `torchsnap-platform` and once as traits next to the gadgets, with twin data structs. `torchsnap-app` holds adapters that convert one into the other. The trait pairs, the twin structs, the adapters and the adapter tests exist only because the core family may not name `torchsnap-platform`. Jakob decided on 2026-11-30 to keep that rule and remove the twins by a third crate: a small crate that holds the traits and plain structs, which `torchsnap-platform` implements and the built-in gadgets and the icon cache name.

## Finding

The pairs as of 2026-12-22 (first the consumer's port, then the platform side in `crates/torchsnap-platform/src/lib.rs`):

- `InstalledApps` with `DiscoveredApp` (`crates/torchsnap-builtin-gadgets/src/ports/installed_apps.rs`) and `AppDiscovery` with `DiscoveredApp`. The gadget's struct has two more fields, `id` (the path as a string) and `icon_path`.
- `SettingsDiscovery` with `SettingsPane` (`ports/settings_discovery.rs`) and `SystemSettings` with `SettingsPane`.
- `SystemClipboard` (`ports/clipboard.rs`, two methods) and `Clipboard`. Their data types are twins too: core has its own `ClipContent`, `ClipboardChange`, `ContentOrigin`, `WriteMarks` and `WatchHandle` (`crates/torchsnap-gadget-services/src/host_api/clipboard.rs`), as the core family bans `torchsnap-clipboard`. Jakob confirmed the own types on 2026-12-22.
- `SystemActions` with `SystemAction` (`ports/system_actions.rs`) and the five services `UserSession`, `DarkMode`, `Trash`, `ScreenSaver` and `DiscDrive`, with `Features` saying which exist.
- `AppLookup` (`crates/torchsnap-gadget-services/src/images/icons/app_icon.rs`) and `ApplicationLookup` plus `Icons`.
- `ProvenanceSource` with `Provenance` (`crates/torchsnap-install/src/provenance.rs`) and `Downloads` with `DownloadOrigin`. `torchsnap-install` is a core crate too.
- `BundleSwap` with `SignaturePolicy` (`crates/torchsnap-updates/src/backend.rs`) and `BundleInstaller` with `SignaturePolicy` (`crates/torchsnap-platform/src/lib.rs`): the same nine methods with the same arguments (`locate`, `staging_root`, `volume_is_read_only`, `volume_is_disk_image`, `verify_staged`, `bundle_is_writable`, `volume_can_swap`, `install`, `relaunch`). Only the error type differs. The adapter `PlatformBundleSwap` (`crates/torchsnap-app/src/adapters/bundle_swap.rs`, 134 lines) says so itself ("The two traits have the same operations") and does one real thing: it maps a platform failure onto the update engine's `SwapError` and `LocationProblem`. That mapping has to stay somewhere when the traits merge. `torchsnap-updates` is a crate of the core family too, so the pair exists for the same rule as the others. Unlike the gadget pairs, this one stays when the native gadgets become WASM gadgets.
- `OpenLimit`: `torchsnap_gadget_services::host_api::host::OpenLimit` and `torchsnap_platform::OpenLimit` are the same two fields (`deadline`, `cancel`), converted by `platform_limit` in `crates/torchsnap-app/src/adapters/host_services.rs`. `torchsnap-platform` depends on no `torchsnap-*` crate except `torchsnap-clipboard`, so the struct cannot simply move to `torchsnap-base` today; it belongs in the trait crate.

The adapters: `crates/torchsnap-app/src/adapters/discovery.rs` (`PlatformApps`, `PlatformPanes`), `adapters/clipboard.rs` (`PlatformClipboard` and the type conversions), `adapters/system.rs` (`PlatformAppLookup`, `PlatformSystemActions`) and `PlatformProvenance` in `adapters/install.rs`, each with tests. `PlatformApps` keeps a `Mutex<HashMap<String, PathBuf>>` of app paths only because the gadget launches an app by its id and the platform's `AppLauncher` takes the path. `crates/torchsnap-gadget-host/examples/headless.rs` implements the gadget traits a third time as `NoDesktop`.

Jakob decided on 2026-12-12 to keep adding pairs this way (port, platform trait, adapter) until this todo is unblocked, so the trait crate merges all of them in one step.

The rule behind it is ADR 33: `CORE_FAMILY_BANS` in `crates/torchsnap-architecture/tests/architecture/dependencies.rs:112-118` lists `torchsnap-platform`, and the ADR says the traits that gadgets and the icon cache need from the system are defined next to their users and `torchsnap-app` implements them over the services of `torchsnap-platform`. The two sides also differ in method names and fields, so the merge is a small redesign and not a rename.

## Proposal

A new crate without operating system dependencies and without `torchsnap-*` dependencies beyond what the data structs need. It holds the traits and the plain structs they pass (one `DiscoveredApp`, one `SettingsPane`, and so on). `torchsnap-platform` depends on it and implements the traits over the OS, its `Fake` and `Unsupported` services included; `torchsnap-builtin-gadgets` and the `images` module of `torchsnap-gadget-services` depend on it and take the traits directly. The core family still never links `torchsnap-platform`, so the rule of ADR 33 stays and only its list of crates grows by one.

- Delete `crates/torchsnap-builtin-gadgets/src/ports/`, `AppLookup`, `ProvenanceSource` and the adapters with their tests. What the adapters do beyond forwarding moves to the one user: the icon decode (`file_icon`) into the gadgets or the icon cache, the mapping of the five system services onto actions into the system commands gadget, the `id` and `icon_path` fields into a gadget-side struct that wraps the shared `DiscoveredApp`.
- The gadget tests that use local fakes (of `SystemClipboard`, `InstalledApps`, `SettingsDiscovery` and `SystemActions`) move onto the platform's `Fake` or onto one fake in the trait crate.
- Keep the long doc comment on `InstalledApps::discover` about embedded bundles and empty Spotlight answers, as the contract.
- Name the crate and the traits it holds in a new ADR that amends ADR 33, and add the crate to `torchsnap-architecture`'s rules and to `docs/development.md` where it lists crates.

## Done when

- Each service exists once as a trait; no adapter converts between twin traits or structs; `headless.rs` passes the platform's `Unsupported` services instead of `NoDesktop`.
- The architecture tests state the allowed edges of the new crate, and `just fullcycle` passes on both machines (the macOS adapters are code under `cfg(target_os = "macos")`, to be built on the Mac).

## Open questions

- Which traits of `torchsnap-platform` belong in the small crate: only the pairs above, or every service trait? Only what the gadgets and the icon cache name is the smaller cut.
- The crate restructure (decided 2026-12-09) keeps `torchsnap-builtin-gadgets` until the WASM move; this crate is the one new crate and is decided here.
- The bundle pair, `OpenLimit`, `AppLookup` and `ProvenanceSource` are not used by a built-in gadget and do not go away if the native gadgets become WASM gadgets (found in the cleanup review of 2026-12-26). Does the trait crate get built for these alone, or do they stay twins? The decision of 2026-12-01 to wait covers only the gadgets' traits.

## Decisions

- Jakob, asqr round 95, 2026-11-30: a small trait crate that both sides use, instead of letting the built-in gadgets depend on `torchsnap-platform`.
- Jakob, asqr round 100, 2026-12-01: wait for the investigation into turning the native gadgets into WASM gadgets; if they move, these traits go with them and the crate is not needed. Build it only for the gadgets that stay native.

## Relations

- Depends on: [Work out what each native gadget needs to become a WASM gadget](01M8PK5RVBMFC425XYDTZQZ6ZV-work-out-what-each-native-gadget-needs-to-become-a-wasm-gadget.md)

Found by Fable in the review of 2026-11-29 (simplification).
