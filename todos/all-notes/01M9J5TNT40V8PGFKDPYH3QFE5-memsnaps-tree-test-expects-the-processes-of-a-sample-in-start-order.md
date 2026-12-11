---
title: "memsnap's tree test expects the processes of a sample in start order"
kind: bug
component: project
origin: implementation
tags: [testing, tooling, macos]
---
# memsnap's tree test expects the processes of a sample in start order

`test_a_process_that_ends_leaves_its_earlier_samples_and_no_errors` in `tools/tests/test_memsnap.py` failed in all four full Mac test runs of 2026-12-11 (`just test`, recipe `test-tools`) and passed three times out of three when run alone.

## Problem

The test asserts that the first sample lists the processes as `[me, me + 1, me + 2]`. In the full runs the list came out in another order, for example `[26350, 26351, 26349]` and `[70102, 70103, 70101]`: the root process last. Seen in the Mac logs of 2026-12-11, not reproduced alone.

## Impact

`just test` fails on the Mac under load although memsnap works, so a real failure in the tool tests can hide behind it.

## Suggested fix

Find out where the order comes from (memsnap's tree walk or how it collects the `footprint` results) and reproduce it test first, for example with a fake `footprint` that answers for the root process last. Then either make memsnap write the processes of a sample in a fixed order, or compare the pids as sets where the order carries no meaning.

Jakob, 2026-12-11: file it and fix it at once.
