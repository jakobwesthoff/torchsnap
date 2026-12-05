---
title: "Refuse result rows that break a rule as trees are refused instead of repairing them"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification, api-design, error-handling]
---
# Refuse result rows that break a rule as trees are refused instead of repairing them

A gadget's output passes the host's check under two regimes. A tree of primitives (a view, an inline view, stats) is refused whole for any broken rule, and its texts are `Line` and `Block` types that fail the strict decode when they do not fit. The rows of a search answer and of a catalog are repaired: the host cleans and cuts their texts, drops single rows, drops highlight offsets, cuts rows over the cap, and reports what it did as diagnostics. ADR 106 records this split on purpose. This todo proposes to end it and give rows the tree's regime.

## Finding

`gadgets/gadget-ui-host/src/rows.rs` (485 lines), the walk over rows:

- `Walker::line` (lines 189 to 203) cleans a text and cuts it to the line limit with a `TextCut` diagnostic, for titles, subtitles, keywords and action labels.
- `Walker::item` (392 to 484) drops a row with `KeyRejected`, `DuplicateKey`, `MissingProperty` (blank title) or `ActionTooLarge`.
- `Walker::offsets` (369 to 386) drops highlight offsets outside the text with `HighlightsDropped`.
- `validate_rows` (234 to 270) cuts the rows over `caps.items` with `ChildrenCut`.

The machinery that exists only because rows are repaired:

- `gadgets/gadget-ui-host/src/report.rs`: `DiagnosticKind` (7 kinds), `Diagnostic`, `Checked<T>` with `diagnostics` and `omitted`, `Diagnostics` with `MAX_DIAGNOSTICS = 16` (lines 137 to 206).
- `crates/torchsnap-gadget-runtime/src/ui_tree.rs`: `Converted::ui_records`, `UiRecordLimiter` and `REPAIR_RECORD_WINDOW` ("at most one repair record per window per gadget, so a gadget that answers every keystroke with the same repair does not fill the log", lines 55 to 85), `REPAIR_RECORD_PREFIX`, by which the bridge tells a repair record from a refusal by the start of its text.
- `crates/torchsnap-gadget-runtime/src/published_catalog.rs` and `bridge.rs` carry the diagnostics on.
- `gadgets/gadget-sdk/src/testing/` (`answer.rs`, `driver.rs`, `state.rs`) replays the repairs for authors' tests; `docs/api/gadget-development.md` explains them in four places (lines 485, 626, 2211, 2256), including "The user sees the repaired rows, not the ones the gadget sent".

The tree regime, for comparison: `gadgets/gadget-ui-host/src/primitive_check.rs` refuses with the node's path; `torchsnap_ui_kit::text::Line::sanitized` is what an author calls on data that may not fit.

ADR 106 ("Data rules stay repairs after decoding") gives the split; the reason in the code is `rows.rs:388`: "user data can be bad in ways code cannot prevent".

## Why it is worth less than it costs

That reason holds for trees just as much: a clipboard entry in a view's list row is user data too, and there the author sanitizes it or the tree is refused. So the host already expects authors to handle unfit data, and the SDK already gives them the tool. Rows keep a second, lenient path that costs a diagnostics type with a cap of its own, a rate limiter for its log records, a text prefix as a discriminator, a replay in the test harness and four doc passages, and it gives authors two mental models for one API. It also hides bugs: a gadget whose rows are silently cut or dropped looks fine until someone reads the console.

## Proposal

- The row types take `Line` for title, subtitle, keywords and action labels, so an unfit text fails the decode with its path, as in a tree. The SDK's row builders call `Line::sanitized` on what they are given (or take `impl Into<Line>` as the components do), so an author who uses the builders never sends an unfit text.
- A row with an unusable or duplicate key, a blank title, an action over the payload cap, a highlight offset outside its text, or more rows than the cap refuses the answer with the row's path, as `primitive_check` does. The SDK cuts to the row cap before sending, as it cuts lists to their excerpt.
- `DiagnosticKind`, `Diagnostic`, `Checked`, `Diagnostics`, `UiRecordLimiter`, `REPAIR_RECORD_PREFIX` and the repair replay in the test harness go. A refusal is one error record, as today.
- ADR 106 gets an amending ADR; the docs lose the repair passages.

What it loses: one bad row no longer costs only itself. A gadget that builds rows by hand from unchecked data and gets one wrong shows no rows for that query and an error in the console, where today it shows the others. For a search answer that is harsher than for a view; whether that is acceptable is the question to settle. A middle way keeps exactly one lenient rule, "a row that breaks a rule is dropped and reported", and still makes texts strict types, which removes the cleaning and cutting but keeps `Diagnostics`.

## Effort and risk

Medium. The wire of rows changes (strict text types), so it belongs before the 0.12 release snapshot. Check: the bundled gadgets and built-ins that build rows (app launcher, clipboard, commands), `rows_tests.rs`, the SDK's testing module, the docs in this repository and in torchsnap-docs.

## To assess

- Is "one bad row hides all rows of that gadget for this query" acceptable? The built-in app launcher builds rows from file names; with sanitizing builders it cannot produce an unfit one.
- Whole refusal, or the middle way (strict texts, a broken row dropped)?
- Do highlight offsets outside the text count as a bug of the gadget (refuse) or as a race between text and match (drop)?

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: decide. Holds against the code and ADR 106.
- Question for Jakob: should a search answer with one broken row be refused whole like a tree (strict texts, rule refusals), or take the middle way (strict text types, a broken row dropped and reported)? I lean to the middle way for search answers: sanitising builders make unfit texts impossible for SDK users, and dropping one row keeps the other results, which matters more in search than in a view.
- Either way it is a wire change of 0.12, so before the snapshot. It removes the producers that 01M8MKD59K counts. A related docs fix went to the lead: `docs/api/gadget-development.md` around line 485 says data rules repair "the tree" where ADR 106 means the rows.
