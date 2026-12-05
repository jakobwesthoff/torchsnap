---
title: "Build the update engine, installer and state machine without Tauri"
kind: feature
component: backend
status: blocked
origin: discussion
tags: [gpui-rewrite, security, macos]
---
# Build the update engine, installer and state machine without Tauri

The Tauri updater plugin goes with Tauri, so the app gets its own updater: an engine in core, a bundle installer in the platform crate, the existing state machine ported, an update model and the update window. It keeps the existing feed (`latest.json` served by torchsnap.app, ADR 0053), the existing signing key and the archive format, so installed 0.16.x clients update to the first GPUI release automatically. Decided by Jakob 2026-11-15: own module and own window; Sparkle (usable from Rust, `LOG/plans/research-sparkle-rust.md`) stays a later option behind the `UpdateBackend` seam. LOG is `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/`; PKG, ARCH, REL, DOCS are the plan files named in the plan todo; REL sections 2, 6, 7, 9, 10, 12 are the specification.

## Scope

- Updater contracts (ledger F3-10, ADR 0079), a serial first piece: core `updates/mod.rs` and `backend.rs` (`UpdateBackend`, `Offer`, `CheckOutcome`, `Progress`), the core trait `BundleSwap { locate, install, relaunch, staging_root, verify_staged }` as `Arc<dyn>`, the file names `updates/{feed,verify,download,extract,engine,backend,state,schedule,release_notes,marker,location}.rs`. Platform `locate` returns the bundle path only; `location.rs` in core classifies it (translocated or disk image copy gets "Download").
- R6 engine in core (Opus: signature check, size cap and path traversal run on every user's machine): feed fetch, signature verification with the production public key via `include_str!` of `packaging/updater/pubkey.txt` (key-id test, equality test with `tauri.conf.json` while `src-tauri` exists), download, extraction with an explicit allowlist loop (regular files and directories only, reject `..`, absolute paths and symlinks, a single `*.app` root, first entry `Torchsnap.app/` mode 0755, mode mask 0o777), the engine owns the temp directory (`staging_root(bundle)` chosen before download; it keeps the directory if the installer reports a kept backup), a `min_macos` check against the OS version from the platform (dotted numeric compare, unparsable is a feed error), feed contract tests including an old-feed fixture.
- R7 bundle installer in platform (Opus: it builds a shell command that runs with administrator rights, a quoting error is a privilege escalation): swap with backup, administrator path through `osascript`, `verify_staged` through `codesign`, relaunch helper (also used by the install flow's "Restart now"); tested in temporary directories, the privileged path is tried in the rehearsal.
- R8 state machine in core, copied from `src-tauri/src/updates/` (49 tests ported on a fake backend), keeping the keys `updates.automaticChecks`, `updates.lastCheck`, `updates.skippedVersion`; consumes `.show-launcher-after-update` at start, read and removed once (answers todo `01M5EJZQAX2Y77QDCZ05AE96C0`: launcher shows after the update restart).
- R8m app half: `ports/update.rs`, `adapters/update.rs`, `models/update.rs` exposing `Phase` and `check_now`, `install`, `skip_version`, `set_automatic_checks`, the fake, the scheduler in the start order, the control commands `update.check`, `update.install`, `update.status` through the control registry.
- R10 local update rehearsal harness (`just rehearse-update`): a local feed, a test-only trust override in GPUI builds, throwaway keys, sockets in a short `/tmp/ts-rehearsal.XXXXXX` directory (104-byte limit), scratch profile with the control channel on, cleanup runs `lsregister -f`; cases default and `--fail bad-signature`; a hidden `--verify-update` mode run by the release build with the production key.
- WU update window: one view per `Phase` (checking, up to date, available with versions and Markdown release notes on `MarkdownView` with a copy button, downloading with progress, installing, failed with Retry and a copy button for the error detail), Skip This Version, Later, Install and Restart, Download for a translocated or disk-image copy, the gadget-change hint, the tray item text "Update to X..." through the tray setter, Escape and Return, closing during a download keeps the phase. Answers todo `01M45GCA0SWMPK57G8WJR886JN` (retry a failed download and show why).
- Doc notes: `updating`, `update-state-machine`, `update-window`, `release-notes-markdown-subset`; ADRs 0079 and 0089 (updater engine).

## Done when

Automated: engine and installer tests with throwaway keys (bad signature, oversized archive, path traversal, symlink, wrong root, old feed), state machine tests on a fake backend, marker read and removed once, window view tests per phase (ARCH 9.1), the failed download offers Retry and says why. The window part waits for the component library, the bridge and shell and the tray (platform step); the engine, installer and state machine can start right after the skeleton. The two-hop rehearsal against a real candidate is part of the verification step.

## Relations

- Part of: [Rewrite every UI in GPUI and remove Tauri](01M7G95CQ6PBYQ202RZGBAPNKK-rewrite-every-ui-in-gpui-and-remove-tauri.md)
- Depends on: [Build the four-crate skeleton and test gates for the GPUI app](01M7G96Y6PP01KB41FF0W9BCY2-build-the-four-crate-skeleton-and-test-gates-for-the-gpui-app.md)
- Relates to: [Support in-app updates on Linux and Windows](01KMH1AH0J1C2CX7PA39RMP7K0-support-in-app-updates-on-linux-and-windows.md), rewritten to the own-client story
- Relates to: [The update window cannot retry a failed download or show why it failed](01M45GCA0SWMPK57G8WJR886JN-the-update-window-cannot-retry-a-failed-download-or-show-why-it-failed.md), becomes an acceptance item
- Relates to: [Launcher does not show after the restart that installs an update](01M5EJZQAX2Y77QDCZ05AE96C0-launcher-does-not-show-after-the-restart-that-installs-an-update.md), solved through the marker
