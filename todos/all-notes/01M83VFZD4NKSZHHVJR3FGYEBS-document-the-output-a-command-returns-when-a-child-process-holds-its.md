---
title: "Document the output a command returns when a child process holds its pipes"
kind: docs
component: project
origin: implementation
tags: [gpui-rewrite, capabilities]
---
# Document the output a command returns when a child process holds its pipes

Follow-up of the flaky-command work (2026-11-21). The command capability gives the output pipes a 500 ms grace after the command exits (`PIPE_DRAIN_GRACE` in `crates/torchsnap-core/src/caps/command.rs`). When a process the command started still holds the pipes at the end, the call returns the exit status and the output read until then, and the host notes it internally as `output_incomplete`. ADR 0102 states this; the author docs do not.

## Scope

In `../torchsnap-docs` (branch `next`, never `main`; unreleased work), `src/content/docs/development/interfaces/imports.mdx`, section "## Command": add one sentence that a command which exited returns its exit status and the output read within 500 ms after the exit, even when a process it started holds the pipes, so the output can be cut short. Place it by the `command-result` field table. The 0.11.0 API has the field `output-incomplete` in `command-result` (`gadgets/gadget-sdk/wit/deps/host/host.wit`), true when the output was read within the 500 ms after the exit while a process still held the pipes; the sentence names it and the SDK's `CommandResult` field.

Follow `../torchsnap-docs/CLAUDE.md` for the branch and the build.

## Done when

The sentence is on `next`, matches ADR 0102, `host.wit` and the code, and the docs build passes.

## Relations

- Relates to: [Make both gadget packages 1.0.0 with the additive-only promise](01M7V7V4PMH270VXMTR8972F2S-make-both-gadget-packages-1-0-0-with-the-additive-only-promise.md)
