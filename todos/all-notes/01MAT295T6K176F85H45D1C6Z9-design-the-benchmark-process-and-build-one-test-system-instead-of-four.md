---
title: "Design the benchmark process and build one test system instead of four scripts"
kind: investigation
component: project
status: needs-discussion
impact: low
origin: review
tags: [cleanup, tooling, performance, testing]
---
# Design the benchmark process and build one test system instead of four scripts

Four scripts measure memory and speed, each grown for its own question. Think through in detail what the test process should look like and what we want to test, then build one test system instead of the four scripts. Not scheduled: decided on 2026-12-27 to leave the scripts as they are until that has been thought through.

## Today

`tools/bench-memory` and `tools/bench-memory-windows` (bash, with `socat` and `jq`), `tools/bench-speed` (Python) and `tools/bench-view` (Python, imports `bench-speed`). Starting a test instance (throw-away profile, control socket, waiting for ready, RPC calls, cleanup) is written three times. None of the four has a `just` recipe or a page in `docs/`. Read in the code, not tried (2026-12-26).

## To think through

- Which questions the measurements have to answer, and which of the four scripts' scenarios still serve one.
- How a run works from start to report: the instance, the scenarios, the sampling and where results are kept.
- Whether new numbers have to stay comparable with recorded memory reports. If so, sampling and phases must not change.

## Relations

- Relates to: [Check that each launcher memory cycle paints a different mascot](01M5NN8CDSGFF7YZX7YHM7371V-check-that-each-launcher-memory-cycle-paints-a-different-mascot.md), which extends `bench-memory-windows`
- Relates to: [Make the Python tests of tools/ faster and their output quiet](01MAJ9197RPJNESRH0RHP2K6S1-make-the-python-tests-of-tools-faster-and-their-output-quiet.md)
