---
title: "Review the rewrite architecture and code size before further refactors"
kind: plan
component: project
origin: discussion
tags: [gpui-rewrite, migration]
---
# Review the rewrite architecture and code size before further refactors

On 2026-11-24 Jakob questioned how much code the GPUI rewrite needs and
whether its architecture is unfavourable. This plan holds the review and
the decisions it leads to; each question is a step todo that points here.
Nothing is refactored before the review steps report and Jakob decides.

## Numbers (2026-11-24)

Production code only (no tests, comments, blank lines, docs, todos,
assets, lockfiles, generated files), counted per file by a script over
`git archive` of both commits:

- Before the rewrite (merge-base 20fb412a, 2026-11-15): 35 568 lines
  (Rust 21 696, TypeScript/JS 12 575).
- `gpui-rewrite` c502661e: 115 283 lines (Rust 113 367), about 3.2 times.
- torchsnap-core 39 432 (the old `src-tauri` was 17 790), torchsnap-app
  30 696, torchsnap-ui 14 412, gadget-ui 8 739, gadget-sdk 6 490 (was
  919), torchsnap-platform 4 353, gadget-manifest 3 538, gadget-sql 1 522.
- torchsnap-app/windows 16 756: launcher 5 950, settings 4 527, console
  1 885, welcome 849, update 609. Adapters, models, bridge and ports
  between app and core about 5 600.
- torchsnap-ui: controls 3 411, gallery 1 888, text 1 621, layout 1 603,
  scroll 1 104, svg_policy 874, list 696, overlay 590.
- torchsnap-core also has about 99 000 test lines; 62 % of its 159 000
  lines are tests.

## What Jakob said (2026-11-24, paraphrased; verbatim in the logbook)

- We may build a lot ourselves that a maintained library could do, and
  pay for it with maintenance and our own bugs.
- Computing layout ourselves is wrong; the layout engine should do it.
  Make that a rule that applies now, is documented and is enforced, and
  find and fix the places that break it.
- The gallery is unusable as a tool (the window does not scroll and is
  too small); it seems to serve visual tests only.
- The windows hold much state and repeat much; that belongs in one
  reusable place.
- Splitting the core and the plugin platform into crates: agreed, for
  structure, separate tests and build speed; the exact cut follows the
  review.
- A lighter app/core bridge, possibly on GPUI's executor, but without
  coupling so tightly that leaving GPUI becomes impossible; staying on
  GPUI is the intent unless something absurd happens.
- Re-examine GPUI Kit: he expects a gain, also internally; components
  must look and behave close to ours (not identical, open to talk), and
  Kit parts may serve as building blocks.

## How the review works

Read-only and cheap: per-file line counts, module docs and public APIs,
targeted reads only where something looks off; no reading of every file.
Each step reports a list of replace / simplify / keep with effort, then
Jakob decides order and timing.

## Models (Jakob, 2026-11-24)

Most of the review is mechanical, well-structured work: haiku, at most
sonnet, does the counting, listing and reading of module heads; the lead
only structures the tasks, puts the results together and hands writing
(documents, todos) to sonnet agents again. Opus only where a step needs a
real architecture judgement, and only with a reason. Scripts do every
count.
