---
title: "A copy, hard link or swapped link of an opener passes the command opener check"
kind: bug
component: gadget-host
origin: implementation
tags: [gpui-rewrite, security, capabilities]
---
# A copy, hard link or swapped link of an opener passes the command opener check

Found while closing the symlink gap of the opener-class refusal
(`d758a1cb`, 2026-11-20, see its commit body). A `[[permissions.command]]`
rule must not run an opener (`open`, `xdg-open`, `start`), since an opener
hands its argument to any registered application. The check judges the
program by its file name, so an opener under another name that is not a
symbolic link still runs.

## Problem

The manifest refuses a rule whose `binary` has an opener's base name
(`is_opener_name` in
`crates/torchsnap-core/src/wasm/manifest/permissions/command.rs`). At run
time `CommandCap::prepare` (`crates/torchsnap-core/src/caps/command.rs`)
resolves the program with `resolve_program`, canonicalizes it and denies
the call when the canonical file name is an opener. Two cases pass:

- A copy or a hard link of an opener under another name: its canonical
  path carries the other name.
- A link changed between the check and the spawn: the child starts by the
  name the rule gives, not by the checked canonical path, so the program
  that runs can differ from the one checked.

Read in the code and stated in the commit body of `d758a1cb`, not
reproduced (2026-11-20).

## Impact

A gadget whose rule names a program that is, or later becomes, a copy of
an opener can open any file or URL with any application, past
`[permissions.opener]`.

## Suggested fix

Spawn the checked canonical path and pass the rule's name as `argv[0]`,
so the file that was checked is the file that runs. For copies and hard
links, compare the resolved file against the known opener paths by device
and inode; a copy is caught only by its content, such as a hash or the
code signature of the system's `open`.

## Open questions

- Whether catching a copy is worth a content check on every spawn.

## Relations

- Relates to: [open_path and reveal_path lack a root constraint, and the open_url wildcard skips URL parsing](01KWH4J9BPTRAYF451YZD2145N-open-path-and-reveal-path-lack-a-root-constraint-and-the-open-url.md), the opener permission a rule must not bypass
