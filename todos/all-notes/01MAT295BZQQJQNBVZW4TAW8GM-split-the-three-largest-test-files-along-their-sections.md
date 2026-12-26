---
title: "Split the three largest test files along their sections"
kind: refactor
component: ui
impact: low
origin: review
tags: [cleanup, testing]
---
# Split the three largest test files along their sections

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code, not tried.

- `crates/torchsnap-app/src/windows/launcher/view_session_tests.rs`: 9,058 lines, 264 tests, about 40 banner sections.
- `crates/torchsnap-gadget-runtime/src/bridge_tests.rs`: 7,979 lines, 261 tests.
- `crates/torchsnap-gadget-host/src/host_services_tests.rs`: 4,897 lines, 141 tests, 24 `impl` blocks.

The sections are only comments. Later tests of the view file were appended under headings that name history ("Final review fixes", "round 63"), and headings cite labels such as `A28`, `U9` or `S4` that the repository does not define.

## Proposal

One directory per file, one module per group of sections, the shared port and helpers in `support.rs`. For the view tests, for example: session, selection, view stack, actions, effects, confirm, accessibility, keyboard and focus, layout. Sort the appended sections in by behaviour and drop the labels. For the bridge tests: lifecycle, limits and crash, views, SQL, records, timers.

Moves only; the number of tests before and after is the check.

It is easier after the launcher port fake and the bridge builder, which change the same tests.

Against it: `rg` finds a test by name in a file of any size, and the move breaks `git blame` for these lines. The gain is that a behaviour has one file to look in and two tasks can edit the view tests without conflicts.

Effort: medium.

## Relations

- Relates to: [Give the launcher port one scripted fake instead of fifteen hand-written ones and the demo backend](01M8MJYPJG7TX3RC12X34V00ZQ-give-the-launcher-port-one-scripted-fake-instead-of-fifteen-hand.md)
- Relates to: [Build the bridges of the runtime tests with one builder instead of forty constructor functions](01M8MKEGTNKBYM3SSZKAG58WRR-build-the-bridges-of-the-runtime-tests-with-one-builder-instead-of.md)
