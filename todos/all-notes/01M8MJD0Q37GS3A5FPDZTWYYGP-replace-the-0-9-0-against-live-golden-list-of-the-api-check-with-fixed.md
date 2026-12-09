---
title: "Replace the 0.9.0-against-live golden list of the API check with fixed fixtures"
kind: refactor
component: backend
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, api-design]
---
# Replace the 0.9.0-against-live golden list of the API check with fixed fixtures

One test of the gadget API check compares a frozen 0.9.0 WIT with the live
WIT and asserts the exact list of 61 finding ids. Every change of the live
contract changes that list, so the test fails on every WIT change and the
author pastes the new list in. It detects change, not a wrong rule: each
rule already has its own small test in `wit.rs`.

## Finding

- `crates/torchsnap-gadget-host/tests/api_compatibility/main.rs`,
  `the_live_contract_against_the_wit_of_0_9_0_reports_the_changes_since`
  (about lines 242 to 323): copies
  `tests/api_compatibility/fixtures/wit-0.9.0/` (two WIT files) next to
  the live schema and corpus and asserts `ids(&found)` equals a literal
  list of 61 `R1`/`R2`/`R3`/`R5` ids.
- `git log v0.16.0..HEAD -- .../api_compatibility/main.rs` shows 17
  commits on the file (2026-12-05); most of them only grow or shrink that
  list because the WIT changed (for example `e4f026c6d` adds
  `R3 torchsnap:gadget/tree/value` and `R3 torchsnap:gadget/ui-types/event`,
  `e6de968fb` adds 25 lines, `6e278b2c7` 20, `108a8db51` 19).
- `wit.rs` holds about 35 rule tests on small inline contracts
  (`a_removed_function_is_r2`, `a_record_field_added_removed_retyped_or_reordered_is_r3`,
  `a_removed_world_export_is_r5_and_no_r4`, the `R6` tests and more), and
  `a_changed_released_type_fails_the_check` in `main.rs` already runs the
  comparer end to end over the real files with one mutation.

## Why it is worth less than it costs

The case it serves: the comparer reading two whole real contracts from
disk without crashing and finding something in each rule class. That is
already covered by `a_changed_released_type_fails_the_check` (real files,
one controlled change, exact expected id) and by
`the_contract_is_compatible_with_the_released_copy` (real copy against
live on every run). The 61-id list adds no rule the small tests miss; when
it fails, nobody checks the 61 ids one by one against the rules, the new
list is pasted in. Cost: one edit per WIT change (11 so far on this
branch), the `fixtures/wit-0.9.0/` tree kept only for this test, and a
red test on unrelated WIT work. Since ADR 26 the 0.9 to live comparison
is a hard cut anyway and no longer what the release check does.

## Proposal

Remove the test and `fixtures/wit-0.9.0/`. If a test over whole real
contracts is wanted, keep it independent of the live WIT: two frozen
fixture contracts (for example 0.9.0 and a hand-made 0.9.1 with one change
per rule class) whose expected ids never change unless a rule changes.

Alternative: keep the test but assert only that each rule class `R1`,
`R2`, `R3`, `R5` occurs at least once, which survives WIT changes. Weaker,
and still tied to the live WIT.

What would be lost: a smoke check that the comparer handles the full real
0.9.0 shape. The other two whole-file tests keep that for the live shape.

## Effort and risk

Small. Delete one test and one fixture directory, or add two small fixture
contracts. No product code, no pixels, no WIT, no docs (check
`gadgets/released-api/README.md` and `docs/development.md` for a mention of
the fixture).

## To assess

- Does any rule depend on a shape only the full 0.9.0 contract has
  (nested packages, `use` across packages) that no small test in `wit.rs`
  builds? If so, the frozen-pair variant keeps it.
- Keep a whole-contract test at all, or rely on the mutation test plus
  the live check?

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do (remove the test and `fixtures/wit-0.9.0/`). Effort: small.
- Holds (`wit.rs` has 37 rule tests). On the open question: the 0.9.0 fixture holds a `deps` subdirectory, so it does carry nested packages; if no small test in `wit.rs` builds a `use` across packages, add one such case rather than keep the golden list.
