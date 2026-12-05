---
title: "Drop the shell-command walker that checks just doctor against everything fullcycle calls"
kind: chore
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, tooling, simplification]
---
# Drop the shell-command walker that checks just doctor against everything fullcycle calls

`tools/tests/test_doctor_coverage.py` is 785 lines: about 500 lines of a heuristic shell and Python parser that follows `just fullcycle` through recipes and scripts to list every program it starts, and 27 tests of that parser. They serve one check, that `just doctor` names every such program. That check runs on macOS only, and the parser's own header says that a tool it misses "is caught the first time somebody's fresh checkout fails, as before". The case it guards already ends in a clear error.

## Finding

`tools/tests/test_doctor_coverage.py` (4 commits, first `9a4f92875` on 2026-11-18):

- Helpers from line 107 to 530: `render`, `shebang_interpreter`, `recipe_text`, `without_heredocs`, `matching_paren`, `scan`, `commands`, `command_list` (about 100 lines on its own), `just_target`, `reachable`, `script_tools`, `called_tools`, `doctor_tools`, `uncovered`. They read `just --dump --dump-format json`, split pipelines, `&&`, `$(...)`, backticks, `if`/`for`/`case` bodies, `env`/`exec`/`xargs` wrappers and `subprocess.<call>([...])` in Python tools.
- A `NOT_CHECKED` table of shell builtins, POSIX utilities and other exempt programs, each with a reason.
- Tests: `CommandsTest`, `JustTargetTest`, `RecipeTextTest`, `ReachableTest`, `ScriptToolsTest`, `DoctorToolsTest`, `UncoveredTest` (25 tests of the parser and the table) and `FullcycleTest` (two tests on the real repository), the class decorated `@unittest.skipUnless(sys.platform == "darwin", MACOS_ONLY)` because `fullcycle` ends in the macOS-only `bundle-smoke`.
- `just/doctor.just` has 16 `check` lines.

The heuristic's documented blind spots (its module docstring): a program held in a variable, `eval`, `bash -c '...'`, a list passed to `subprocess` through a variable, programs started by other programs.

## Why it is worth less than it costs

The case: someone adds a program to a recipe that `fullcycle` runs and forgets the `check` line in `just doctor`. On a fresh checkout `just doctor` then passes and `fullcycle` stops at that recipe with the shell's "command not found" naming the program. That is one round trip for one person, with an error that says what to install. Against it: a parser of shell that the test suite maintains and tests, a table of exemptions that grows with every new utility a recipe uses, and a red test on every recipe change that adds a command until the table or doctor is edited. On Linux, where the work happens now, the one check that matters is skipped, so only the 25 parser tests run there: they test the test.

## Proposal

Delete `test_doctor_coverage.py`. Keep `just doctor` as a hand-kept list; a tool it misses shows up as "command not found" in `fullcycle`, which is the error the walker was built to avoid.

Alternative, if the guarantee is wanted: let `fullcycle` start with `just doctor` (a few seconds), so a fresh checkout learns everything doctor knows before the long steps. That does not find a tool doctor forgot either, but it puts the existing list to use without a parser.

What would be lost: the warning at test time, before anyone hits the missing tool. With one maintainer and one Linux and one Mac machine, the first person to hit it is the one who added the tool.

## Effort and risk

Small. Delete one file; check that no other test or doc names it (`rg test_doctor_coverage`, `docs/development.md`).

## To assess

- Has the check ever caught a missing doctor line since 2026-11-18, outside the commit that added the tool? The git log of `just/doctor.just` next to this file would show it.
- Is the case "a fresh checkout on a new machine" frequent enough to want doctor complete by test? A CI runner starts fresh on every push and installs its tools by hand in `ci.yml`, so it does not rely on doctor either.

Found by Opus in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small. Holds (27 parser tests, 29 in all).
- The alternative (start `fullcycle` with `just doctor`) is cheap and worth adding in the same step.
