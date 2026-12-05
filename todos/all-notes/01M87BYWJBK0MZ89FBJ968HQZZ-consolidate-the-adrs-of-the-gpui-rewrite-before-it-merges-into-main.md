---
title: "Consolidate the ADRs of the GPUI rewrite before it merges into main"
kind: docs
component: project
origin: request
tags: [gpui-rewrite]
---
# Consolidate the ADRs of the GPUI rewrite before it merges into main

Before the `gpui-rewrite` branch is merged into `main` and pushed, the
ADRs the rewrite created or changed are to describe the final decisions,
merged where they share a subject and numbered without gaps. Jakob asked
for this on 2026-11-24. Until the branch is on the remote, none of these
ADRs is published, so they can still be rewritten, merged, renumbered or
dropped instead of only gaining status links.

## Done on 2026-11-27

Jakob asked for the consolidation to run now, with deleting allowed. The
67 ADRs from 73 on were merged into 43, overridden and stale content was
removed or rewritten against the code, and the 43 were renumbered 73 to
115. Every reference in the repository was rewritten: links, file
names, `ADR <n>` mentions in code, docs, todos and the changelog, and
markdown anchors. The commit that did it carries the map from old to
new numbers.

The 49 ADRs before 73 that the branch changed in place were checked on
2026-11-27 against the merged ADRs and the code. Four needed a change:
ADR 59 (the mascot is drawn when the launcher opens, ADR 81), ADR 70 and
ADR 2 (amended by ADRs 73 and 74, not superseded), and ADR 86's link to
ADR 26 (the per-slot dispatcher stays).

## Done on 2026-11-29

The 47 ADRs from 73 on (ADRs 116 to 119 had come in since the first
pass) were read against each other and the code again. 11 were merged
into others, so 36 remain, renumbered 73 to 108 without gaps. Every
reference in this repository and in the `gpui-rewrite` worktree of
`../torchsnap-docs` was rewritten as before. The commit that did it
carries the map from old to new numbers.

Stale content was corrected against the code: the crate list and rules
table of ADR 73 (`torchsnap-ui-kit` was missing, the allowed
dependencies of the model, host-side and SQL rule crates were wrong),
the gadget API version (0.12, not 0.11), the tree text limit of ADR 78
(512 KiB), the settings item type `view` that does not exist, the
wasmtime version (51 now, the measurements stay at 49.0.5), the logging
WIT of ADR 84, the install location rules of ADR 79 and the title of the
command rule ADR (the program is resolved at each call, not once).
Provenance (plan names, package labels, commit hashes, who asked) was
removed from ADRs 73, 77, 82, 84, 85 and 102, and duplicate or wrong
status links were fixed.

The 49 ADRs before 73 that the branch changed in place were checked
against the merged ADRs and the code. ADR 53 gained its link to the
merged release ADR 80, ADR 59 lost a duplicate status line, and no other
change was needed.

## What remains

- ADRs added after 2026-11-29 get the same treatment before the merge.
- `../torchsnap-docs` refers to Torchsnap ADRs by number; its
  `gpui-rewrite` worktree was renumbered with the same map on
  2026-11-27 and again on 2026-11-29. Its other branches were not.

## Done when

- Every ADR added after 2026-11-27 is read against the others and merged
  or renumbered the same way.
- No reference to an ADR number names the wrong ADR, in this repository
  and in `../torchsnap-docs`.
