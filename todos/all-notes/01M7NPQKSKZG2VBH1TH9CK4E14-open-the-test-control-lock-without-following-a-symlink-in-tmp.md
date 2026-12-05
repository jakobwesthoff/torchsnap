---
title: "Open the test-control lock without following a symlink in /tmp"
kind: bug
component: project
impact: low
origin: review
tags: [gpui-rewrite, security, tooling, testing]
---
# Open the test-control lock without following a symlink in /tmp

Found on 2026-11-17 by an opus security review of the socket directory work (finding A2, rewrite logbook `plans/rw-socketdir-opus-review.md`), read in the code. `tools/with-lock` (around lines 87 and 91-92, used by `just test-control` in `just/rewrite.just` around line 97) opens `/tmp/torchsnap-test-control.flock` with `O_RDWR|O_CREAT` and mode 0666, which follows a symlink, then truncates the file and writes its pid.

## Impact

Another local account can plant that name as a symlink to any file the developer can write, and `just test-control` truncates that file; or it creates the lock file itself and holds the flock, so `just test-control` waits forever.

## Suggested fix

Open with `O_NOFOLLOW` and mode 0600 and check `fstat` `st_uid == getuid()`; or move the lock into `$(getconf DARWIN_USER_TEMP_DIR)`, since it only serialises one user's worktrees.

## Test

A tools test: a symlink at the lock path makes `with-lock` refuse without touching the target.
