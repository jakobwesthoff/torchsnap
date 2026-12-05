---
title: "Give the unix-only symlink and path tests Windows twins"
kind: chore
component: gadget-host
impact: low
origin: request
tags: [testing, windows, security]
---
# Give the unix-only symlink and path tests Windows twins

Jakob asked on 2026-11-16 (asqr note during the review of the night run): "was müssten wir tun um die fs tests auch auf windows zu fixen?" He then chose to gate the unix-only tests with `cfg(unix)` for now (rw-hygiene, merged), which makes `cargo check --tests` pass on Windows but leaves the symlink-escape checks untested there. The symlink-escape test guards a real security property of the filesystem capability, so Windows deserves its own version.

## Scope

From the lead's research (logbook `plans/asqr/research-answers.md`, section 9, 2026-11-16):
- `crates/torchsnap-caps/src/filesystem.rs` tests: `canonicalize_pattern_resolves_existing_path`, `resolve_request_follows_symlink_target_through_allowlist`, `resolve_request_denies_symlink_pointing_outside_allowlist` use `std::os::unix::fs::symlink`; `resolve_request_rejects_traversal_in_request` passes `"/etc/../etc/hosts"`; patterns like `${xdg-config}/*.txt` use `/` separators.
- Other unix-only tests in the host crates: `crates/torchsnap-gadget-source/src/path_safety.rs` (four symlink imports), `crates/torchsnap-gadget-source/src/argv_matcher.rs`, `crates/torchsnap-control/src/lib.rs`, `crates/torchsnap-updates/src/extract.rs`, `crates/torchsnap-builtin-gadgets/src/clipboard/storage.rs`, `crates/torchsnap-install/src/{provenance,submission,intake}.rs`; the real list needs `cargo check --tests --target x86_64-pc-windows-gnu` (or `just check-portable`, in `just/quality.just`). A search for `cfg(unix)` on `gpui-rewrite` (2026-11-20, test and production code mixed) also lists `crates/torchsnap-base/src/fs_read.rs`, `crates/torchsnap-settings/src/store.rs`, `crates/torchsnap-network/src/website_metadata/favicon_store.rs`, `crates/torchsnap-caps/src/command.rs`, `crates/torchsnap-install/src/{archive_ops,lib}.rs`, `crates/torchsnap-gadget-source/src/source.rs` and `crates/torchsnap-gadget-runtime/src/runtime/mod.rs`; each needs a look whether it gates a test that has a Windows meaning.
- Windows has `std::os::windows::fs::symlink_file` and `symlink_dir`, but creating symlinks needs Developer Mode or elevation; twins should skip with a message when the call fails with `ERROR_PRIVILEGE_NOT_HELD` (whether `windows-latest` CI runners allow it is not verified).
- Estimated: Windows twins of the symlink tests 1 to 2 hours; making `cargo test` pass on Windows half a day to a day (guess).

## Done when

The security-relevant symlink and traversal tests have `cfg(windows)` versions that run (or skip with a reason) on Windows, and the portable check builds the tests for Windows.

## Relations

- Relates to: [Watch the first CI run of the Linux and Windows checks](01KMH1WKMSRENPK98DBKHCQ3CC-watch-the-first-ci-run-of-the-linux-and-windows-checks.md), where the Windows test run is first observed
