---
title: "Refuse a release build directory in the shared /tmp that another user created"
kind: bug
component: project
impact: high
origin: review
tags: [gpui-rewrite, security, tooling, macos]
---
# Refuse a release build directory in the shared /tmp that another user created

Found on 2026-11-17 by an opus security review of the socket directory work (finding A1, rewrite logbook `plans/rw-socketdir-opus-review.md`), read in the code, not reproduced. `just bundle` builds the release binary in `/private/tmp/torchsnap-release-<uid>-<sha1(checkout)[:8]>`, a name another local account can predict, and never checks who owns the directory.

## Problem

`just/bundle.just` (around line 58; the comment around line 48 says the system empties `/private/tmp` from time to time) and `README.md` (around line 127). Another account can create the directory first with mode 0777, or again after the system emptied `/private/tmp`. Cargo then builds into a directory that account controls, which can replace `release/torchsnap` or a dependency's `.rlib` before `tools/bundle-app` packs the bundle: foreign code in a signed release.

## Suggested fix

Before `cargo build`: `mkdir -m 700 "$target_dir" 2>/dev/null || true`, then refuse to build unless the path is not a symlink, `stat -f %u` equals `id -u` and `stat -f %Lp` is `700`. The sticky `/private/tmp` keeps that state for the build. Alternatively build below `$(getconf DARWIN_USER_TEMP_DIR)`, if the path checks of `tools/verify-bundle --check-paths` allow it.

## Test

A tools test with a pre-created 0777 directory (or one owned by a fake other uid through a shim) makes the recipe refuse before cargo runs.
