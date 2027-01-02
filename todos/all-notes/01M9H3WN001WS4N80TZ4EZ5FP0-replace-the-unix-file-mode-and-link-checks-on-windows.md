---
title: "Replace the Unix file mode and link checks on Windows"
kind: feature
component: backend
horizon: someday
origin: discussion
tags: [windows, security]
---
# Replace the Unix file mode and link checks on Windows

Several guards that keep a gadget or another user from redirecting a read or a write are written with Unix calls and gated on `cfg(unix)`, so Windows runs without them. Found by `rg 'cfg\(unix\)'` on 2026-12-11, not tried on Windows.

## Where

- `crates/torchsnap-app/src/logging/crash.rs` and `crates/torchsnap-app/src/logging/file_log.rs` open the crash report and the log with `O_NOFOLLOW`, so a link planted at the file's name is refused.
- `crates/torchsnap-base/src/fs_read.rs` refuses a symlink in the path when the app reads a file that a gadget or an archive names (`open_without_symlinks`). Its version for systems other than Unix follows links.
- `crates/torchsnap-install/src/staging.rs` opens a gadget archive with `O_NONBLOCK`, so a special file in its place does not hang the copy. `crates/torchsnap-updates/src/extract.rs` sets file modes of the unpacked update, and without Unix permissions every call that would set a mode fails and `extract` reports it. `tools/cargo-torchsnap/src/pack.rs` reads the executable bit when packing.
- `crates/torchsnap-platform/src/unix/single_instance.rs` creates the run directory with mode 0700 (see the single instance todo).
- The `filesystem` capability resolves symlinks against the allowlist (`crates/torchsnap-gadget-services/src/caps/`); the Windows twins of its tests are in [Give the unix-only symlink and path tests Windows twins](01M7JC48VH5Y359VGHXKX4VYVX-give-the-unix-only-symlink-and-path-tests-windows-twins.md). Windows adds junctions and drive-letter and UNC paths, which the command todo for Windows lists too.
- `crates/torchsnap-platform/src/macos/downloads.rs` reads the macOS extended attributes that say where an archive was downloaded from, behind the `Downloads` trait, which answers as unsupported on Windows; whether Windows has a counterpart for the downloaded-file mark is not looked at.

## Done when

Each place has a Windows equivalent or a recorded reason why none is needed.

## Revisit when

When Windows support starts.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
- Relates to: [Give the unix-only symlink and path tests Windows twins](01M7JC48VH5Y359VGHXKX4VYVX-give-the-unix-only-symlink-and-path-tests-windows-twins.md), the tests of the same guards
