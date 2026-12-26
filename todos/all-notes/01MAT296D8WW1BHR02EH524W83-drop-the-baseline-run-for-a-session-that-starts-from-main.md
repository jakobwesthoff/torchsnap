---
title: "Drop the baseline run for a session that starts from main"
kind: chore
component: project
status: needs-discussion
origin: review
tags: [cleanup, testing, tooling]
---
# Drop the baseline run for a session that starts from main

From the cleanup review of 2026-12-26, found by one reviewer. AGENTS.md asks every session to run `just fullcycle` before its first change, also when it starts from a commit that has just passed that run.

## Changes a rule

- **The rule.** AGENTS.md, "Tests and quality gates", first bullet:

  > At the start of a session, before the first change that can affect the gates' outcome, run `just fullcycle` once to get a baseline. If the baseline already fails, tell the user what fails and propose fixing it before starting the other work.

- **What it wanted.** A failure that was there before must not be mistaken for one of the new change.
- **What it costs today.** One full run per session. On GitHub's macOS runner a full run takes about 36 minutes, up to 67 with a poor cache (`.github/workflows/ci.yml`). `just test-tools` alone took 188 s on a Linux machine with four cores.
- **Why change it.** "Workflow" in the same file already demands the full run before code lands on `main`, and "Keep every quality gate green on `main`". So the answer for `main` is known before the run starts.
- **What would be lost.** A broken machine setup, or two branches that pass alone and fail together, shows up later, at the first test run or at the full run before landing.
- **The new text:**

      - Work that starts from `main` needs no full run before the first
        change, as every code change there has passed `just fullcycle`.
        Run it once first when you start from a branch whose last full run
        you don't know, or on a machine or toolchain that has not built
        this repository before. If it fails, tell the user what fails and
        propose fixing it before starting the other work.
      - When a test fails that your change should not touch, run that test
        on the commit you started from before you look for the cause.

The first bullet of "Workflow" stays. It already says which smaller checks are enough for a commit on a work branch.

## To decide

1. The text above. I recommend it. It removes the run and keeps the reason for it, since the second bullet answers "was it broken before?" with one test.
2. Accept a green CI run for the commit as the baseline. It is stricter on paper. But a commit that is not pushed yet has no CI run, and CI leaves out the macOS screenshot references.
3. Keep the rule.

Best argument against it: an agent that skips the run on a broken setup may spend longer on a false trail than the run would have cost.

Effort: small.

## Relations

- Relates to: [Make the Python tests of tools/ faster and their output quiet](01MAJ9197RPJNESRH0RHP2K6S1-make-the-python-tests-of-tools-faster-and-their-output-quiet.md), a large part of the run's time
- Relates to: [Carry the build and gate savings found on the Linux machine over to the Mac](01M8AF42Z9NQCB0A08BPD0290C-carry-the-build-and-gate-savings-found-on-the-linux-machine-over-to-the.md), which records the test tiers
