---
title: "Document the output a command returns when a child process holds its pipes"
kind: docs
component: project
origin: implementation
tags: [gpui-rewrite, capabilities]
---
# Document the output a command returns when a child process holds its pipes

Follow-up of the flaky-command work (2026-11-21). The command capability gives the output pipes a 500 ms grace after the command exits (`PIPE_DRAIN_GRACE` in `crates/torchsnap-core/src/caps/command.rs`). When a process the command started still holds the pipes at the end, the call returns the exit status and the output read until then, and the host notes it internally as `output_incomplete`. ADR 0118 states this; the author docs do not.

## Scope

In `../torchsnap-docs` (branch `next`, never `main`; unreleased work), `src/content/docs/development/interfaces/imports.mdx`, section "## Command": add one sentence that a command which exited returns its exit status and the output read within 500 ms after the exit, even when a process it started holds the pipes, so the output can be cut short. Place it by the `command-result` field table. The sentence is rewritten once the lockstep adds a result field for this (see Relations).

Follow `../torchsnap-docs/CLAUDE.md` for the branch and the build.

## Done when

The sentence is on `next`, matches ADR 0118 and the code, and the docs build passes.

## Relations

- Relates to: [Fold the API review into the 1.0 lockstep before the freeze](01M7YR14P0P6J3BVEC4KSV357Y-fold-the-api-review-into-the-1-0-lockstep-before-the-freeze.md)
