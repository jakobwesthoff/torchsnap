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

## Numbers (2026-11-24, corrected the same day)

Production code only: no tests, comments, blank lines, docs, todos,
assets, lockfiles or generated files. Test code includes modules
declared under a test cfg, such as the screenshot modules
(`#[cfg(all(test, feature = "visual-tests"))]`). The first count missed
those and reported about 7 900 test lines as production code. The
corrected Rust figures come from `crate_lines.py` in the logbook's
`plans/archreview-scripts/`. The non-Rust lines are from the first
count.

- Before the rewrite (merge-base 20fb412a, 2026-11-15): about 35 400
  lines (Rust 21 549, of it `src-tauri` 17 670; TypeScript/JS 12 575).
- `gpui-rewrite` 758b2672: about 107 400 lines (Rust 105 499), about
  3.0 times.
- torchsnap-core 35 814, torchsnap-app 27 041, torchsnap-ui 14 158,
  gadget-ui 8 743, gadget-sdk 5 987 (was 641), torchsnap-platform 4 050,
  gadget-manifest 3 524, gadget-sql 1 522.
- torchsnap-app windows: launcher 5 947, settings 4 528, console 1 883,
  welcome 847, update 609; `shared` 3 938 (its `gadget_view` serves the
  launcher only). Between windows and core: adapters 2 462, models
  1 956, ports 488, bridge 451.
- torchsnap-ui: controls 3 223, gallery 1 888, text 1 621, layout 1 603,
  scroll 1 104, svg_policy 874, list 696, overlay 590.
- torchsnap-core has about 161 000 Rust lines in all, tests included.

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

## Review results (2026-11-24)

Each step todo carries a Findings section and its full report as an
asset. In short:

- Let the layout engine size every view element: 18 violations in three
  chains (gadget detail, split above cap, launcher card room), plus
  image and scroll caps and two small sites; all known sites still
  there. The rule can be enforced by architecture-test patterns with an
  allowlist.
- Weigh GPUI Kit: no wholesale adoption. About 3 400 library lines could
  build on Kit (text field, select, slider, scrollbar, popover, tooltip,
  modal), estimated net 2 000 to 2 500 lines; nothing in the windows.
  Costs: Kit's exact weekly gpui-pre pins (416 Zed commits past our
  pin), a `Root` view per window, memory not measured for 0.11. A small
  spike (build check, `gpui-base` memory, six render tests) decides it.
- Split torchsnap-core into crates: the 19-module cycle rests on 9
  upward edges, each cut by moving code inside the crate; 14 crates (or
  9) with core as facade; wasmtime, rusqlite and the update stack each
  end up in one crate.
- Find a lighter bridge: threading is the small part (about 300 lines);
  the weight is mirror types, repeated model call code and the settings
  echo protocol. Core on GPUI's executor saves little because core needs
  tokio. Keep and trim, estimated 600 to 900 lines.
- Move the windows state and repeated patterns: repetition is about
  1 450 lines (640 of them test code); only the launcher needs a model;
  update and welcome can shrink to about 450 and 650 lines.
- Reduce the gallery: only the visual tests use it; the example window
  can go and the stories can move into the tests, about 2 000 lines out
  of the library's production code.

Lead's assessment: the volume (about 3 times) comes mostly from what the
rewrite does and from thorough structure; the agents' savings add up to
about 5 500 to 6 500 production lines (estimates, overlaps not
removed). The real problems are the layout rule breaks and the core
cycle, not the line count.

Suggested order, for Jakob to decide: first the cheap and independent
work (the nine core cuts inside one crate, the layout enforcement with
the detail and split chains, the gallery move, the screenshot test
helper); then the bridge and windows trims; the Kit spike before any
work on torchsnap-ui components; then the core crate extraction from the
leaves up, and the launcher card chain with the launcher model last.
