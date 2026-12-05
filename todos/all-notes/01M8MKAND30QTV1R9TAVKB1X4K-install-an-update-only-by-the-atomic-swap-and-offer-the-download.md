---
title: "Install an update only by the atomic swap and offer the download otherwise"
kind: improvement
component: platform
origin: review
tags: [gpui-rewrite, review-2026-11-29, simplification, security, macos]
---
# Install an update only by the atomic swap and offer the download otherwise

The update install replaces the running app bundle in one atomic swap. Two fallbacks stand behind it today: two renames with a backup where the file system cannot swap, and an install as root through an administrator prompt where the user may not write the app's folder. The root path builds a shell command out of paths and a code requirement and runs it through `osascript`. Jakob decided on 2026-11-30 to drop both fallbacks. Only the swap stays, and a copy that cannot swap gets the same message the update window already shows for a copy that cannot update itself: download the new version.

A normal install keeps updating. The swap (`renamex_np` with `RENAME_SWAP`) works on APFS, every supported Mac (11.0 and later, `packaging/macos/min-macos`) boots from APFS, and `/Applications` is writable by the admin group, so a drag-installed app in `/Applications` from an admin account updates in place as before. Only a standard account without write access to the app's folder, an app another user installed, and an app on a volume without `RENAME_SWAP` (HFS+, exFAT, an external disk) get the download.

## Finding

`crates/torchsnap-platform/src/macos/bundle.rs` (1 001 lines; `bundle_tests.rs` 2 138 lines, 106 of them name the privileged path), counted 2026-11-29:

- `install` (lines 947-990): `swap_bundle`; on any error but a permission error `replace_bundle` (two renames with `backup_path`, `restore_backup`, `keep_backup_if_not_restored`, lines 372-437); on a permission error `install_as_admin`.
- The privileged install (lines 451-652, about 200 lines): `privileged_install_command` builds a seven-step shell command, `SWAP_BUNDLE_JXA` is JavaScript for Automation that calls `renamex_np`, `sh_quote` and `applescript_string` quote every value twice, `run_admin_script` tells a cancelled prompt from a failure by the text `(-128)`, and `EscalationFailure`, `PlatformError::Cancelled` and `PlatformError::NotReplaced { kept_backup }` carry the outcomes. The module doc states the risk: the privileged step builds a shell command from paths, so text that escapes its quotes runs code as root.
- `crates/torchsnap-updates/src/location.rs:28-40`: `LocationProblem` lists the copies that cannot update themselves (`NotInBundle`, `DiskImage`, `ReadOnlyVolume`, `Translocated`), each with a sentence that ends in "download the new version", and `state.rs` has `DOWNLOAD_URL` for the window's button.
- The module is "a port of the macOS install of `tauri-plugin-updater` 2.14.1", which had these paths. The 0.16.x releases installed updates for standard accounts in place through the root path, so those users take a visible step back: they download the DMG and replace the app in Finder, which asks for the administrator password itself.

## Proposal

- `install` is the swap alone. Delete `replace_bundle`, the backup helpers, the privileged install with its script, quoting and escalation outcomes, and `PlatformError::Cancelled` and `NotReplaced` if nothing else uses them (the lead counted about 12 files that name them).
- Two more variants of `LocationProblem`, judged before the download starts: the app's folder or the bundle is not writable by the user, and the volume cannot swap (probe once, or treat a swap that fails with `ENOTSUP` or a permission error as this problem). Their sentence follows the existing ones ("Torchsnap cannot replace itself here. Download the new version.") with the download button. A probe before the download saves a download that cannot be installed; the writability check must be judged for the folder and for the bundle, as the swap needs both.
- Update `BundleInstaller` and `BundleSwap`, `crates/torchsnap-app/src/windows/update/words.rs`, `tools/update-rehearsal` if it rehearses the privileged path, the README's update section and torchsnap-docs.

## Done when

- No code path installs an update as root or by renames; a swap that cannot run ends in the download message, with tests for each `LocationProblem` variant and for a failed swap.
- `bundle_tests.rs` no longer tests the privileged command; the macOS gates pass on the Mac (the code is macOS-only and cannot be compiled on the Linux machine).

## Decisions

- Jakob, asqr round 95, 2026-11-30: drop both the install as administrator and the two-rename fallback. Only the atomic swap stays; anything else gets the download message. He asked whether a normal install keeps updating; it does, as written above.

Found by Fable in the review of 2026-11-29 (simplification).
