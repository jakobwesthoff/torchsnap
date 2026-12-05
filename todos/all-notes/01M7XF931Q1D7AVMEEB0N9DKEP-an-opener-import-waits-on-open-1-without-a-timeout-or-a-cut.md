---
title: "An opener import waits on open(1) without a timeout or a cut"
kind: bug
component: gadget-host
origin: implementation
tags: [gpui-rewrite, capabilities, concurrency]
---
# An opener import waits on open(1) without a timeout or a cut

Found while crediting the opener imports' wait as time in the host
(`1b3b1320`, 2026-11-20). The `opener` imports `open-url`, `open-path`
and `reveal-path` run `/usr/bin/open` and wait for it to exit with no
timeout. Neither the call's ceiling (ADR 0118) nor the abort of a
turn-off or quit (ADR 0119) ends that wait, so an open(1) that does not
return holds the gadget's call thread until it exits.

## Problem

`crates/torchsnap-platform/src/macos/opener.rs`, `open_with`, starts the
program with `Command::status`, which blocks until the child exits. The
host import (`crates/torchsnap-core/src/wasm/runtime/host/opener.rs`)
holds a `host_wait()` guard around the call, so the wait is not charged
to the guest's limit; a call past its ceiling stops only once the opener
call has returned. ADR 0118 lists the opener call among the waits the
ceiling does not cut. Read in the code; whether open(1) can wait
unboundedly (a prompt, an app that hangs while it launches) is not
measured (2026-11-20).

## Impact

Turn-off and quit go on after their bounded waits (ADR 0119), but the
stuck call keeps its thread and the instance's store until open(1)
exits, and the gadget's capabilities are released only then.

## Suggested fix

Spawn open(1) and wait for it against the call's ceiling and its abort
flag; on either, kill the child and return an error. Measure first
whether open(1) can block at all, to decide whether this is worth more
than a note in ADR 0118.

## Relations

- Relates to: [open_path and reveal_path lack a root constraint, and the open_url wildcard skips URL parsing](01KWH4J9BPTRAYF451YZD2145N-open-path-and-reveal-path-lack-a-root-constraint-and-the-open-url.md), the same opener imports
