---
title: "Split torchsnap-app into several crates so a change rebuilds less"
kind: chore
component: project
status: needs-discussion
origin: discussion
tags: [performance, tooling]
---
# Split torchsnap-app into several crates so a change rebuilds less

Building `crates/torchsnap-app` is what makes development builds slow.
The crate lies above nearly every other one, so most changes rebuild it,
and the compiler works on the whole crate at once. Smaller crates would
build side by side, and a change to one window would leave the others
alone. Came up on 2026-12-31 while looking for ways to compile less.

## Context

Measured or counted on 2026-12-31 on a four-core Linux machine, while
other builds ran:

- Building the unit test executable took 4 to 6 minutes, building the
  library about 3 minutes. Both were among the slowest builds of the day.
- The crate has about 130,000 lines, tests included. `windows/launcher`
  has about 42,000, `windows/settings` 18,000, `adapters` 11,000,
  `windows/console` 8,000 and `test_support` 7,000.
- The five windows don't import each other. The architecture test
  `imports.rs` in `crates/torchsnap-architecture` checks that, so they
  are possible places to cut.
- What the windows do share stands in the way: `shell`, `ports`, `models`,
  `app_state`, `keymap`, `shared` and `test_support`. `test_support` is
  what the windows use most.

## Options

- One crate per window above a crate with the shared parts, and a small
  `torchsnap-app` that wires them together. A change to a window rebuilds
  that window and the wiring. A change to the shared parts still rebuilds
  every window.
- Only the launcher in a crate of its own, as the largest part. Less
  work, and it shows whether the split pays off.

## Open questions

- How much time does a split save? Build one window as its own crate as a
  trial and measure it before deciding.
- Which of the shared parts belong together, and does the cut make the
  structure clearer? Shorter builds alone don't justify a boundary that
  makes no sense in the design.
- Does each window crate link a test executable of its own, and does the
  linking eat up what the split saves?

## Done when

The crates are cut as decided, an ADR records the cut, the dependency
tables in `crates/torchsnap-architecture` know the new crates, and the
build times before and after are compared.
