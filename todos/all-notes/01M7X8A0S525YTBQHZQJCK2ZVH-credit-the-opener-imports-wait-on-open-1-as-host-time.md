---
title: "Credit the opener imports' wait on open(1) as host time"
kind: bug
component: gadget-host
impact: high
origin: review
tags: [gpui-rewrite, rewrite-review, capabilities]
---
# Credit the opener imports' wait on open(1) as host time

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (finding O2, step U2). The gadget opener imports block on `/usr/bin/open` but charge that wait to the guest's time limit, so a slow open can make the host turn a working gadget off as crashed.

## Problem

`crates/torchsnap-core/src/wasm/runtime/host/opener.rs` (around lines 33-58): `open_url`, `open_path` and `reveal_path` call the platform opener synchronously (`crates/torchsnap-app/src/adapters/host_services.rs` around 159-176; `crates/torchsnap-platform/src/macos/opener.rs`, `open_with`, `Command::status`) and take no `budget.host_wait()` guard. Only the WASI poll (`wasi_bounds.rs` around 68), `http.rs` (around 98), `website_metadata.rs` (around 45) and `command.rs` (around 108) credit their wait. `execute` has a 2 s limit (`limits.rs` around 270-271). When open(1) waits past it, the next epoch check after the import traps, `InstanceSlot::quarantine` runs, and `crash_hook` (`gadget_host.rs` around 500-547) turns the gadget off and stores `enabled.<id> = false`. ADR 0118 ("Time in the host") lists the crediting imports and calls every other host call guest compute. Read in the code, 2026-11-20; how long open(1) waits for an app launch is a hypothesis, not measured.

## Impact

Open URL (`gadgets/open-url/src/lib.rs` around 175) or bangs: the user presses Enter, the default browser is not running and its cold launch keeps open(1) busy for over 2 s, or a Gatekeeper prompt or a slow Finder holds `open_path` or `reveal_path`. The URL opens, and the gadget is reported as crashed and stays off after a restart, although it computed nothing.

## Suggested fix

The three opener imports take `let wait = self.budget.host_wait();` around the call, as `http.rs` does. ADR 0118 and the changelog name the opener among the waiting imports; the ceiling still bounds the wait. Check every other import that waits on a process or another thread against the same rule; the clipboard write stays guest time unless it can block.

## Test

- A bounds test: a fake opener that sleeps 3 s inside `open_url`, called from a bounds-gadget `execute` under the 2 s limit, returns Ok (today the call traps with "ran longer than its time limit of 2 s").
- A unit test in `host::opener`: the budget's credited wait grows by the fake's sleep.
