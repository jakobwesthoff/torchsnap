---
title: "Name each window by one id instead of a Tauri label beside its name"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification]
---
# Name each window by one id instead of a Tauri label beside its name

The window registry gives the launcher and the console two names each:
the label the Tauri build used (`main`, `devtools`) and the window's own
name (`launcher`, `console`). The control channel lists the label and
accepts either. Nothing outside this repository builds on the control
channel yet (nothing is released that users build on), so the Tauri
label is kept for compatibility only, which is no reason to keep it.

## Finding

- `crates/torchsnap-app/src/shell/spec.rs` lines 26 to 38: `label()`,
  "kept from the Tauri build": `Launcher => "main"`, `Console =>
  "devtools"`.
- Same file, lines 65 to 72: `from_name` accepts the label or the
  `Debug` name in any case (`name.eq_ignore_ascii_case(&format!("{id:?}"))`),
  so `main`, `Launcher`, `launcher` and `LAUNCHER` all name one window.
- Used by `shell/registry.rs` line 604 (the `windows` listing) and
  `adapters/control_host.rs` line 154; documented in
  https://docs.torchsnap.app/control-api/commands/#windows; pinned by
  `crates/torchsnap-app/tests/control.rs` (lines 344 to 454 use `main`).
- On the side, in the same registry: `created` and `counted`
  (`shell/registry.rs` lines 72 to 76, 329 to 330) feed `created_count`
  (line 647), which only `windows/update/tests.rs` lines 684 and 697
  read.

## Why it is worth less than it costs

The case served is a script written against the Tauri build's control
channel. Two names per window cost a lookup rule, a doc that shows one
name while the code takes four spellings, and the reader's question why
the launcher is "main".

## Proposal

One lowercase id per window, the same in the listing and in requests:
`launcher`, `settings`, `console`, `update`, `welcome`. `from_name` does
an exact match. Update the docs site page `control-api/commands.mdx`
(torchsnap-docs) and the control tests.
Separately: drop `created`/`counted` and test the update window's reuse
by its handle instead, or keep them if the control channel's status is
meant to report them (it reports `shown_count` only today).

What breaks: any local script that calls the control channel with
`main` or `devtools`.

## Effort and risk

Small. The Torchsnap Commands gadget has an entry with id `devtools`
(`gadgets/app-torchsnap-builtin-commands/src/lib.rs`), which may be
unrelated to the window id but reads like it.

## To assess

- Does any tool in `../torchsnap-docs` or `../torchsnap-web`, or the
  maintainer's own scripts, call the control channel with `main`?

Found by Opus in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do for the window id. Drop the side proposal on `created`/`counted`: the check found `created_count` read about ten times in `shell/registry_tests.rs` and in the launcher tests, not only the update window's two.
- Check the maintainer's own scripts for `main` or `devtools` before the change.
