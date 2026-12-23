---
title: "Make the Python tests of tools/ faster and their output quiet"
kind: chore
component: project
status: needs-discussion
horizon: next
origin: incident
tags: [tooling, testing, performance]
---
# Make the Python tests of tools/ faster and their output quiet

The Python tests of `tools/tests/` (`just test-tools`, part of
`just fullcycle` and so of every `just release-build`) take minutes, and on
macOS much longer than on Linux. Noticed on 2026-12-23 while building
0.18.0-beta.3 on the Mac. They also print lines that look like failures in a
run that is green. The maintainer wants to go through both together before
anything is built.

## Measured

| Machine | Tests | Skipped | Time |
|---|---|---|---|
| Linux, 4 cores (2026-12-23) | 937 | 266 | 188 s |
| GitHub's macOS runner (2026-12-22) | 937 | 52 | 505 s |
| An Apple silicon Mac, older runs with fewer tests | 687 and 697 | 6 | 285 to 356 s |

`unittest` runs the tests one after the other in one process. In
comparison, the 10092 Rust tests of the workspace ran in 32 s on the Mac.

The slowest tests on Linux, from
`python3 -m unittest discover -s tools/tests -p 'test_*.py' --durations 40`:

- `test_generate_licences.py`, `test_the_app_part_lists_sqlite`: 68.6 s, more
  than a third of the run. It generates the licence list of the whole app and
  all gadgets to look for three crate names.
- `test_bench_memory.py`: about 56 s in 12 tests, most of them 4.3 s each.
  Each starts `tools/bench-memory` with stubs.
- No other test takes more than 2.1 s.

macOS runs the tests that Linux skips. Most of
`tools/tests/test_release_recipe.py` is among them: its cases run the real
`just release-build` or `just release-publish` in a scratch git repository
with stubs, one after the other. Single runs took up to 4 s when watched on
the Mac on 2026-12-23. There is no list of durations from a Mac yet.

## Output that looks like a failure

A green run prints these lines among the dots:

- `usage: python3 -m unittest [-h] --source SOURCE [--out OUT]` and
  `error: the following arguments are required: --source`, from
  `test_build_linux_icon.py`, `test_the_tool_refuses_to_run_without_a_source`.
  It calls the tool's `main` in the test process without `--source` and
  expects the exit, but does not catch what `argparse` prints.
- `Starting torchsnap on a throw-away profile...`, three times. The test that
  lets it through is not identified.
- A `ResourceWarning`, seen in a full run on 2026-12-22. Its source is not
  identified.

## Options

These are options, not a plan.

- **Run the test files in parallel**, with a small runner over `unittest` or
  with a test runner such as pytest and its xdist plugin. It helps on every
  machine and leaves the tests as they are. Downsides: tests that measure
  time or processes (`test_bench_memory.py`, `test_memsnap.py`) can become
  flaky under load, and a test runner is a new dependency of the gate, which
  needs only the standard library so far.
- **Make the slowest tests cheaper.** The licence test could look at a
  smaller part than the whole list, and the waits of `bench-memory` could be
  shorter under test. Downside: each is work on its own, and a cheaper test
  can miss what the full run finds.
- **Share the scratch repository** of `test_release_recipe.py`, by building
  it once and copying it per test. Downside: it only helps if the setup, and
  not the recipe itself, takes the time, which is not measured.
- **Print the output of a test only when it fails**, with `unittest`'s
  `--buffer` option in `just test-tools`, or catch it in the tests named
  above. `--buffer` covers what Python itself prints, not what a child
  process writes straight to the terminal.

## Open questions

- Which tests are the slowest on the Mac? Run the command above there first.
- Is the same test slower on macOS than on Linux, or does macOS only run
  more of them?
- Does every `just fullcycle` need all of them, or do the slow ones only
  matter when their tool changed?
