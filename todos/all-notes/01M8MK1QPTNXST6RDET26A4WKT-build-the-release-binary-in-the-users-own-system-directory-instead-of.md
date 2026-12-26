---
title: "Build the release binary in the user's own system directory instead of guarding a shared one"
kind: improvement
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, security, tooling, macos]
---
# Build the release binary in the user's own system directory instead of guarding a shared one

`just bundle` builds the release binary in `/private/tmp/torchsnap-release-<uid>-<hash>`, a name any local account can predict in a world-writable directory. To make that safe, `tools/private-dir` walks every ancestor of the directory and checks owners, modes and links before cargo may build there. macOS already gives every user a directory outside `$HOME` that only that user can enter. Building there needs no guard.

## Finding

- `just/macos.just`, recipe `bundle`: the binary is built outside `$HOME` so that no path below the home directory lands in the binary (the Metal shader compile and build scripts embed working paths; `--remap-path-prefix` and `tools/verify-bundle --check-paths` deal with the rest). The default is below `/private/tmp`, and the recipe then calls `tools/private-dir "$target_dir"`.
- `tools/private-dir` (160 lines) creates the directory with mode 0700 or accepts an existing one only when it is a real directory owned by the user without group or other write bits, and checks "every ancestor as well, walking from `/`" for owner, write bits and the sticky bit, once over the given path and once over the resolved one. `tools/tests/test_private_dir.py` has 229 lines.
- `just/maintenance.just:20` repeats the path formula to remove the directory.
- The recipe comment notes a second cost of the location: "`/private/tmp` is emptied by the system from time to time, and the next release build then compiles everything again."
- The repository already uses the per-user alternative elsewhere: `just/workspace.just` puts a lock file into `$(getconf DARWIN_USER_TEMP_DIR)`, and `tools/test-instance-socket` reads the same value.

## Why it is worth less than it costs

The threat is real in principle: another account on the build machine creates the predictable directory first and swaps a library before it is packed. The build machine is the maintainer's own Mac. The protection is worth keeping, but it is built the hard way: choose a shared place, then prove by a walk over the path that nobody else can touch it. `getconf DARWIN_USER_CACHE_DIR` (and `DARWIN_USER_TEMP_DIR`) name a directory under `/var/folders/` that the system creates per user with mode 0700. It is outside `$HOME`, nobody else can create anything in it, and the cache variant is not emptied on a schedule, so the full recompiles after a cleanup go away too.

## Proposal

Default `target_dir` to `"$(getconf DARWIN_USER_CACHE_DIR)torchsnap-release-<hash>"`. Delete `tools/private-dir` and its tests. Keep the check that an overriding `TORCHSNAP_RELEASE_TARGET_DIR` is outside `$HOME`; a maintainer who overrides the directory is responsible for it. Use the same expression in `just/maintenance.just`.

What would be lost: the guard for an overridden directory, and a path in the binary that looks the same on every machine. The `/var/folders/<xx>/<random>/C/` path contains a per-user random component instead of a user name; `tools/verify-bundle --check-paths` and `packaging/macos/path-allowlist.txt` have to accept or remap it (`--remap-path-prefix` for the target directory is the clean way).

## Effort and risk

Small. `just/macos.just`, `just/maintenance.just`, the path allowlist or one more remap, `docs/development.md` (it names the directory) and `docs/releasing.md`, "Releasing". One release rehearsal to see that `verify-bundle --check-paths` passes. Do it outside a release window.

## To assess

- Does any embedded path from the new location reach the binary that the remap cannot remove?
- Is `TORCHSNAP_RELEASE_TARGET_DIR` still needed as an override at all (`TORCHSNAP_RELEASE_CACHE` and the release recipe tests use it)?

Found by Fable in the review of 2026-11-29 (simplification).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small. Mac-only, outside a release window.
- Holds. `TORCHSNAP_RELEASE_CACHE` is the download cache and unrelated; only `TORCHSNAP_RELEASE_TARGET_DIR` matters. Also changes `tools/tests/test_bundle_recipe.py`.
- Needs one release rehearsal on the Mac for `verify-bundle --check-paths` with the new path (remap the target directory).
