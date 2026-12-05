---
title: "Let the capabilities take the manifest's permission types instead of field-for-field twins and conversions"
kind: refactor
component: gadget-host
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, capabilities]
---
# Let the capabilities take the manifest's permission types instead of field-for-field twins and conversions

Found in the simplification review of 2026-11-29. A gadget's permissions are parsed into the manifest crate's `*PermissionsDef` types, converted field for field into twins in `torchsnap-caps` (`OpenerPermissions`, `HttpPermissions`, `FilesystemPermissions`, `CommandPermissions`, `SqlStorageConfig`), wrapped in `CapRequest`, and then copied once more field for field while the host provisions them. `torchsnap-caps` already depends on `torchsnap-gadget-manifest` (the command cap keeps `Vec<CommandPermissionDef>` as is), so the twins protect no crate boundary. The naming survey did not list these.

## Finding

- Twins: `crates/torchsnap-caps/src/opener.rs:67` (`OpenerPermissions { schemes, open_path, reveal_path }` = `OpenerPermissionsDef`), `http.rs:181` (`HttpPermissions { origins, local_network }` from `HttpPermissionsDef`, `local_network` unwrapped), `filesystem.rs:95` (`FilesystemPermissions { read_patterns }` = `FsPermissionsDef::read`), `command.rs:248` (`CommandPermissions { rules: Vec<CommandPermissionDef> }`, a wrapper only), `sql_storage.rs:37` (`SqlStorageConfig { migrations, max_bytes }` from `SqlStorageDef`).
- Conversions: `crates/torchsnap-caps/src/conversions.rs` (97 lines, ten `From` impls) and `conversions_tests.rs`.
- The second copy: `crates/torchsnap-gadget-host/src/lib.rs`, `build_provisioned_caps` (around 1352-1362) rebuilds `OpenerPermissions` from `permissions.schemes.clone()`, `permissions.open_path`, `permissions.reveal_path`.
- Constructed by hand at: `crates/torchsnap-builtin-gadgets/src/app_launcher.rs:70`, `system_preferences.rs:58`, `crates/torchsnap-gadget-runtime/src/native_ui.rs:256`, `runtime/state.rs:152`.
- `CapRequest` itself (`crates/torchsnap-caps/src/lib.rs`, around 110-125) is a fine list of what to provision; only its payloads are twins.

## Why it is worth less than it costs

A new permission field goes into the manifest type, its twin, the conversion, the provisioning copy and two tests, and the two shapes can drift (the HTTP twin already differs: `Option` unwrapped). The twins carry no invariant of their own; validation happens in the manifest crate.

## Proposal

`CapRequest::Opener(OpenerPermissionsDef)`, `Http(HttpPermissionsDef)`, `Filesystem(FsPermissionsDef)`, `Command(Vec<CommandPermissionDef>)`, `SqlStorage(SqlStorageDef)` (or the database bound computed once). The caps' constructors take those types; delete the five twins, `conversions.rs` and its tests, and the field copy in `build_provisioned_caps`. The native gadgets build the `Def` types directly (they are plain structs with public fields).

Alternative: keep the caps' own types and delete the manifest-side twins instead, if the caps crate is the better owner. Either way one type per permission table.

What is lost: nothing at run time. `torchsnap-caps` names manifest types in its public signatures, which the crate direction already allows (check `crates/torchsnap-architecture`).

## Effort and risk

Small. The compiler finds every site. Check `torchsnap-architecture` allows `torchsnap-caps` → `torchsnap-gadget-manifest` in public items (it does in `command.rs` today).

## To assess

- Which crate should own the permission types: the manifest crate (where they are parsed and validated, and which the SDK harness shares) or the caps crate?

Found by Opus in the review of 2026-11-29 (simplification).

## Decision

Jakob, 2026-11-29 night: done with step N7a of the naming plan
(logbook `design/naming-refactor/plan.md`), as an obvious case of the
renaming and doubled names that plan handles.

## Lead's pre-assessment (2026-11-30)

- Verdict: planned. Folded into naming plan step N7a. Not counted again here.
- Interplay: if 01M8MKH7DV (cut the command permission) lands first, the command twin N7a removes is much smaller; order N7a after the decision on 01M8MKH7DV.
