---
title: "Offer the download instead of installing an update as root or by two renames"
kind: improvement
component: platform
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, security, macos]
---
# Offer the download instead of installing an update as root or by two renames

The update install replaces the running app bundle in one atomic swap. Two fallbacks stand behind it: two renames with a backup where the file system cannot swap, and an install as root through an administrator prompt where the user may not write the app's folder. The root path builds a shell command out of paths and a code requirement and runs it through `osascript`. The update window already has a way to say "this copy cannot update itself, download the new version". Both fallbacks could be that message.

## Finding

`crates/torchsnap-platform/src/macos/bundle.rs` (1 001 lines; `bundle_tests.rs` 2 138 lines, 106 of them name the privileged path):

- `install` (lines 947-990): `swap_bundle` (`renamex_np` with `RENAME_SWAP`); on any error but a permission error `replace_bundle` (two renames with `backup_path`, `restore_backup`, `keep_backup_if_not_restored`, lines 372-437); on a permission error `install_as_admin`.
- The privileged install (lines 451-652, about 200 lines): `privileged_install_command` builds a seven-step shell command (copy the staged bundle into a root-owned directory, check the copy's signature, swap or move it in, keep the previous app as `<Name> (previous version).app` when a step can be neither finished nor undone), `SWAP_BUNDLE_JXA` is JavaScript for Automation that calls `renamex_np` because the shell cannot, `sh_quote` and `applescript_string` quote every value twice, `run_admin_script` tells a cancelled prompt from a failure by the text `(-128)`, and `EscalationFailure`, `PlatformError::Cancelled` and `PlatformError::NotReplaced { kept_backup }` carry the outcomes.
- The module doc states the risk: "the privileged step builds a shell command from paths and the requirement, so text that escapes its quotes runs code as root ... the tests run the command with hostile paths and requirements."
- `crates/torchsnap-updates/src/location.rs:28-40`: `LocationProblem` already lists the copies that cannot update themselves (`NotInBundle`, `DiskImage`, `ReadOnlyVolume`, `Translocated`), each with a sentence that ends in "download the new version", and `state.rs` has `DOWNLOAD_URL` for the window's button.
- `packaging/macos/min-macos` is 11.0, so every supported Mac boots from APFS, where the swap works.

The module is "a port of the macOS install of `tauri-plugin-updater` 2.14.1", which had these paths.

## Why it is worth less than it costs

The two-rename fallback serves an app that lives on a volume without `RENAME_SWAP`: HFS+ or exFAT, so an external or old secondary disk. The root path serves a user who may not write the folder the app is in: a standard account with the app in `/Applications`, or an app installed by another user. Both exist, and neither is common for a launcher that people drag into `/Applications` from their own admin account.

The cost of the root path is not only its 200 lines and its tests. It is the one place where Torchsnap runs a command as root, built from strings, behind a system password prompt that says little about what will run. Keeping that correct is a standing security duty for a rare case, and a mistake there is the worst kind the app can make. The non-swap path has its own failure states (a backup that could not be restored, a previous app left under another name) that the user then has to clean up by hand.

## Proposal

Two more variants of `LocationProblem`, judged before the download starts: the app's folder is not writable by the user, and the volume cannot swap (probe once, or treat a swap that fails with `ENOTSUP` as this problem). Their sentence follows the existing ones: "Torchsnap cannot replace itself here. Download the new version." with the download button. `install` is then the swap alone. Delete `replace_bundle`, the backup helpers, the privileged install with its script, quoting and escalation outcomes, and `PlatformError::Cancelled` and `NotReplaced` if nothing else uses them.

Alternative: keep the two renames (no security weight, about 80 lines) and drop only the root path.

What would be lost: users on a standard account update by downloading the DMG and replacing the app in Finder, which asks for the administrator password itself. The 0.16.x releases installed updates for them in place, so this is a visible step back for that group.

## Effort and risk

Medium. `bundle.rs` and its tests, `BundleInstaller` and `BundleSwap`, `location.rs`, the update window's words (`crates/torchsnap-app/src/windows/update/words.rs`), `tools/update-rehearsal` if it rehearses the privileged path, the README's update section, torchsnap-docs. The writability probe must be judged for the folder and for the bundle, as the swap needs both.

## To assess

- How many users run Torchsnap from a place they cannot write? Nobody knows; the question is whether Jakob accepts the download for them.
- Is the update of an installed 0.16.x copy in a root-owned place a case that must work once, for the move to the GPUI build? That update is installed by the old Tauri updater, not by this code, so it should not matter.
- Does anything else use `PlatformError::Cancelled`?

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: decide. Holds; removing `PlatformError::Cancelled` and `NotReplaced` touches about 12 files.
- Question for Jakob: drop the install-as-administrator path (users who cannot write the app's folder download the DMG instead), and also the two-rename fallback for non-APFS volumes, or keep the renames? I lean to dropping the root path and keeping the renames, the todo's alternative: the root path is the security weight, the renames are 80 lines without it.
