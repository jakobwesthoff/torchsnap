---
title: "Give the tool tests one support module"
kind: refactor
component: project
impact: low
origin: review
tags: [cleanup, testing, tooling]
---
# Give the tool tests one support module

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code.

In `tools/tests/`, 17 files carry their own copy of the `SourceFileLoader` steps that import a tool without a `.py` suffix, `write_executable` or `write_stub` is defined five times and a `git` helper three times. Only the bundle tests share a module (`bundle_fixtures.py`).

## Proposal

`tools/tests/support.py` with `load_tool(name)`, `write_executable(path, text)` and `scratch_git(path)`; the test files import it as they import `bundle_fixtures`. While there, rename `test_cutover_recipes.py` to `test_root_recipes.py`: the cutover it is named after is done, and its header says it checks the root recipes. Two todos cite the old name.

About 100 lines go. `just test-tools` covers it.

Against it: each tool test can be read on its own today.

Effort: small.
