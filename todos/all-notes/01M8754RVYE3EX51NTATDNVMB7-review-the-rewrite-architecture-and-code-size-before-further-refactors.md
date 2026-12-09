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
Nothing was refactored before the review steps reported and Jakob decided.

Status 2026-12-09: the review is done and its refactors landed: the
layout rule (ADR 49, enforced by `crates/torchsnap-architecture`), the
core split into the crates of the root workspace (ADR 33), and the
gallery is gone from `crates/torchsnap-ui`. The question whether the
workspace has too many crates is settled too: the crate todos were
closed on the decided restructure (`e4c6eb2b2`, `a7a07aa7b`,
`b7885f83c`). One step is open: the windows' state and repeated
patterns ("Move the windows state and repeated patterns into shared
models and components"). The figures below are the review's of
2026-11-24 and are not kept current.

## Principle (Jakob, 2026-11-24, binding for every step and agent)

The aim is not fewer lines. Find and remove what bad architecture,
missing software design, duplication, grown code or ill-considered
decisions cost, for example core and app working against each other
where they could work together, without losing structure,
understandability or cleanliness. Concretely:

- A change is worth making when it removes a design flaw, a duplicate or
  a workaround, or makes the structure clearer. Lines saved are a result,
  never the goal.
- Do not compress code, merge unrelated things or remove helpful
  structure just to save lines.
- Where a surrounding component or structure has to change so that the
  parts fall into place cleanly, change it; do not work around it.
- A step's result is judged by structure, understandability and
  cleanliness first, then by size.
- A very large file is a reason to check whether the design around it
  is right or has grown tangled. Split or refactor it where that makes
  semantic or architectural sense, never only to make files smaller;
  where no better structure exists, the file stays as it is.

## Numbers (2026-11-24, corrected the same day)

Production code only: no tests, comments, blank lines, docs, todos,
assets, lockfiles or generated files. Test code includes modules
declared under a test cfg, such as the screenshot modules
(then `#[cfg(all(test, feature = "visual-tests"))]`, now `#[cfg(test)]`). The first count missed
those, and braces inside string literals ended some test modules early;
together it reported about 8 100 test lines as production code. The
corrected Rust figures come from `crate_lines.py` in the logbook's
`plans/archreview-scripts/`. The non-Rust lines are from the first
count.

- Before the rewrite (merge-base 20fb412a, 2026-11-15): about 35 400
  lines (Rust 21 549, of it `src-tauri` 17 670; TypeScript/JS 12 575).
- `gpui-rewrite` 9657fa5d: about 107 200 lines (Rust 105 288), about
  3.0 times.
- torchsnap-core 35 814, torchsnap-app 27 041, torchsnap-ui 14 158,
  gadget-ui 8 743, gadget-sdk 5 987 (was 641), torchsnap-platform 4 050,
  gadget-manifest 3 313, gadget-sql 1 522.
- torchsnap-app windows: launcher 5 947, settings 4 528, console 1 883,
  welcome 847, update 609; `shared` 3 938 (its `gadget_view`, 2 932, serves
  the launcher only). Between windows and core: adapters 2 462, models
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
  pin), a `Root` view per window, memory not measured for 0.11.
  Closed: no Kit dependency, patterns only (ADR 33); the report is kept
  here: [GPUI Kit review 2026-11-24](_assets/01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors/kit-review-2026-11-24.md).
- Split torchsnap-core into crates: the 19-module cycle rests on 9
  upward edges, each cut by moving code inside the crate; 14 crates (or
  9) with core as facade; wasmtime, rusqlite and the update stack each
  end up in one crate.
- Find a lighter bridge: threading is the small part (about 300 lines);
  the weight is mirror types, repeated model call code and the settings
  echo protocol. Core on GPUI's executor saves little because core needs
  tokio. Keep and trim, estimated 600 to 900 lines. Done; the report is
  kept here: [Bridge review 2026-11-24](_assets/01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors/bridge-review-2026-11-24.md).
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

## Second wave: where the lines go (2026-11-24)

The first wave's savings were small (about 5 to 6 %), so a second wave
asked of each large block what its lines do and whether it needs that
size. Verdicts per sub-area: needed, oversized, duplicate, removable.
Savings are the agents' estimates.

| block | lines | needed | saving | report |
|---|---|---|---|---|
| core `wasm` (gadget runtime) | 11 608 | about 10 400 | about 850 (7 %), of it 544 in `wasm/logging/`, the old log system nobody reads | [size-review-wasm-2026-11-24.md](_assets/01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors/size-review-wasm-2026-11-24.md) |
| gadget platform crates (gadget-ui, gadget-sdk, gadget-manifest, gadget-sql) | about 19 560 | about 15 700 | about 1 500 (8 %): WIT mirror macro, one effect table instead of four, builders wrapping node structs, icons resolved in the validator, SDK fakes, one vocabulary source | [size-review-gadgetplatform-2026-11-24.md](_assets/01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors/size-review-gadgetplatform-2026-11-24.md) |
| launcher window and `shared` | 9 885 | 9 053 | about 215 new (2 %); a render split into panels moves about 570 lines and saves none | [size-review-launcher-2026-11-24.md](_assets/01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors/size-review-launcher-2026-11-24.md) |
| torchsnap-ui and the other windows | 22 025 | 17 294 | about 650 to 780 (3 %): a text component, flex helpers, switch row, permission list, merged duplicates, unused `Checkbox` | [size-review-components-2026-11-24.md](_assets/01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors/size-review-components-2026-11-24.md) |

Findings that answer Jakob's questions:

- The gadget views are already props-in components
  (`shared/gadget_view`); the launcher's `view.rs` draws nothing (it is
  the view session's state machine), and `mod.rs` holds 571 lines of
  composition that read `Launcher` fields. The weak spot is
  `ViewSurface` (22 props, a 272-line `render`).
- The windows already compose torchsnap-ui components and keep state in
  models; hand-built element code is about 17 % of their lines. What is
  missing is a middle layer: a text component for the 81 hand-built
  size, line height and colour triples, flex helpers, a switch row and a
  settings page frame.
- A finer, React-like split does not let more of GPUI Kit fit: the look
  overrides come from our tokens and the shared `Accessible`, not from
  how components are cut.
- The gadget SDK's size is not its public API: author wrappers about
  1 040 lines, plumbing about 2 600, test fakes 2 310. The string-kind
  wire table of ADR 0026 drives about 4 500 lines of the platform and
  keeps the format additive.

Both waves together: about 8 700 to 9 800 production lines, 8 to 9 %
of the code. The size is mostly the job the code does; the clear
removals are the old log system and a few duplicates.

## Decisions

- 2026-11-24, Jakob: layout and the core cuts are to be done for sure. Order as suggested above; how agents, tests and review run for mechanical refactors is open (asqr 01M8797GMDR7XCYRGBMVE8P741, lead proposes sonnet or haiku, no plan review, `cargo check` per commit, full gates per batch).
- 2026-11-24, Jakob: a second analysis wave on the large blocks (wasm, the gadget platform crates, the launcher with its gadget view, component structure of torchsnap-ui and the windows) runs.
- 2026-11-24, Jakob: no GPUI Kit (ADR 33); the Kit step todo is closed.
- 2026-11-24, Jakob: mechanical refactors (the core cuts, crate moves, gallery, helpers, bridge round, welcome and update) run lean: sonnet for steps with decisions, haiku for pure moves with an exact recipe, no plan review, a short what-goes-where list the lead approves, `cargo check` and clippy per commit, the touched crates' tests per step, full gates once per batch, review of the non-moved hunks only (`git diff --color-moved`), no coverage or mutants for moved code (new code gets tests).
- 2026-11-24, Jakob: layout fixes get no initial multi-model plan review, but after the implementation at least an opus review against written criteria: the layout engine sizes everything, nothing got more complicated than before, and where a surrounding component or structure had to be refactored for things to fall into place cleanly and compactly, that refactoring was done. The implementation brief carries the same criteria.
- 2026-11-24, Jakob: prefers smaller files over very large ones, as a preference and not a fixed rule: split a file where that makes semantic or architectural sense; a long file is often a sign that the architecture wants a refactor, which is then done when it makes the code better; never split only to make files smaller; components get a sensible file structure (not one file per component); the gadget view is split into separate files.

