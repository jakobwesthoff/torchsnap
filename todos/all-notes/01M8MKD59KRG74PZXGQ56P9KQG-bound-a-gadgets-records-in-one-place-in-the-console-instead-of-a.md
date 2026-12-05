---
title: "Bound a gadget's records in one place in the console instead of a limiter at every producer"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, simplification, logging]
---
# Bound a gadget's records in one place in the console instead of a limiter at every producer

Found in the simplification review of 2026-11-29. A gadget that misbehaves on every keystroke must not flood the console or the log file. Done since the review: commit `5fde695cc` ("Refuse a search answer or catalog with a broken row whole") removed the repair records, so `UiRecordLimiter`, `REPAIR_RECORD_PREFIX` and the catalog's two limiters are gone (checked 2026-12-01). What is left is the rule built three times, each with its own window, counting and "N more" text: at the console's file sink, for held-back footer lines of views, and for dropped effects. The console collector already sees every record with its gadget; one per-gadget, per-target bound there would serve all producers, which could then just record.

## Finding

- `crates/torchsnap-console/src/file_limit.rs`, `FileLimiter` (from line 78): per gadget, class and importance, lines and bytes per minute, with `Admit::{Admitted { resumed }, FirstDropped, Dropped}`; used by the collector for the log file only (`collector.rs:292`).
- `crates/torchsnap-gadget-runtime/src/runtime/lane_sessions.rs`, `HeldLines`/`HeldSince` and the record half of `limit_lines` (around 1381-1470): counts held-back footer lines per session, with singular and plural texts and "N more held back since the last record", flushed at session end and at turn-off (`end`, `end_all`). `lane.rs:299, 376, 1251` carry it.
- The dropped-effects counting per kind with singular and plural records (see the effect-judging todo) is the same idea a third time.
- What is not a log bound and stays: `crates/torchsnap-gadget-runtime/src/gadget_notes.rs`, which keeps the launcher's footer from flickering (one note per gadget per 2 s). It is UX, not log volume.

## Why it is worth less than it costs

Each limiter is small, but each has its own window (2 s, 60 s), its own state keyed differently (gadget, session), its own texts and its own tests. A new kind of noisy record needs a new limiter or slips through. The file limiter shows the shape that works for all: the sink keyed by gadget and target.

## Proposal

Give the collector one bound per gadget and record target (`gadget.ui`, `gadget.catalog`, `gadget.lane`, `gadget.effect`, ...) for the in-memory console as well as the file, with one "dropped N records of <target> in the last minute" record when a window closes, built on `FileLimiter`. Remove the record bookkeeping of `HeldLines` and the dropped-effect counting; the producers write every record. Keep `GadgetNotes` for the footer.

Alternative: keep producer-side limiting but share one small `Throttle` type and one text helper, which removes the copies but not the decision at each producer.

What is lost: per-producer windows tuned to the case (2 s for footer lines vs 60 s at the file). The console shows slightly more or fewer records of a noisy gadget than today.

## Effort and risk

Medium. Since `2ecd9c9b` (ADR 119) the console keeps one ring of 50,000 records and 64 MiB for every level (`collector.rs`), so the in-memory console already has an overall bound; a bound per gadget would sit in front of it. Check the tests that pin "one record per window" in `lane_sessions` and `file_limit`, and ADR 0084 (collect flat log records only while the dev console is enabled) and ADR 0087 (write records at the chosen level to a log file) where they describe the bounds.

## To assess

- Should the in-memory console be bounded per gadget at all, on top of its overall ring of ADR 119, or only the file (the console is a developer tool that is off by default)? If only the file, the producer limiters can simply go and the file limiter already covers it.

## Lead's pre-assessment (2026-11-30)

- Verdict: refine. Effort: medium.
- Held when written: five limiters with their own windows; two of them are gone since `5fde695cc`.
- What needs settling first: its own question (bound the in-memory console per gadget, or only the file). Then shrink it by the todos that remove producers: 01M8MKXBPV (`HeldLines`), 01M8MJXTG6 (dropped-effect records). What is left after those may be just the file limiter, which exists. The repair records and their limiters are gone (round 95, `5fde695cc`).
- Order: after those two.

## Relations

- Relates to: [Judge every effect list through the one honour table and write dropped effects in one record format](01M8MJXTG6H5S3FYQ8ZRGSZE6F-judge-every-effect-list-through-the-one-honour-table-and-write-dropped.md), the dropped-effects records are one of the producers
- Relates to: [Evaluate whether warning and error records need a call stack at all](01M8MJZV33J7B5ZVCX4VHE9EFH-evaluate-whether-warning-and-error-records-need-a-call-stack-at-all.md), whose `SecondWindow` is another per-second bound in the console

Found by Opus in the review of 2026-11-29 (simplification).
