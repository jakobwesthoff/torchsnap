---
title: "Filesystem metadata runs I/O before path validation and swallows symlink-check errors"
kind: bug
component: gadget-host
impact: low
tags: [capabilities]
---
# Filesystem metadata runs I/O before path validation and swallows symlink-check errors

`FilesystemCap::metadata` makes a syscall on the raw request path before validating it, and it maps any failure of that syscall to "not a symlink". The result is a robustness and consistency gap at a permission-sensitive boundary, not a permission bypass.

## Problem
Read in the code, not reproduced; still so on R3's branch `rw-r3async`
(2026-11-20).

`FilesystemCap::metadata` starts with a `symlink_metadata` call
on the raw, still-unvalidated request path
(`FilesystemCap::metadata` in `crates/torchsnap-core/src/caps/filesystem.rs`,
around lines 225-231):

```rust
pub fn metadata(&self, path: &str) -> Result<FileMetadata, FilesystemError> {
    tokio::task::block_in_place(|| {
        let is_symlink = std::fs::symlink_metadata(path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);

        let canonical = resolve_request(&self.allowlist, path)?;
        ...
```

Three issues in that ordering:

1. **I/O before validation.** `validate_request_path` (inside
   `resolve_request`) is the designated gate for malformed input
   (empty, NUL, relative, traversal), yet a syscall on the
   gadget-supplied string happens first. The result is discarded
   when validation fails, so nothing leaks. The host's `read`
   (`gadgets/gadget-sdk/wit/deps/host/host.wit:438`) and `exists`
   (`host.wit:447`, a plain bool) paths validate *before* touching the filesystem,
   and this one silently deviates from that pattern.
2. **Swallowed error.** `unwrap_or(false)` maps any
   `symlink_metadata` failure (EACCES on a parent dir, I/O
   error) to "not a symlink", so callers can receive
   `is_symlink: false` for a path that actually is a symlink.
3. **Split-read inconsistency.** `is_symlink` describes the path
   at time T1 while `size`/`modified_unix_ms` come from the
   canonical target at time T2 (the `std::fs::metadata(&canonical)` call
   right after). A
   concurrent change between the two syscalls produces a
   `FileMetadata` that never existed. This is harmless for current
   consumers, but undocumented.

## Impact
No permission bypass. Wrong `is_symlink` values under permission
errors, and metadata assembled from two non-atomic reads. Mostly
a robustness and consistency cleanup at a permission-sensitive
boundary where the code should be boringly uniform.

## Suggested fix
Run `resolve_request` first, then compute `is_symlink`. A path
that fails validation or the allowlist then never reaches any
syscall. Propagate `symlink_metadata` errors as
`FilesystemError::Io` instead of defaulting to `false`, or
document why "unknown" collapses to `false`. Tests after the reorder: a
relative or `..` path returns `InvalidPath`, and an allowed symlink still
reports `is_symlink: true`.

## Also found by Fable

Added in the simplification review of 2026-11-29. No gadget of the repository calls `filesystem.metadata` (`rg 'filesystem::metadata' gadgets/<each gadget>/src` finds nothing; `filesystem::read` has one user, ZeroTier, and `filesystem::exists` one, awake). The bug described here sits in a function without a caller. Removing `metadata` from the WIT `filesystem` interface, the SDK and `FilesystemCap` (`crates/torchsnap-caps/src/filesystem.rs:247`) closes it without a fix; before 1.0 that is a hard cut ADR 96 allows. It can return, written against the allowlist first, when a gadget needs a file's size or kind.
