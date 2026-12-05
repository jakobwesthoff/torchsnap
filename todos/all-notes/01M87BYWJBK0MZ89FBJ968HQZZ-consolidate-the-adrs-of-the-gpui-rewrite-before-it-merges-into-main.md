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
ADR 59 (the mascot is drawn when the launcher opens, ADR 91), ADR 70 and
ADR 2 (amended by ADRs 73 and 74, not superseded), and ADR 88's link to
ADR 26 (the per-slot dispatcher stays).

## What remains

- ADRs added after 2026-11-27 get the same treatment before the merge.
- `../torchsnap-docs` refers to Torchsnap ADRs by number; its
  `gpui-rewrite` worktree was renumbered with the same map on
  2026-11-27. Its other branches were not.

## Done when

- Every ADR added after 2026-11-27 is read against the others and merged
  or renumbered the same way.
- No reference to an ADR number names the wrong ADR, in this repository
  and in `../torchsnap-docs`.
