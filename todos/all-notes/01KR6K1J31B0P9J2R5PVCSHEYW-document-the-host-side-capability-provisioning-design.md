---
title: "Document the host-side capability provisioning design"
kind: docs
component: project
---
# Document the host-side capability provisioning design

The provisioning refactor made every capability a manifest opt-in and moved capability construction into the host. The author docs describe the manifest side. The host-side provisioning design is written down nowhere in `docs/`.

Done since 2026-11-23 (checked 2026-12-01): the docs site's manifest page (https://docs.torchsnap.app/development/manifest/#permissions) lists every flag (`clipboard`, `path-resolver`, `website-metadata`, `opener`, `filesystem`, `http`, `command`, `app-icons`, `inline-view`) and says that `settings` and `frecency` need no permission; the `frecency = true` line is gone. `docs/Gadget-Architecture/01-overview.md` names the 0.12.0 interfaces (commits `b91e09650`, `2057cc105`).

## State

What the code does: the manifest permissions struct (`gadgets/gadget-manifest/src/permissions/mod.rs`) has the flags `clipboard`, `website_metadata`, `path_resolver`, `app_icons` (key `app-icons`) and `inline_view`; `[storage.sql]` alone grants the database; `settings` and `frecency` need no permission (every gadget reads its own). The interface gate refuses an import without its permission (`is_provisioned` in `crates/torchsnap-gadget-runtime/src/interface_gate.rs`, which gates `clipboard`, `filesystem`, `opener`, `path-resolver`, `sql-storage` and `website-metadata`).

## Remaining

The host-side provisioning design belongs in `docs/gadget-host.md`, in a section of its own. A search of `docs/` for `CapRequest`, `ProvisionedCaps` and `ProvisioningContext` finds only a passing mention of `ProvisioningContext::migration_limit` in `docs/development.md`. It needs:

- `CapRequest` (`crates/torchsnap-gadget-services/src/caps/mod.rs`) and the `From` conversions from the manifest permission structs; native gadgets provide theirs through inherent `cap_requests()` (for example `crates/torchsnap-builtin-gadgets/src/app_launcher.rs`), WASM gadgets through `WasmGadgetBridge::cap_requests_from_manifest` (`crates/torchsnap-gadget-runtime/src/bridge.rs`).
- Why `cap_requests` is not on the `Gadget` trait: a static method breaks object safety, and an instance method cannot work because caps are built before the gadget is constructed.
- `GadgetHost` is the one authority that reads permission declarations and builds `ProvisionedCaps`; `ProvisioningContext` (`crates/torchsnap-gadget-host/src/lib.rs`) stays host-internal, and gadgets receive `Arc<ProvisionedCaps>` at construction. `Gadget` is object-safe and `GadgetSlot` holds `Arc<dyn Gadget>`.
- The two roles of `GadgetPaths`: construction-time expansion of `${variables}` in manifest patterns for `FilesystemCap` and `CommandCap` (host plumbing, not a requested cap), and the runtime `path-resolver` import behind `PathResolverCap` (needs `path-resolver = true`).

## Relations

- Relates to: [Encapsulate GadgetSource as a capability](01KR642TQ2R66A9899FW4F0P0P-encapsulate-gadgetsource-as-a-capability.md), the cap that moves `gadget_source` out of the WASM fields
