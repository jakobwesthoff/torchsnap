---
title: "Add a startup self-check for loaded versus enabled gadgets"
kind: improvement
component: gadget-host
tags: [error-handling]
---
# Add a startup self-check for loaded versus enabled gadgets

Observed on 2026-09-22 with the hardened runtime and none or only some of
the ADR 0046 entitlements: every bundled gadget failed to load. The
process stayed alive, control-socket requests were answered, the launcher
opened, but no gadget worked. Only `vmmap` showed it: no gadget `.cwasm`
file was mapped executable (0 of 6, against 6 of 6 without the hardened
runtime). ADR 0046's entitlements fix that cause. A future cause
(entitlement change, wasmtime upgrade, disk problem) would show up the
same way.

## What exists

A single gadget that fails to load or enable is already visible:

- A load failure reaches the host as an `Err` from `Gadget::enable`. The
  host keeps it per gadget and shows it under the gadget's switch in
  Settings with a Retry button (ADR 0063, ADR 0064). The launcher shows
  a notice under the search row ("Clipboard failed to start", "2 gadgets
  failed to start") with buttons to open the Gadgets page and to dismiss it.
- A gadget the loader skips is recorded in `GadgetHost::load_failures()`
  and shown as "<name> could not be loaded: <reason>" in the notice and
  on the Gadgets page.
- A component that cannot be compiled, including a corrupt cache file
  followed by a failing recompile, fails `enable()` with one message,
  "<name> could not be compiled: <reason>" (`CachedComponent`).

The launcher notice is built in `Launcher::gadget_problems` and
`Launcher::refresh_notice` (`crates/torchsnap-app/src/windows/launcher/mod.rs`,
checked on R3's branch `rw-r3async`, 2026-11-20). Several problems fold
into one line by kind: "N gadgets could not be loaded", "N gadgets
failed to start", "N gadgets failed to start or load", the crash text,
or "N gadgets have a problem".

## Remaining

Every gadget failing at once is still reported like any other count of
failures ("6 gadgets failed to start"), with no sign that the whole host
is broken and no comparison with how many gadgets there are. Add a check after
startup that compares the number of gadgets loaded with the number
enabled. When all, or an unusually large share, failed, say so once and
point to the log, instead of leaving it to the per-gadget notices.
Decide what counts as "unusually large" and where the message appears
(launcher notice, Gadgets page banner, or both).

The count of loaded gadgets is on the host (`GadgetHost`, its slots and
`load_failures()` in `crates/torchsnap-core/src/gadget_host.rs`); the
notice side needs the total next to the failures it already reads from
the gadgets model (`crates/torchsnap-app/src/models/gadgets.rs`). A test
in the launcher's notice tests: with every WASM gadget failing, the
notice names the host failure and points to the log.
