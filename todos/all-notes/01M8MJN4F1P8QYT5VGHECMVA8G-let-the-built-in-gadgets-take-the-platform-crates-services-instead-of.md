---
title: "Let the built-in gadgets take the platform crate's services instead of twin traits with adapters"
kind: refactor
component: platform
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, api-design]
---
# Let the built-in gadgets take the platform crate's services instead of twin traits with adapters

The operating system services the built-in gadgets need are declared twice: once as traits of `torchsnap-platform` and once as traits next to the gadgets, with twin data structs. `torchsnap-app` holds adapters that convert one into the other. Five trait pairs, two struct pairs, about 260 lines of adapters and about 400 lines of adapter tests exist only because the core family may not name `torchsnap-platform`.

## Finding

The pairs (first the gadget side, then the platform side in `crates/torchsnap-platform/src/lib.rs`):

- `AppDiscovery` with `DiscoveredApp` (`crates/torchsnap-builtin-gadgets/src/platform/app_discovery.rs:31-93`) and `AppDiscovery` with `DiscoveredApp` (`lib.rs:325-335`). The gadget's struct has two more fields, `id` (the path as a string) and `icon_path`.
- `SettingsDiscovery` with `SettingsPane` (`platform/settings_discovery.rs:30-78`) and `SettingsDiscovery` with `SettingsPane` (`lib.rs:337-353`).
- `ClipboardPlatform` (`platform/clipboard.rs:23-41`) and `Clipboard` (`lib.rs:158`).
- `ScriptRunner` (`platform/scripts.rs:9`) and `Scripts` (`lib.rs:176`).
- `AppLookup` (`crates/torchsnap-images/src/icons/app_icon.rs`) and `ApplicationLookup` plus `Icons` (`lib.rs:168`, `lib.rs:356`).

The adapters: `crates/torchsnap-app/src/adapters/discovery.rs` (137 lines: `PlatformApps`, `PlatformPanes`) and `crates/torchsnap-app/src/adapters/system.rs` (121 lines: `PasteboardMarks`, `PlatformAppLookup`, `PlatformScripts`), with `discovery_tests.rs` (213 lines) and `system_tests.rs` (189 lines). `PlatformPanes` keeps a `Mutex<HashMap<String, String>>` of pane URLs only because the gadget's `SettingsPane` dropped the `url` field that the platform's `SettingsPane` has, and then asks for it back through `pane_url`. `crates/torchsnap-core/examples/headless.rs:59-95` implements the four gadget traits a third time as `NoDesktop`.

The rule behind it is ADR 73: `CORE_FAMILY_BANS` in `crates/torchsnap-architecture/tests/architecture/dependencies.rs:112-118` lists `torchsnap-platform`, and the ADR says "the traits that gadgets and the icon cache need from the system ... are defined next to their users, and `torchsnap-app` implements them over the services of `torchsnap-platform`".

## Why it is worth less than it costs

The ban keeps the operating system's frameworks out of the core family. But `torchsnap-platform` is already a crate of traits: it has no `torchsnap-*` and no GPUI dependency, it ships a recording `Fake` and an `Unsupported` implementation of every service, and its macOS dependencies are behind `cfg(target_os = "macos")`. A gadget that takes `Arc<dyn torchsnap_platform::AppDiscovery>` is as platform-agnostic as one that takes its own trait of the same name. The second trait set adds no isolation the first does not give, and tests of the gadgets could use the platform's `Fake` instead of local fakes (the trait count shows 5 test implementations of `ClipboardPlatform`, 7 of `AppDiscovery`, 5 of `SettingsDiscovery`).

The price of the twin set: every new system service a gadget needs is written three times (platform trait, gadget trait, adapter) and tested at each step, and two structs with the same name mean different things depending on the import.

## Proposal

Allow `torchsnap-builtin-gadgets` and `torchsnap-images` to depend on `torchsnap-platform` and take its traits directly. Delete `crates/torchsnap-builtin-gadgets/src/platform/`, `AppLookup`, and the adapters `discovery.rs` and `system.rs` with their tests. What the adapters do beyond forwarding moves to the one user: the icon decode (`file_icon`) into the gadgets or the icon cache, the pasteboard type names (`CONCEALED_TYPE`, `SELF_WRITE_TYPE`) into the clipboard gadget, the `id` and `icon_path` fields into a gadget-side struct that wraps the platform's `DiscoveredApp`.

Alternative with the ban kept: move only the trait definitions and plain structs of `torchsnap-platform` into a crate without any OS dependency (or into `torchsnap-base`), which both sides name. Same saving, one more crate or a wider base.

What would break or be lost: the rule "the core family never links `torchsnap-platform`". On macOS the core crates' test builds would compile `objc2`, `muda`, `tray-icon` and `global-hotkey` as transitive dependencies; the direct ban on `objc2*` can stay. The headless example would pass `Platform::unsupported()` services instead of `NoDesktop`.

## Effort and risk

Medium. Touches the constructors of the app launcher, system settings, clipboard and system commands gadgets, `register_builtin_gadgets`, the icon cache, the architecture rules and ADR 73. Behaviour should not change; the gadget tests that use local fakes need to be moved onto the platform's `Fake` or keep a local implementation of the platform trait. Check the build time of `cargo test -p torchsnap-builtin-gadgets` before and after.

## To assess

- Is the extra compile of the platform crate's macOS dependencies in the core family's test builds acceptable, or is the trait-only crate the better cut?
- Do the gadget traits carry any contract the platform traits lack and that must be kept as documentation (the long doc comment on `AppDiscovery::discover` about embedded bundles and empty Spotlight answers)?
- Does this touch the open crate-count investigation, and should it be decided there?

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: decide. Holds (the two sides also differ in method names and fields, so the merge is a small redesign, not a rename).
- Question for Jakob: let the built-in gadgets and the icon cache depend on `torchsnap-platform` (relax the ADR 73 ban), or move the platform's traits into a dependency-free crate both sides name? I lean to the trait-only crate: it keeps the rule that the core family never links the OS frameworks.
- Decide within the crate-count investigation `01M8E9EFW9`.
