---
title: "Update the gadget developer docs after the provisioning refactor"
kind: docs
component: project
---
# Update the gadget developer docs after the provisioning refactor

The provisioning refactor made every capability a manifest opt-in and moved capability construction into the host. The published author docs describe the manifest side; the repository's own docs still describe parts of the old state, and the host-side provisioning design is written down nowhere.

## State (checked 2026-11-23)

Done until gadget API 0.10: torchsnap-docs (`src/content/docs/development/manifest.mdx`) documents the flat booleans and the parameterized subsections; the docs pass for 0.11 changes the set (below). The template gadget's `manifest.toml` demonstrates `[permissions]` with comments.

What the code does: the manifest permissions struct (`gadgets/gadget-manifest/src/permissions/mod.rs`) has the flags `clipboard`, `website_metadata`, `path_resolver`, `app_icons` (key `app-icons`) and `inline_view`; `[storage.sql]` alone grants the database; `settings` and `frecency` need no permission (every gadget reads its own). The interface gate refuses an import without its permission (`is_provisioned` in `crates/torchsnap-core/src/wasm/interface_gate.rs`, which gates `clipboard`, `filesystem`, `opener`, `path-resolver`, `sql-storage` and `website-metadata`).

## Remaining

- **`docs/Gadget-Architecture/01-overview.md`, "Host capabilities"**: the table lists `path-resolver` as "always". It needs `path-resolver = true`; `settings` and `frecency` are open to every gadget and `sql-storage` follows the `[storage.sql]` table.
- **`docs/api/gadget-development.md`, `[permissions]`**: the example lists only `website-metadata` among the flags. Add the others and say that host-side frecency (recording and score boosting) needs no permission and that a gadget reads its own usage history without one.
- **The host-side provisioning design**, documented nowhere in `docs/` (no file names `CapRequest`, `ProvisionedCaps` or `ProvisioningContext`), belongs in `docs/Gadget-Architecture/`:
  - `CapRequest` (`crates/torchsnap-core/src/caps/mod.rs`) and the `From` conversions from the manifest permission structs; native gadgets provide theirs through inherent `cap_requests()` (for example `crates/torchsnap-core/src/gadgets/app_launcher.rs`), WASM gadgets through `WasmGadgetBridge::cap_requests_from_manifest` (`crates/torchsnap-core/src/wasm/bridge.rs`).
  - Why `cap_requests` is not on the `Gadget` trait: a static method breaks object safety, and an instance method cannot work because caps are built before the gadget is constructed.
  - `GadgetHost` is the one authority that reads permission declarations and builds `ProvisionedCaps`; `ProvisioningContext` (`crates/torchsnap-core/src/gadget_host.rs`) stays host-internal, and gadgets receive `Arc<ProvisionedCaps>` at construction. `Gadget` is object-safe and `GadgetSlot` holds `Arc<dyn Gadget>`.
  - The two roles of `GadgetPaths`: construction-time expansion of `${variables}` in manifest patterns for `FilesystemCap` and `CommandCap` (host plumbing, not a requested cap), and the runtime `path-resolver` import behind `PathResolverCap` (needs `path-resolver = true`).

The repository guide also describes gadget API 0.3.0 (the WIT is at 0.4.0 on `gpui-rewrite` and 0.5.0 after step R3). Bringing the whole guide to the new API is larger than this todo, which covers only the permission sections; the todo for the ADRs and repository docs after the rewrite lists the guide among its files.

## Relations

- Relates to: [Encapsulate GadgetSource as a capability](01KR642TQ2R66A9899FW4F0P0P-encapsulate-gadgetsource-as-a-capability.md), the cap that moves `gadget_source` out of the WASM fields
