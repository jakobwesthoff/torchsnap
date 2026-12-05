---
title: "Remove the separate time budget for an FTS5 rebuild inside a gadget call"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, security]
---
# Remove the separate time budget for an FTS5 rebuild inside a gadget call

Found in the simplification review of 2026-11-29. A gadget's `INSERT INTO t(t) VALUES('rebuild')` in a Long call (`enable`, `query.describe`, `update`, `stats`) gets 5 minutes of its own on top of the call's limit and ceiling. To grant that time safely the host parses the statement text and checks the schema against a list of ways the same text could run other SQL. No gadget, bundled or in the repository, uses an FTS5 table, and a gadget that needs a large rebuild has a place for it already: a migration, which gets the same 5 minutes.

## Finding

- `gadgets/gadget-sql/src/rebuild.rs` (495 lines, plus `rebuild/tests.rs`): `fts5_rebuild_target` tokenises the statement, and the schema checks refuse a plain table or view of that name, `content=` naming a view, a virtual table or a table with a VIRTUAL generated column, a foreign key onto a shadow table, and an index or trigger on a shadow table.
- `crates/torchsnap-gadget-runtime/src/runtime/epoch.rs`, `CallBudget`: the fields `rebuild_total`, `rebuild_left`, `rebuild_credit`, `rebuild_ran_out` and the methods `allow_rebuilds`, `rebuild_time_left`, `rebuild_total`, `rebuild_ran`, `mark_rebuild_ran_out`; `rebuild_credit` is added to the ceiling in `verdict`, `ceiling_deadline` and `remaining_ceiling`.
- `crates/torchsnap-gadget-runtime/src/runtime/host/sql.rs` (around 140-215): choosing the rebuild deadline, crediting the time, the "used up the 300 s" failure.
- `runtime/limits.rs`: `GuestLimits::rebuild` and `rebuild_for`; `runtime/instance.rs`: the rebuild arm of `bound_hit` (433) and the rebuild clause of `slow_text` (509-524); `runtime/slow.rs` carries the rebuild time through `SlowCallReport::slow`.
- WIT and SDK: the error doc in `gadgets/gadget-sdk/wit/deps/host/host.wit:144` and `gadgets/gadget-sdk/src/sql_storage.rs:71`.
- Tests: about 80 mentions in `runtime/host/sql_tests.rs`, 54 in `rebuild/tests.rs`, 48 in `epoch_tests.rs`, more in `instance_tests.rs`, `lane_tests.rs`, `bridge_tests.rs`, `slow_tests.rs`, `limits_tests.rs`, `storage/src/guest_sql/tests.rs`.
- Docs: the "FTS5 rebuilds" paragraph of ADR 0045 (bound what a gadget guest may use, lines 140-177 at HEAD) and its mentions in "Slow calls" and "Time in the host"; `docs/api/gadget-development.md`.
- History: `75bba8719` (recognise the rebuild) and `8a3116114` (give it 5 minutes, 1158 lines added), 2026-11-23.

## Why it is worth less than it costs

The case: a gadget with an FTS5 table large enough that a rebuild takes longer than the 120 s of guest time a Long call has, and that rebuilds outside a migration. No gadget has an FTS5 table (`rg -i fts5 gadgets/` finds only the SDK's own test). The cost is a statement parser and a schema audit whose only job is to make sure a time grant cannot be abused, a second clock inside `CallBudget` that feeds into the ceiling, a third reason for an interrupt with its own message, and well over 200 lines of tests. Every new rule about gadget SQL has to be checked against this path too (the security reasoning in the ADR paragraph is long because the grant is dangerous).

## Proposal

Remove the grant. A rebuild runs as any statement under the call's limits; when it runs out it fails like any statement past its limit, and the error text can say "run a rebuild of a large index in a migration". The gadget development guide says that once. Delete `rebuild.rs` and its tests, the rebuild fields of `CallBudget`, `GuestLimits::rebuild`/`rebuild_for`, the rebuild arms in `sql.rs`, `instance.rs` and `slow.rs`, and the ADR paragraph (new ADR that amends ADR 0045 (bound what a gadget guest may use)). The WIT doc line about "an FTS5 rebuild that used up its time" goes with the next API minor (ADR 0026 (evolve the gadget interfaces additively): hard cut before 1.0).

Keep: the refusal of indexes and triggers on a full-text table's internal tables (`gadgets/gadget-sql/src/internal_index.rs`). It protects the process from a stack overflow that any rebuild, a migration's included, can trigger, so it does not depend on this grant.

What is lost: a gadget can no longer rebuild a very large FTS5 index from `update` or `stats`; it has to do it in a migration or in pieces.

## Effort and risk

Medium: many files, but all removal. Check the SQL tests of `torchsnap-gadget-runtime` and `torchsnap-storage`, the slow-call texts, the WIT doc change against `gadgets/released-api/` (API check), ADR 0045 (bound what a gadget guest may use) and the gadget development guide.

## To assess

- Is there a planned gadget (clipboard history as a WASM gadget, notes, bookmarks) that would rebuild an FTS5 index outside a migration? If so, would 120 s of guest time be enough for it?
- Should a migration be the documented place, or should the host refuse the rebuild statement outside a migration with a clear error?

Found by Opus in the review of 2026-11-29 (simplification).

## Also found by Fable

I reached the same finding on my own and agree with the proposal: remove the grant, keep the refusal of indexes on internal tables.

What I add:

- A correction of the evidence. Full-text tables are in use, though not by a WASM gadget with a rebuild: the native clipboard gadget has an FTS table (`crates/torchsnap-builtin-gadgets/src/clipboard/storage.rs`), and `gadgets/emoji-picker/src/lib.rs` mentions FTS. Neither sends the `'rebuild'` statement (`rg -i rebuild gadgets crates/torchsnap-builtin-gadgets` finds none outside `gadget-sql`). So the case is "an installed gadget with a large FTS5 index that rebuilds outside a migration", and nobody has written one.
- The grant already has a neighbour that shows the simpler pattern: `db.vacuum()` is a host call that "runs under the call's time limit like a statement" (`docs/api/gadget-development.md`, SQL section). A VACUUM also grows with the database, and nobody gave it a time of its own. Treating the rebuild like the VACUUM is consistent.
- If a real gadget ever needs a long rebuild, the smaller design is a host call `rebuild-index(table)` rather than recognising SQL text: the host writes the statement itself, so the 55-line tokenizer and the "is the text exactly this" question disappear, and only the schema check remains. I would not build that now.
- A cost not listed above: the gadget development guide spends 17 lines on how to spell the statement so the host recognises it ("the table's name twice, `'rebuild'` as text and not as a bound parameter, no schema before the name and no second statement"). A rule that needs that much explanation for authors is a sign of the mechanism's weight.

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: medium (removal across epoch, sql, instance, slow, gadget-sql).
- Holds against the code (rebuild.rs 495 lines, the `CallBudget` rebuild fields and credit, the WIT doc line). Fable's correction stands: the native clipboard gadget and the emoji picker use FTS, but neither sends `'rebuild'`.
- Keep `internal_index.rs` as both say. Take Fable's `db.vacuum()` comparison as the documented rule: a rebuild runs under the call's limit like any statement.
- Order: first of the three `CallBudget` changes (this, then 01M8MJV7J6, then 01M8MM3WS4). The WIT doc line goes with the next WIT batch before the 0.12 snapshot; an amending ADR for ADR 0045.
