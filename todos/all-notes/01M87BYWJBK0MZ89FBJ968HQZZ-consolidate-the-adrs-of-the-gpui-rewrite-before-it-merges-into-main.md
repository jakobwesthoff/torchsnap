---
title: "Consolidate the ADRs of the GPUI rewrite before it merges into main"
kind: docs
component: project
origin: request
tags: [gpui-rewrite]
---
# Consolidate the ADRs of the GPUI rewrite before it merges into main

Before the `gpui-rewrite` branch is merged into `main` and pushed, go
through every ADR the rewrite created or changed and analyse them
semantically as a whole: which can be merged, which contradict or
supersede each other, which record steps rather than lasting decisions.
Jakob asked for this on 2026-11-24. Until the branch is on the remote,
none of these ADRs is published, so they can still be rewritten,
merged, renumbered or dropped instead of only gaining status links.

## Scope

On 2026-11-24 (`gpui-rewrite` at 83e1313d, merge base with `main`
20fb412a): 59 ADRs added (73 to 131) and 49 older ones changed. List
them with `git diff --name-status 20fb412a..gpui-rewrite -- docs/adr`.

ADRs 0073, 0083, 0098, 0102, 0106, 0127, 0132 and 0133 cite the old place
of the architecture test, `crates/torchsnap-app/tests/architecture/`. The
test lives in `crates/torchsnap-architecture/tests/architecture/`; fix the
paths in the consolidation.

## Done when

- Every added ADR has been read against the others and the code; ADRs
  on one subject are merged into one where that reads better, and
  amendment chains that only exist because of the rewrite's step order
  are folded into the ADR they amend.
- Changes to ADRs that exist on `main` (before 73) are checked: their
  status links and in-place edits still say what holds.
- Every reference to a renumbered or removed ADR is updated (`rg` for
  "ADR <n>" and the file names in code, docs, todos, the changelog and
  `../torchsnap-docs`).
- Docs state the decisions, not their history (the `validated-docs`
  skill); each claim is checked against the code.
- Jakob has seen the proposed consolidation before it is applied.

Do this as the last step before the merge into `main`, after the
architecture review's refactors, so the ADRs describe the final state.
