---
title: "Bound a gadget's records in one place in the console instead of a limiter at every producer"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, logging]
---
# Bound a gadget's records in one place in the console instead of a limiter at every producer

Found in the simplification review of 2026-11-29. A gadget that misbehaves on every keystroke must not flood the console or the log file. Today that rule is built five times, each with its own window, its own counting and its own "N more" text: at the console's file sink, for repair records of trees, for refusals and repairs of the catalog, for held-back footer lines of views, and for dropped effects. The console collector already sees every record with its gadget; one per-gadget, per-target bound there would serve all producers, which could then just record.

## Finding

- `crates/torchsnap-console/src/file_limit.rs`, `FileLimiter` (60-130): per gadget, class and importance, lines and bytes per minute, with `Admit::{Admitted { resumed }, FirstDropped, Dropped}`; used by the collector for the log file only (`collector.rs:292`).
- `crates/torchsnap-gadget-runtime/src/ui_tree.rs`, `UiRecordLimiter` (59-84, one record per second), and `REPAIR_RECORD_PREFIX`, which `bridge.rs:1215` matches as a string prefix to decide whether a record is limited. `published_catalog.rs:58-60` holds two more of them (`refusals`, `repairs`) and `allowed` (188).
- `crates/torchsnap-gadget-runtime/src/runtime/lane_sessions.rs`, `HeldLines`/`HeldSince` and the record half of `limit_lines` (1355-1470): counts held-back footer lines per session, with singular and plural texts and "N more held back since the last record", flushed at session end and at turn-off (`end`, `end_all`). `lane.rs:299, 376, 1251` carry it.
- The dropped-effects counting per kind with singular and plural records (see the effect-judging todo) is the same idea a fifth time.
- What is not a log bound and stays: `crates/torchsnap-gadget-runtime/src/gadget_notes.rs`, which keeps the launcher's footer from flickering (one note per gadget per 2 s). It is UX, not log volume.

## Why it is worth less than it costs

Each limiter is small, but each has its own window (1 s, 2 s, 60 s), its own state keyed differently (gadget, session, record prefix), its own texts and its own tests, and a producer has to know which limiter applies to the record it writes (the repair limiter is chosen by matching the text). A new kind of noisy record needs a new limiter or slips through. The file limiter shows the shape that works for all: the sink keyed by gadget and target.

## Proposal

Give the collector one bound per gadget and record target (`gadget.ui`, `gadget.catalog`, `gadget.lane`, `gadget.effect`, ...) for the in-memory console as well as the file, with one "dropped N records of <target> in the last minute" record when a window closes, built on `FileLimiter`. Remove `UiRecordLimiter`, `REPAIR_RECORD_PREFIX` matching, the catalog's two limiters and the record bookkeeping of `HeldLines`; the producers write every record. Keep `GadgetNotes` for the footer.

Alternative: keep producer-side limiting but share one small `Throttle` type and one text helper, which removes the copies but not the decision at each producer.

What is lost: per-producer windows tuned to the case (1 s for repairs vs 2 s for footer lines). The console shows slightly more or fewer records of a noisy gadget than today.

## Effort and risk

Medium. The console's buffer has a Warn/Error ring of its own (`collector.rs` header), which the new bound must not break. Check the tests that pin "one record per window" in `ui_tree`, `published_catalog`, `lane_sessions` and `file_limit`, and ADR 0084 (collect flat log records only while the dev console is enabled) and ADR 0087 (write records at the chosen level to a log file) where they describe the bounds.

## To assess

- Should the in-memory console be bounded per gadget at all, or only the file (the console is a developer tool that is off by default)? If only the file, the producer limiters can simply go and the file limiter already covers it.
- If the related todo that refuses result rows instead of repairing them is done, the repair records disappear and part of this goes with it.

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: medium.
- Holds (five limiters with their own windows; `REPAIR_RECORD_PREFIX` chosen by string match).
- What needs settling first: its own question (bound the in-memory console per gadget, or only the file). Then shrink it by the todos that remove producers: 01M8MK0Z59 (repair records), 01M8MKXBPV (`HeldLines`), 01M8MJXTG6 (dropped-effect records). What is left after those may be just the file limiter, which exists.
- Order: after those three.

## Relations

- Relates to: [Judge every effect list through the one honour table and write dropped effects in one record format](01M8MJXTG6H5S3FYQ8ZRGSZE6F-judge-every-effect-list-through-the-one-honour-table-and-write-dropped.md), the dropped-effects records are one of the producers
- Relates to: [Refuse result rows that break a rule as trees are refused instead of repairing them](01M8MK0Z5979D5XPSTDFZWPM99-refuse-result-rows-that-break-a-rule-as-trees-are-refused-instead-of.md), which removes the repair records
- Relates to: [Evaluate whether warning and error records need a call stack at all](01M8MJZV33J7B5ZVCX4VHE9EFH-evaluate-whether-warning-and-error-records-need-a-call-stack-at-all.md), whose `SecondWindow` is another per-second bound in the console

Found by Opus in the review of 2026-11-29 (simplification).
