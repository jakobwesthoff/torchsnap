---
title: "Bound a gadget's records in one place in the console instead of a limiter at every producer"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, simplification, logging]
---
# Bound a gadget's records in one place in the console instead of a limiter at every producer

A gadget that misbehaves on every keystroke must not flood the console or the log file. Done since 2026-11-29: commit `66bec1d6f` ("Refuse a search answer or catalog with a broken row whole") removed the repair records, so `UiRecordLimiter`, `REPAIR_RECORD_PREFIX` and the catalog's two limiters are gone (checked 2026-12-01). What is left is the rule built twice, each with its own window, counting and "N more" text: at the console's file sink and for held-back footer lines of views. Dropped effects are one record per kind and call. The console collector already sees every record with its gadget; one per-gadget, per-target bound there would serve all producers, which could then just record.

## Finding

- `crates/torchsnap-base/src/console/file_limit.rs`, `FileLimiter`: per gadget, class and importance, lines and bytes per minute, with `Admit::{Admitted { resumed }, FirstDropped, Dropped}`; used by the collector for the log file only (`collector.rs`). It bounds what a gadget writes and what it can cause as often as it likes: its capability calls, and the host's warnings and lower records about its answers, under `gadget.effect`, `gadget.catalog`, `gadget.lane`, `gadget.ui` and `gadget.search` (`caused_at_will`, ADR 139).
- `crates/torchsnap-gadget-runtime/src/runtime/lane_sessions.rs`, `HeldLines`/`HeldSince` and the record half of `limit_lines` (around 1381-1470): counts held-back footer lines per session, with singular and plural texts and "N more held back since the last record", flushed at session end and at turn-off (`end`, `end_all`). `lane.rs:299, 376, 1251` carry it.
- What is not a log bound and stays: `crates/torchsnap-gadget-runtime/src/gadget_notes.rs`, which keeps the launcher's footer from flickering (one note per gadget per 2 s). It is UX, not log volume.

## Why it is worth less than it costs

Each limiter is small, but each has its own window (2 s, 60 s), its own state keyed differently (gadget, session), its own texts and its own tests. A new kind of noisy record needs a new limiter or slips through. The file limiter shows the shape that works for all: the sink keyed by gadget and target.

## Proposal

The log file has its bound (ADR 139). Give the collector one for the in-memory console too, per gadget and record target, with one "dropped N records of <target> in the last minute" record when a window closes, built on `FileLimiter`. Remove the record bookkeeping of `HeldLines`; the producers write every record. Keep `GadgetNotes` for the footer.

Alternative: keep producer-side limiting but share one small `Throttle` type and one text helper, which removes the copies but not the decision at each producer.

What is lost: per-producer windows tuned to the case (2 s for footer lines vs 60 s at the file). The console shows slightly more or fewer records of a noisy gadget than today.

## Effort and risk

Medium. Since `99f639df` (ADR 37) the console keeps one ring of 50,000 records and 64 MiB for every level (`collector.rs`), so the in-memory console already has an overall bound; a bound per gadget would sit in front of it. Check the tests that pin "one record per window" in `lane_sessions` and `file_limit`, and ADR 0037 (collect flat log records only while the dev console is enabled) and ADR 0040 (write records at the chosen level to a log file) where they describe the bounds.

## To assess

- Should the in-memory console be bounded per gadget at all, on top of its overall ring of ADR 37, or is the file's bound enough (the console is a developer tool that is off by default)? If it is, the producer limiters can simply go.

## Assessment (2026-11-30)

- Verdict: refine. Effort: medium.
- Held when written: five limiters with their own windows; two of them are gone since `66bec1d6f`.
- What needs settling first: its own question (bound the in-memory console per gadget, or only the file). Then shrink it by the todos that remove producers: 01M8MKXBPVHZPAJQDE9P8HMFF5-show-a-views-newest-footer-line-instead-of-letting-one-through-per-two.md (`HeldLines`). What is left after those may be just the file limiter, which exists. The repair records and their limiters are gone (`66bec1d6f`).
- Order: after that one.

## Relations

- Relates to: [Evaluate whether warning and error records need a call stack at all](01M8MJZV33J7B5ZVCX4VHE9EFH-evaluate-whether-warning-and-error-records-need-a-call-stack-at-all.md), whose `SecondWindow` is another per-second bound in the console
