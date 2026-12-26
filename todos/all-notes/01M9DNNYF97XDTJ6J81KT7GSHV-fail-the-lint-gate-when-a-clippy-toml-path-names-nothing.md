---
title: "Fail the lint gate when a clippy.toml path names nothing"
kind: improvement
component: project
origin: implementation
tags: [tooling, testing]
---
# Fail the lint gate when a clippy.toml path names nothing

The `disallowed-methods`, `disallowed-macros` and `disallowed-types`
entries in `crates/torchsnap-app/clippy.toml`,
`crates/torchsnap-ui/clippy.toml`,
`crates/torchsnap-platform/clippy.toml` and
`crates/torchsnap-clipboard/clippy.toml` name items by path. When a path
no longer resolves, clippy (0.1.100 here) ignores the entry without a
warning, and the ban is off. Seen during the crate merges of 2026-12-09:
after `torchsnap-core` and the merged crates went away, the old paths
in `torchsnap-app/clippy.toml` would have kept `just lint` green while
banning nothing. The merge agent checked each rewritten path by hand
with a deliberate use; nothing checks them afterwards. Jakob asked for
this todo on 2026-12-09.

## Why it matters

The `disallowed-types` list of the app carries the ADR 0033 rule that
only `adapters/` may name a core handle (`GadgetHost`,
`FileSettingsStore`, `IconCache` and others). Moving one of these types
or its module silently drops that rule.

## Approach

1. First check what clippy itself offers: newer clippy releases may
   warn about an unresolved path in these lists (with an opt-out key per
   entry). If the pinned toolchain has it and it is only off by
   default, turning it on is the whole fix.
2. Otherwise, a check that uses every listed path once and expects
   clippy to report each of them. It cannot live in the crates
   themselves, since the uses would fail `just lint`; it needs its own
   clippy run over a planted file or a small fixture per crate, in
   `test-tools` or a lint recipe. Keep it to one script that reads the
   four `clippy.toml` files, so a new entry is covered without
   touching the check.

## Relations

- Relates to: [Ban terminal prints in one place instead of four clippy.toml files and an architecture rule](01M8MKS3TWYGM2CDMKFM6EE1RV-ban-terminal-prints-in-one-place-instead-of-four-clippy-toml-files-and.md)
