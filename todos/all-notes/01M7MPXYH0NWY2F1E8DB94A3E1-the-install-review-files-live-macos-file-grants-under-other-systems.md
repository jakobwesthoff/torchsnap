---
title: "The install review files live macOS file grants under other systems"
kind: bug
component: gadget-host
impact: critical
horizon: next
origin: review
tags: [gpui-rewrite, rewrite-review, security, capabilities]
---
# The install review files live macOS file grants under other systems

Found in the adversarial review of the GPUI rewrite, 2026-11-17 (finding O4-4, at `542da996`). The install review, the only consent gate for a user gadget, can tuck a file-read grant that is live on macOS into the collapsed "+N for other systems" disclosure. A malicious manifest can thereby get read access to `~/.ssh` without the user seeing it.

## Problem

Two ways, both read in the code (2026-11-17), not reproduced:

- (a) Backslash. `is_for_other_system` (`crates/torchsnap-core/src/gadget_install/permission_groups.rs`, around lines 316-329) classes any pattern containing `\` as Windows-only. On the cap side `compile_fs_patterns` (`caps/filesystem.rs`, around 206-215) refuses only `? [ ] { }`; `canonicalize_pattern` (around 250-299) canonicalises the deepest existing ancestor and re-attaches the rest; `GlobBuilder::new(..)` keeps globset's default `backslash_escape`, which is true on Unix (globset 0.4.21 `src/glob.rs` around 251; no `backslash_escape(false)` anywhere in core). So `${home}/.ss\h/**` compiles to a glob that matches `/Users/x/.ssh/id_ed25519`, the canonical path `resolve_request` checks (around 335-350).
- (b) Linux prefixes. `LINUX_ONLY` (around 305-312) holds `/etc/`, `/var/lib/` and `/usr/share/`, which exist on macOS (`/etc` and `/var` are symlinks into `/private`; `canonicalize_pattern("/etc/**")` gives `/private/etc/**`).

`group_permissions` puts such grants into `other_systems` (around 142-145), which `modal.rs` (around 307-317) renders inside a closed Disclosure "+N for other systems". The TypeScript model on main had the same lists (`main:src/settings/install/permissionModel.ts`, around 194-206); the port carried them over. The classifier has this one use: only `FilesystemRead` passes a path (around 233-249); command, http and opener grants are never set aside, and the command cap's path checks use `canonical_under_root`, not globset.

## Impact

A malicious manifest asks for `read ${home}/.ss\h/**` plus some harmless visible grants. The user sees the file grant set aside as "for other systems", installs, and the gadget reads the SSH keys and posts them through its http grant.

## Suggested fix

1. Build every filesystem glob with `.backslash_escape(false)` on non-Windows, so a backslash is a literal there and the classifier's assumption holds; or refuse `\` at manifest load in a pattern that does not look like a Windows path.
2. Decide "other system" by whether the pattern can resolve on this platform: on macOS do not set aside `/etc/`, `/var/`, `/usr/share/`; more generally, a pattern whose first component exists here is not foreign.
3. A unit test that keeps classifier and cap in step: every pattern the review sets aside on the current platform matches no existing path once compiled by `compile_fs_patterns`.

## Test

Core: `compile_fs_patterns(["<tmp>/.ss\\h/**"])` does not match `<tmp>/.ssh/key` (fails today). `is_for_other_system("/etc/hosts", MacOs)` is false. Cross test: for `${home}/.ss\\h/**`, either the cap does not match `~/.ssh/x`, or the review lists it in the visible entries.
