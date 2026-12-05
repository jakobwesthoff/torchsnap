---
title: "Move the fallback socket directory out of the shared /tmp"
kind: bug
component: platform
impact: low
origin: review
tags: [gpui-rewrite, rewrite-review, security, macos]
---
# Move the fallback socket directory out of the shared /tmp

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O4-5, at `542da996`). The fallback socket directory `/tmp/torchsnap-<uid>-<fnv(data_dir)>` has a name another local user can predict, in the shared sticky `/tmp`, and its check follows symlinks. Another account on the same Mac can stop Torchsnap from starting or point its sockets elsewhere.

## Problem

`crates/torchsnap-platform/src/macos/single_instance.rs`: `short_dir` (around lines 65-67) puts the name in `/tmp`; both inputs are public (the uid, and `/Users/<name>/Library/Application Support/app.torchsnap`). `prepare_dir` (around 129-159) on `AlreadyExists` runs `fs::metadata(dir)`, which follows a symlink, and checks only uid and mode. (a) Another user pre-creates the directory: `acquire_role` fails (around 485) and the app exits 1 ("cannot claim the single-instance endpoint", app `single_instance.rs` around 101-107). (b) Another user makes it a symlink to any 0700 directory the victim owns: the check passes, and the sockets and the control server's `.control-<pid>.tmp` directories are created inside the target. The control server's `rebind` after a missing file (`crates/torchsnap-core/src/control/mod.rs`, around 118-125) does not re-run `prepare_dir`. `/tmp` is used always with `TORCHSNAP_PROFILE_DIR`, for the endpoint when the user name exceeds 33 bytes, and for the control socket when it exceeds 17 bytes. The secondary in `exchange` (around 221-229) sends argv and cwd without checking the primary's peer uid. Read in the code (2026-11-17).

## Impact

Low: the peer uid checks keep another user from talking to the servers. A denial of start on long-name accounts, and sockets created where another user chose.

## Suggested fix

Use the per-user temp directory (`confstr(_CS_DARWIN_USER_TEMP_DIR)`, under `/var/folders/…/T/`, mode 0700) with a short directory name such as `ts-<8hex>`: with `torchsnap-<8hex>/control.sock` and the 24-byte reserve the path comes to about 104 bytes, one over the 103 limit, while `ts-<8hex>` stays near 95. Keep `/tmp` only as the fallback when the per-user path is too long. Check with `symlink_metadata` and refuse a symlink. Optionally check the primary's peer uid (`getpeereid`) in `exchange`.

## Test

`prepare_dir` on a symlink to an own 0700 directory errs; `socket_path` with a profile override lies below the per-user temp directory.
