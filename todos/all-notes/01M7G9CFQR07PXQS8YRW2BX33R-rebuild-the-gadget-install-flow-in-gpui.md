---
title: "Rebuild the gadget install flow in GPUI"
kind: feature
component: gadget-host
status: blocked
origin: discussion
tags: [gpui-rewrite, security, ux]
---
# Rebuild the gadget install flow in GPUI

Installing, reviewing, replacing and uninstalling gadgets (drop zone, file picker, review modal, pending changes, restart bar) is Tauri commands plus React today. Jakob wants the full install scope kept, restart after install kept, and the review and confirmations following the new design (2026-11-15). The Tauri-free logic in `src-tauri/src/gadget_install/` is copied into core, the Gadgets page and the install UI are rebuilt in GPUI. LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG, ARCH, REL, DOCS are the plan files named in the plan todo; `LOG/plans/rewrite-research-settings.md` describes the current behaviour.

## Scope

- F10a `gadget_install` into core (copy, not move; `src-tauri` stays untouched until removal): `queue.rs` (868 lines), `review.rs` (967), `archive_ops.rs` (604), `decision.rs` (510), `pending.rs` (341), `provenance.rs` (280), `staging.rs` (279) into `crates/torchsnap-core/src/gadget_install/`; `tauri::State` becomes plain structs, events a `watch` of the queue snapshot and the pending overview, the store `SettingsStore`; `permission_groups.rs` ported from `src/settings/install/permissionModel.ts` (pure, with its test); `submit_inputs(&[&str])` for open-URL and argv intake; reopen marker writer and reader; `MockRuntime` tests rewritten as plain tests; queue arrival (empty to non-empty) behaviour from `useInstallQueue`, `usePendingChanges`, `useQueueArrival`. ADR 0066 binds command grants to what the review shows: a core-side test keeps that binding.
- S5 Gadgets list page and `InstallModel`: rows with icon, name, version (or "old -> new"), description, pending text, permission summary with expandable groups, enable switch, the failure card with Retry, Undo, Uninstall or source badge; `InstallPort`, adapter, fake, `InstallModel` with queue snapshot and pending overview emitting `InstallRequestArrived` for the settings shell's switch; `shared/gadget_icon.rs` (Heroicon, emoji, archive WebP or SVG, data); a gadget without a kind drops out as today. The enable switch writes `enabled.<id>` through the settings model; failures show with Retry.
- S6 install flow: drop zone and file picker (filter `.torchsnap` after the pick if `prompt_for_paths` cannot filter), the review modal on `Modal` (staging, failed, ready; install, replace with upgrade, same, downgrade warning; reject with reason and a copy button for the detail; provenance; grouped permissions; added and removed permissions on replace), one request at a time, restart bar with "Restart now" (reopen marker written before the restart, consumed once at startup; relaunch helper of the updater installer), the open-file and argv intake handed from the bridge's buffer and the single-instance guard into `InstallModel`, a mixed drop rejected with a banner.
- Doc notes: `gadget-install-flow`, `gadgets-page`, `pending-changes`, `enable-failure-retry`, `install-review`, `restart-bar`.

## Done when

ARCH 9.1 for the page and the flow; pending states per kind; ADR 0066's grant binding shown exactly as reviewed; the queue-arrival rule; reopen marker written and consumed once; all moved tests pass as plain tests with no `tauri` in core. Person-checks (app runs): a real Finder drop, "Open With" of a `.torchsnap` file, a second launch with an archive argument, Restart now. F10a is core-only and can start early; the UI needs the settings shell, the modal and the platform single-instance and updater installer parts.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Build the Settings window shell, General page and shortcut section](01M7G9BFJKGHD93NKP5R083CDV-build-the-settings-window-shell-general-page-and-shortcut-section.md)
