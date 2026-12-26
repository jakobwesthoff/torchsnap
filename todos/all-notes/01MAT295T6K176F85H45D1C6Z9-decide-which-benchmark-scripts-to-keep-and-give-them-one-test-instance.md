---
title: "Decide which benchmark scripts to keep and give them one test instance helper"
kind: refactor
component: project
status: needs-discussion
impact: low
origin: review
tags: [cleanup, tooling, performance]
---
# Decide which benchmark scripts to keep and give them one test instance helper

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code, not tried.

Starting a test instance (throw-away profile, control socket, waiting for ready, RPC calls, cleanup) is written three times: in `tools/bench-memory` (556 lines of bash), in `tools/bench-memory-windows` (229, bash), both with `socat` and `jq`, and in `tools/bench-speed` (445, Python), which `tools/bench-view` imports. None of the benchmarks has a `just` recipe or a page in `docs/`.

## To decide

1. Delete the memory script that is no longer used, if one is not. Cheapest.
2. Move the instance lifecycle and the RPC call into `tools/test_instance.py`, port the two memory scripts onto it and make them one command with scenarios. No `socat`, and the memory tool tests need fewer shell stubs. `test_bench_memory.py` takes about a minute today.
3. Leave them.

Recommendation: first answer 1, then 2 only for what stays in regular use. The risk of 2 is that new numbers must stay comparable with recorded memory reports, so sampling and phases must not change.

Effort: medium.

## Relations

- Relates to: [Check that each launcher memory cycle paints a different mascot](01M5NN8CDSGFF7YZX7YHM7371V-check-that-each-launcher-memory-cycle-paints-a-different-mascot.md), which extends `bench-memory-windows`
- Relates to: [Make the Python tests of tools/ faster and their output quiet](01MAJ9197RPJNESRH0RHP2K6S1-make-the-python-tests-of-tools-faster-and-their-output-quiet.md)
