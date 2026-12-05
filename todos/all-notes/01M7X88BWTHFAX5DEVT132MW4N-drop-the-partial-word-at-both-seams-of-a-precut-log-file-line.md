---
title: "Drop the partial word at both seams of a precut log file line"
kind: bug
component: backend
origin: review
tags: [gpui-rewrite, rewrite-review, privacy, logging]
---
# Drop the partial word at both seams of a precut log file line

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (finding O1, range `542da996..93d8336a`). The log file's precut can keep the query of a URL whose scheme fell into the dropped middle, so a secret in that query reaches `torchsnap.log` unredacted.

## Problem

`crates/torchsnap-core/src/console/file_text.rs`, `precut` (around lines 31-53), keeps the first and the last 32 KiB of a text over `FILE_PRECUT_BYTES`. It checks only the head's last word for `://` (around 47); the tail's partial first word is never looked at. `redact_urls` (around 66) redacts only after a `://`, so a query without its scheme stays. The doc comment (around 29-30) and ADR 0101 promise that a URL split by the seam leaves no query behind. Read in the code and worked by hand, 2026-11-20: the text `"a ".repeat(20_000) + "https://h.invalid/?key=" + "S".repeat(64) + " b".repeat(16_350)` is 72 787 bytes, the tail starts at byte 40 019, which is byte 19 of the URL, so the tail opens with `key=SSSS...`. The test `a_url_query_across_the_precut_seam_leaks_nothing` (around 219) places the URL in the head only.

## Impact

Any file line piece over 64 KiB (a host error chain with a response body, a gadget message, a command's stderr) with a URL whose query sits about 32 KiB before the end writes the token after `?key=` or `?token=` to the log file that users attach to bug reports.

## Suggested fix

When a seam falls inside a word, trim the head back to its last whitespace and the tail forward from its first whitespace, each side on its own and regardless of `://`, so no partial word crosses either seam. Restate the doc comment and the ADR 0101 sentence to match.

## Test

`a_url_whose_scheme_falls_into_the_dropped_middle_leaks_no_query` with the text above and a maximum of 100 000 asserts that the output holds no `SSSS` (red today); the existing head-side test stays.
