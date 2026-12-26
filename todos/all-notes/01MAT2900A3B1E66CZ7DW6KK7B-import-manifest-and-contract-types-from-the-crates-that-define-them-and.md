---
title: "Import manifest and contract types from the crates that define them and remove the re-exports left from the one-crate time"
kind: refactor
component: project
status: needs-discussion
origin: review
tags: [cleanup, simplification]
---
# Import manifest and contract types from the crates that define them and remove the re-exports left from the one-crate time

From the cleanup review of 2026-12-26. Two reviewers found it independently. Counts by `rg` at `24206be76`, nothing compiled. ADR 0033 says "The app imports every crate of the host logic by its own name, and no facade crate re-exports them." The facade crate is gone, but two module re-exports remain, so the app takes a gadget's id from the WASM runtime and the stamp of a key press from the crate of the built-in gadgets.

## Changes a decision

ADR 0009 says of `torchsnap-gadget-manifest`: "Core re-exports it under its old module paths and keeps what only the host does with a manifest". ADR 0033, the later one, wants no facade. The re-export kept the diff small when the manifest types moved out. Today it sends a reader to the wrong crate. Nothing is lost but the short diff. The amending ADR would say: "The host logic imports it by its own name. `torchsnap-base` re-exports the settings page model, the path variables and the error chain, which every crate uses through it. Core keeps what only the host does with a manifest." The todo about the crate tables proposes the same sentence; whichever is decided first writes it.

## What is there now

- `crates/torchsnap-gadget-runtime/src/manifest/mod.rs` re-exports 20 items of `torchsnap-gadget-manifest` (`GadgetId`, `EntryRef`, `ItemId`, `Manifest`, `PermissionsDef` and so on). `torchsnap_gadget_runtime::manifest` is named in 50 files of `torchsnap-app`, 6 of `torchsnap-gadget-host` and 3 of the runtime itself. `torchsnap-app` has no direct dependency on `torchsnap-gadget-manifest`.
- `crates/torchsnap-builtin-gadgets/src/lib.rs` ends in `pub use torchsnap_gadget_services::host_api::gadget_contract::*;` with the comment "so the app can keep naming it through `gadgets`". The app imports `UserStamp` 64 times as `torchsnap_builtin_gadgets::UserStamp`, and `PrefixClaim`, `SettingsActionReply`, `GadgetMetadata`, `Gadget`, `Search` and `ErasedSearch` the same way.

A reader who follows the import lands in the wrong crate, and the app's dependency on the runtime and on the built-in gadgets looks wider than it is: outside tests the app needs the runtime crate itself for little more than `Compiler` and `WasmRuntime`.

## Target

Delete both re-exports. Import from `torchsnap_gadget_manifest::...` and `torchsnap_gadget_services::host_api::...`. `torchsnap-app` gets `torchsnap-gadget-manifest` as a direct dependency; check the layer lists in `crates/torchsnap-architecture/tests/architecture/dependencies.rs` allow the edge. `prefix_rules` and `located` stay in the runtime's `manifest` module, which is what its header says it keeps.

Leave the re-exports of `torchsnap-base` (`settings::page`, `paths::vars`, `error::{Cause, Chain}`) alone: every crate uses them through `base`, and their comments say why they are there.

About 110 import lines change, none is added. Mechanical and led by the compiler.

## Watch out

A wide diff over about 100 files. Do it when no long-lived branch is open (on 2026-12-26 three were: dependency updates, rusqlite 0.43, chrono to jiff).

## To consider while there

Nothing checks the sentence of ADR 0033. `crates/torchsnap-architecture/tests/architecture/imports.rs` already has a `re_exports` helper for `windows/mod.rs`. A rule "no crate of the host logic re-exports another `torchsnap-*` crate's items, except the listed ones of `torchsnap-base`" would keep this from coming back. It is a new rule and costs an allowlist; without it the next re-export is found by the next review. Jakob's call, not needed for the cleanup.

## Against it

Pure import churn for a rule no test checks.

Effort: small.
