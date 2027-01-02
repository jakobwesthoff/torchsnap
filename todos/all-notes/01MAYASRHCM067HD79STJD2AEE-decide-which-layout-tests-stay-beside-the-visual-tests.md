---
title: "Decide which layout tests stay beside the visual tests"
kind: investigation
component: ui
status: needs-discussion
origin: review
tags: [testing, simplification]
---
# Decide which layout tests stay beside the visual tests

Many unit tests of `torchsnap-ui` and `torchsnap-app` check where something
stands in a window: an order, a gap, a height. The visual tests compare
pictures of the same windows pixel by pixel. An audit of 2026-12-28 at
`627ba23d7` counted how much the two overlap. Nothing is deleted until this is
discussed.

## Context

The audit looked at the 952 tests that measure or look for something on
screen:

| Class | What the test checks | Tests | Lines |
|---|---|---|---|
| A | layout only, and a picture shows it already | 119 | 1835 |
| B | layout only, and no picture shows that state | 199 | 3379 |
| C | partly in a picture | 52 | 1159 |
| D | behaviour, which a picture cannot check | 582 | 10556 |

An example of A is `every_source_cell_starts_with_a_dot_before_the_name`: the
picture of the console shows the same dot. An example of B is
`six_long_hints_stay_on_one_line_and_end_in_a_more_hint`: no picture has six
long hints.

The tests of A take under two of 322 seconds of summed test time, so speed is
no argument. The cost is upkeep: an intended change of the layout needs new
pictures and new numbers in these tests.

What speaks against deleting A:

- The macOS job of the CI runs without the visual tests. They run in the Linux
  job, and on a Mac only by hand.
- `just test-visual-update` accepts whatever is drawn. A move nobody intended
  gets into a new picture unless somebody sees it. The unit test keeps the
  intention.
- A failing unit test names the broken rule. A failing picture shows where the
  pixels differ.

The [attached list](_assets/01MAYASRHCM067HD79STJD2AEE-decide-which-layout-tests-stay-beside-the-visual-tests/layout-tests-audit.md) names every test of A, B and C with its picture or its
missing state. The tests were sorted by hand and about 80 pictures opened. Not
every test was compared with its picture, so check a test before deleting
it. The list is from 2026-12-28. Six of its tests are gone since, and the tests
under `shared/launcher_parts/` are now in `windows/launcher/parts/`.

## Options

For the tests of A:

- Keep them all.
- Delete them after a comparison with the picture.
- Go through them and treat only some, such as those that broke often without
  a real fault.

For the tests of B:

- Keep them as they are.
- Add pictures of the missing states, beside the tests or in their place. The
  attached list proposes scenes that each cover several tests, for example a
  window at its smallest size or controls with keyboard focus. The visual tests
  are the slowest part of a test run.
- Sort out those that are not worth a check.

## Open questions

- Which of the options holds for A and for B? Both can be decided together.
- Does the macOS job of the CI have to compare pictures first?
- Which rule goes into `AGENTS.md` for new tests? It follows from the answers
  above.

## Decisions

- 2026-12-28: keep the tests of A and B for now and discuss both here.
- 2026-12-28: no rule for new tests before that.

## Relations

- Relates to: [Review all tests for behaviour that several tests cover again](01M9C13BQ6V73HZ0MMPQ3Q587D-review-all-tests-for-behaviour-that-several-tests-cover-again.md)
