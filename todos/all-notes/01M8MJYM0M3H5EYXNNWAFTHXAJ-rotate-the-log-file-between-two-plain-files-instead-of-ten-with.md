---
title: "Rotate the log file between two plain files instead of ten with background gzip"
kind: refactor
component: backend
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, simplification, logging]
---
# Rotate the log file between two plain files instead of ten with background gzip

The log file of a packaged app keeps ten generations: the current file, `.1` as plain text and `.2.gz` to `.9.gz` compressed. The compression runs in chunks on the writer thread between lines, through a staging file and a temp file, with its own failure state and two traits that exist so tests can interrupt it. A warn-and-error log of a launcher does not need 50 MB of history; two plain files would do with one rename.

## Finding

`crates/torchsnap-app/src/logging/file_log.rs` (753 lines; `file_log_tests.rs` 1 136 lines, 67 lines of them name compression, staging or the two traits):

- `MAX_BYTES` 5 MiB per file, `KEPT_FILES` 10 (lines 38-44).
- `rotate` (lines 270-296) shifts `.2.gz`...`.9.gz` one up with a resumable counter (`shift_left`), moves `.1` to a staging name (`.compress`), then renames the current file. `staged` and `pending` flags make a rotation that failed half way continue where it stopped.
- `compress_pending`, `compress_step`, `step` (lines 299-375) deflate the staging file 64 KiB at a time into a temp file, guard both names against planted links, rename the result to `.2.gz` and clean up after a failure. `open_file` picks up a staging file a previous run left.
- `Renamer` (line 130) and `CompressionWatcher` (line 145) each have one production implementation and exist as test seams for failing renames and for looking at the compression between steps.
- The writer loop (`writer_loop`, line 592) calls a compression step whenever its queue is empty.
- ADR 0040 records the layout (lines 90-100).

By default the file takes `warn` and `error` only (`crates/torchsnap-app/src/logging/log.rs`, module doc).

## Why it is worth less than it costs

The case served: a user or the maintainer needs log lines older than the last 5 to 10 MiB. At warn and error level 5 MiB is tens of thousands of lines. A log that fills faster than that is in a warn storm, and then nine more files of the same storm help nobody. The debug level, which fills files fast, is chosen for a short investigation, where the newest file is the one that matters.

Cost: about 150 lines of rotation and compression with five state fields (`shift_left`, `staged`, `pending`, `running`, a `reported` slot), two traits, a dependency use of `flate2` in the app, a paragraph of ADR text, and a large share of the 1 136 test lines (interrupted rotations, interrupted compressions, leftovers of a previous run, links at the staging and temp names).

## Proposal

Two files: `torchsnap.log` and `torchsnap.log.1`. At the cap, rename the current file over `.1` and start a new one. No gzip, no staging file, no temp file, no resumable shift. `Renamer` and `CompressionWatcher` go; a test of a failed rename can use a directory in the way. Raise `MAX_BYTES` if 10 MiB of history feels short (two files of 10 MiB hold more plain text than is ever read).

What would be lost: history beyond the last two files, and the smaller footprint of compressed generations (the ten-file layout holds up to about 10 MiB plain plus eight compressed files; the two-file layout holds up to 2 × the cap).

Not part of this finding but worth the same look: the stack budget of the same file (`StackBudget`, `Share`, lines 441-528), which meters the stack text of errors and warnings per 60-second window in two separate shares.

## Effort and risk

Small to medium: `file_log.rs`, its tests, ADR 0040 (amendment), the user docs that name the files. At the first start after the change, old `.gz` generations stay on disk unless a one-time cleanup removes them; decide whether to remove them.

## To assess

- How much log does a real installation write per week at the default level? The `~/Library/Logs/Torchsnap/` of a real installation answers this.
- Was the ten-file layout asked for (ADR 0040), or chosen by the implementer?

## Assessment (2026-11-30)

- Verdict: do. Effort: small to medium.
- Holds. Add a one-time cleanup of old `.gz` generations. Open: whether the ten-file layout was asked for (ADR 0040); if it was, it stays. The ADR text does not say, so raise it when 01M8MJZV33J7B5ZVCX4VHE9EFH-evaluate-whether-warning-and-error-records-need-a-call-stack-at-all.md (call stacks on records) is evaluated.
