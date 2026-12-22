---
title: "Keep the built-gadget tests to what crosses the host boundary and leave gadget answers to the gadgets' tests"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing]
---
# Keep the built-gadget tests to what crosses the host boundary and leave gadget answers to the gadgets' tests

`crates/torchsnap-gadget-runtime/tests/bundled_gadget_wasm.rs` runs the five bundled gadgets as built components through the host's bridge. Part of it checks what only the real component can show: the settings page a component carries, the prefix table, the frecency keys the host records. Another part pins each gadget's answer to a search as the `Debug` text of whole rows, including labels, icons, scores and highlight offsets, which the gadgets' own tests in `gadgets/<id>/src/tests.rs` already check against the SDK harness. A change of a label in a gadget then fails a host crate's test with a 400-character string to paste.

## Finding

The file (1454 lines, 26 tests, 2.9 s summed in the lead's gate log of 2026-11-29 20:04; it needs `just build-gadgets stage-bundled-gadgets` before the root tests, see todo `01M8MK3QBJFZ54YENSRQD8BKVE`). Its header: "The search tests pin what each gadget answers to a search, so a change to how an answer travels from the component shows as a changed row."

Tests that pin a gadget's own logic, each with the gadget test that covers the same behaviour:

- `open_url_answers_a_known_site_with_its_title` (line 1058) and `open_url_hides_an_unreachable_bare_domain_and_keeps_a_typed_one` (1072): full `Debug` rows with `EntryActions { primary: Some(Action { label: Some("Open in Browser"), ... }) ... }`. In `gadgets/app-torchsnap-open-url/src/tests.rs`: `a_site_the_host_knows_shows_its_title_and_favicon`, `an_unreachable_bare_domain_is_suppressed`, `an_unreachable_site_with_a_typed_scheme_still_gets_a_row`.
- `bangs_answers_a_bang_from_its_database` (1106): one row of about 600 characters with fourteen highlight offsets. In `gadgets/app-torchsnap-bangs/src/tests.rs`: `a_bang_query_answers_the_resolved_url_as_a_row` and the import tests from line 63.
- `the_emoji_picker_view_shows_pizza_first_in_a_grid` (895): the first cell's text `🍕 | :pizza: | [] | Primary Some("Copy to Clipboard") {"Copy":"🍕"} / ...`, the grid's `min_cell_width` 64 and the caption. In `gadgets/app-torchsnap-emoji-picker/src/tests.rs`: the "pizza" cases around line 692.
- `the_calculator_view_lists_the_history_newest_first_with_its_actions` (819) against the calculator's history tests in `gadgets/app-torchsnap-calculator/src/tests.rs`.

Tests that check what only the real component and the real provisioning can show, which the proposal keeps: the `*_carries_the_page_its_manifest_declares` tests, `the_bundled_prefix_table_equals_what_every_bundled_gadget_describes`, `every_bundled_gadget_has_a_search_pin`, `the_emoji_picker_view_lists_the_recent_emoji_in_frecency_order` (the host's `view:picker:<emoji>` key), `the_primary_action_of_an_emoji_cell_copies_the_emoji_and_dismisses` (the clipboard cap writes), `awake_enables_without_a_keep_awake_backend_and_says_so_when_asked_to_start`, the stats and settings-action tests.

## Why it is worth less than it costs

The case the row pins serve is "an answer changes on its way from the component to the host". The bridge's own tests (`bridge_tests.rs`, 7492 lines) and the WIT conversion tests check that path with fixture components whose answers the test controls. What the bundled rows add on top is a second copy of each gadget's current wording and scoring, held in a host crate. A gadget change (a label, an icon, a score) breaks a test outside the gadget's workspace, and the fix is to paste the new `Debug` string.

The counter-argument, which I weigh as real: the gadgets' tests run against the SDK's fakes, not the host. If a fake drifts from the host (todo `01M83VEYJ9GV4D52BEQA1EZ3EE` lists such drift for filesystem patterns and code prefixes), only a test like these sees the real answer. That argues for one real search per gadget, not for the full row text.

## Proposal

Per gadget keep one search test that checks the row through the real bridge on the fields the host reads (title, the primary action's command, that an icon is present), not the whole `Debug` text. Drop the label, highlight-offset and score parts of the expected strings, and drop `open_url_hides_an_unreachable_bare_domain_and_keeps_a_typed_one` and the grid-geometry part of the emoji test as covered in the gadgets' workspaces. Keep the page, prefix, frecency, clipboard and settings tests as they are.

What would be lost: a host-side signal when a gadget's wording or scoring changes. That signal belongs to the gadget's own tests.

## Effort and risk

Small: about five tests trimmed or removed in one file. No product code. Check that `just test-workspace` still fails when a bundled gadget stops answering a search at all.

## To assess

- Is the full-row pin a deliberate guard for the release (the bundled gadgets as shipped), or a convenience of when the file was written?
- Should the remaining search tests compare fields instead of `Debug` text in general, so a new field on the entry type does not break them?

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.

## Relations

- Relates to: [Let the tests of the built gadgets fail without a build instead of skipping behind a switch](01M8MK3QBJFZ54YENSRQD8BKVE-let-the-tests-of-the-built-gadgets-fail-without-a-build-instead-of.md)

Found by Opus in the review of 2026-11-29 (tests).
