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

From the lead's research of 2026-11-16:
- Tests of `crates/torchsnap-gadget-services/src/caps/filesystem_tests.rs` (tests live in sibling `*_tests.rs` files since the move of every inline test module): `canonicalize_pattern_resolves_existing_path`, `resolve_request_follows_symlink_target_through_allowlist`, `resolve_request_denies_symlink_pointing_outside_allowlist` use `std::os::unix::fs::symlink`; `resolve_request_rejects_traversal_in_request` passes `"/etc/../etc/hosts"`; patterns like `${xdg-config}/*.txt` use `/` separators.
- Other files with `cfg(unix)` or `std::os::unix` (counted 2026-12-05, test and production code mixed; each needs a look whether it gates a test that has a Windows meaning): `crates/torchsnap-gadget-services/src/caps/command/` (`mod.rs`, `child.rs`, `spawn_dirs.rs` and their tests), `crates/torchsnap-gadget-services/src/gadget_source/path_safety_tests.rs`, `source_tests.rs` and `argv_matcher_tests.rs`, `crates/torchsnap-control/src/lib.rs`, `server.rs`, `reactor.rs` and its `socket_tests.rs`, `server_tests.rs`, `takeover_tests.rs`, `crates/torchsnap-install/src/tests.rs`, `staging.rs`, `submission_tests.rs`, `intake_tests.rs`, `provenance.rs`, `archive_ops_tests.rs`, `crates/torchsnap-updates/src/extract.rs`, `crates/torchsnap-base/src/fs_read.rs`, `crates/torchsnap-base/src/settings/store_tests.rs`, `crates/torchsnap-storage/src/file_storage_tests.rs`, `crates/torchsnap-gadget-services/src/network/website_metadata/favicon_store_tests.rs`, `crates/torchsnap-builtin-gadgets/src/clipboard/storage_tests.rs`, `crates/torchsnap-test-support/src/read_only_dir.rs`, `tools/cargo-torchsnap/src/pack.rs`. The real list needs `cargo check --tests --target x86_64-pc-windows-gnu` (or `just check-portable`, in `just/quality.just`). No test has a `cfg(windows)` twin yet; the one `cfg(windows)` in the crates is product code (`read_at` in `crates/torchsnap-base/src/fs_read.rs`, 2026-12-26).
- Windows has `std::os::windows::fs::symlink_file` and `symlink_dir`, but creating symlinks needs Developer Mode or elevation; twins should skip with a message when the call fails with `ERROR_PRIVILEGE_NOT_HELD` (whether `windows-latest` CI runners allow it is not verified).
- Estimated: Windows twins of the symlink tests 1 to 2 hours; making `cargo test` pass on Windows half a day to a day (guess).

## Done when

The security-relevant symlink and traversal tests have `cfg(windows)` versions that run (or skip with a reason) on Windows, and the portable check builds the tests for Windows.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
- Relates to: [Build and test the app on Windows in CI](01M9H3TBDW2X3Y24Y6JWZR2626-build-and-test-the-app-on-windows-in-ci.md), which holds the state of the Windows CI job
