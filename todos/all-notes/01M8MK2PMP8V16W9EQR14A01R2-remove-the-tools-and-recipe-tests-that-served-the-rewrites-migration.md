---
title: "Remove the tools and recipe tests that served the rewrite's migration and its one-time measurements"
kind: chore
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, tooling]
---
# Remove the tools and recipe tests that served the rewrite's migration and its one-time measurements

Several scripts under `tools/` and tests under `tools/tests/` were written for one step of the GPUI rewrite: a line count for the gadget UI plan, a memory comparison per window, and checks that Tauri and bun are gone from the recipes. Those steps are done. The files still run in `just test-tools` and still have to be kept working.

## Finding

- `tools/count-gadget-ui-code` (97 lines) with `tools/tests/test_count_gadget_ui_code.py`: "the measure the conversion to layout primitives reports before and after (docs/spec/gadget-ui-plan.md, steps 1.1 and 4.4)". No recipe calls it; only the plan names it, and the plan has the number it reports.
- `tools/bench-memory-windows` (228 lines): memory per window of the GPUI build, a QA step of the rewrite (its profile directories are named `ts-qa3.*`). No recipe in `just/` calls it. `tools/png-check` (146 lines, a hand-written PNG reader for five colour types) exists only for its `--check-pixels` option, with `tools/tests/test_png_check.py` (283 lines).
- `tools/tests/test_cutover_recipes.py` (618 lines): "static checks of the recipes, the CI workflow and the benchmark tools after the Tauri host and bun left the repository". It reads the recipe texts with regular expressions. Part of it pins absences that cannot come back by accident (`test_no_recipe_file_names_tauri_bun_or_a_gpui_twin`, `test_no_tool_is_a_bun_script`, `test_the_tauri_plist_check_is_gone`, `test_there_is_no_bun_and_no_tauri`, `test_it_leaves_no_frontend_outputs`, `test_no_recipe_refers_to_the_removed_icon_pipeline`, `test_memsnap_describes_no_webkit_children`, `test_bench_memory_has_no_stage_gadgets_flag_since_the_build_stages`); the rest pins the wording of recipes (`test_the_gadget_clippy_recipe_keeps_its_command`).
- `just/rewrite.just` holds the quality gates of the root workspace. Its name is the migration's; its header still explains itself as "the GPUI build of Torchsnap".

## Why it is worth less than it costs

A one-time measurement tool has no second run to wait for. A test that says "no recipe names Tauri" guarded the cutover while both builds lived side by side; now nobody can reintroduce Tauri by a slip. Tests that compare a recipe's text with a pattern fail on every legitimate edit of that recipe and prove nothing about what the recipe does. The cost is small per file and adds up in `just test-tools`, in reading time, and in edits that have to satisfy a text pattern.

## Proposal

- Delete `tools/count-gadget-ui-code` and its test, and reword the sentence in `docs/spec/gadget-ui-plan.md` (line 37) that names the tool. This is unblocked: commit `fcc6a9e46` wrote the phase 4 number into the plan.
- Delete `tools/bench-memory-windows`, `tools/png-check` and its test, unless the per-window measurement is going to be repeated for a release; then give it a recipe.
- Cut `test_cutover_recipes.py` down to the checks that guard something that can still break (the order "stage gadgets before the build", the deployment target source, the licence files in the bundle) and delete the absence checks. The tests pair may have a view on the rest.
- Rename `just/rewrite.just` to `just/workspace.just` and reword its header.

What would be lost: the ability to repeat the two measurements without writing the script again; git history keeps them.

## Effort and risk

Small. `just test-tools` must still pass; `docs/spec/gadget-ui-plan.md` names the count tool.

## To assess

- Is the memory-per-window measurement part of the release checklist (`Verify parity, accessibility and memory before the GPUI release`)? Then it stays until that todo closes.
- `tools/tests/test_doctor_coverage.py` (785 lines) is a heuristic shell reader that checks `just doctor` (166 lines) lists every program `just fullcycle` starts. Its own doc lists what it misses. Worth the same question, but it guards something that does break; left for the tests pair.

The tests pair filed the test files of this finding on their own (see Relations); for `test_cutover_recipes.py` their todos carry the detail, and this one keeps the tools and the recipe file name.

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: small.
- Holds, with a conflict the todo misses: `tools/bench-memory-windows` and `tools/png-check` are planned to be extended by the open todo `01M7H1W2BG` (build the GPUI app on Linux), and the release checklist todo on memory names the measurement. Keep those two until that is settled; delete `count-gadget-ui-code` (its number is in the plan since `fcc6a9e46`, so nothing waits) and rename `just/rewrite.just`.

## Found in the check of 2026-11-29 (verify batch 02)

`bench-memory-windows` is the only caller of `png-check`, and the open todo 01M7H1W2BG (build the GPUI app on Linux) plans to extend both tools and `test_png_check.py`; deleting them conflicts with it.

## Relations

- Relates to: [Remove the tests that only check a removed thing stays removed](01M8MJTA2SAR17T0DH7HM6P6SZ-remove-the-tests-that-only-check-a-removed-thing-stays-removed.md)
- Relates to: [Drop the tool tests that repeat the text of a recipe or a workflow file](01M8MJVCWRFEPEMEW0D6A00WVQ-drop-the-tool-tests-that-repeat-the-text-of-a-recipe-or-a-workflow-file.md)
- Relates to: [Drop the shell-command walker that checks just doctor against everything fullcycle calls](01M8MK41EEX8XDJEZM8NWZDWVJ-drop-the-shell-command-walker-that-checks-just-doctor-against.md)

Found by Fable in the review of 2026-11-29 (simplification).
