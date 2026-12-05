---
title: "Bound guest fuel, memory, time and file reads before gadgets draw UI"
kind: feature
component: gadget-host
status: blocked
origin: discussion
tags: [gpui-rewrite, api-design, security, performance]
---
# Bound guest fuel, memory, time and file reads before gadgets draw UI

Step U2 of the gadget UI and API plan.

Puts the guest bounds in place right after the new interface and before any gadget draws UI. Today a guest runs with no CPU, memory or lift limit and `filesystem.read_file` has no type or size check. Architecture 14.2 U2, 9.11, 17.4.

## Scope

All in `crates/torchsnap-core`, no WIT change.
1. Hostcall fuel: wasmtime 49 charges every string and list it lifts from the guest against the store's hostcall fuel, 128 MiB by default (`DEFAULT_HOSTCALL_FUEL`, `wasmtime-49.0.5/src/runtime/component/store.rs:27`); the budget starts afresh for each call, also for the results of an export, and data from host to guest is not charged. Core never sets it. Set 48 MiB per store (first value) for every export of the gadget. It must stay above the SDK's per-update image budget (32 MiB) plus the tree's text cap (2 MiB) plus a margin. Exhaustion fails the lift, which is ADR 0112's path (the crash path that turns the gadget off). A list of a million entries can point at one large string, so guest memory does not bound the copy.
2. Memory limit with `StoreLimits` through `Store::limiter`. Today `instantiate` creates the `Store` without a limiter (`crates/torchsnap-core/src/wasm/runtime/engine.rs`, around line 171).
3. Time bound on guest compute. Hypothesis until the spike runs: an epoch deadline (`Config::epoch_interruption`), if Winch handles it at wasmtime 49.0.5, else wasm fuel (`Config::consume_fuel`, `Store::set_fuel`). The deadline (or fuel budget) is set before every export call on every thread that calls the guest, since wasmtime traps at once otherwise (`runtime/store.rs` around line 1107). First values: 2 s for UI calls, `search` and `disable` (gadget-scope `stop`), 10 s for `enable`/`start`, `gadget-events` and `stats`. A host ticker thread drives the epochs. With fuel as the fallback, the 2 s and 10 s classes become per-call fuel budgets that U0 calibrates against those times on the bench, since fuel counts instructions, not time. Expiry, also in `disable`, takes ADR 0112's crash path and surfaces as "gadget misbehaved" through the existing gadget-error path (architecture 9.11 point 2, 6.12). The engine is configured in `WasmRuntime::new` (`engine.rs`, around lines 60 to 71). A deadline does not stop a call that sits in a host import.
4. Hardened `filesystem.read_file` (today `std::fs::read` on any path the allowlist passes, `crates/torchsnap-core/src/caps/filesystem.rs`, around lines 116 to 124, so a FIFO blocks the lane): regular files only, checked after canonicalising; opened without blocking; a file over 16 MiB (first value) is refused. The `..` path rule for asset paths of the todo on display names and link hosts is part of the hardened file reads. The refusal of a dataless (iCloud) file inside UI calls, with an error that points to a task, applies from the launcher-views step, since UI calls do not exist yet.
5. Fixtures with tests: a gadget that loops, one that grows its memory, one that returns an aliased-string list (many entries pointing at one large string), next to `crates/torchsnap-core/tests/fixtures/trapping-calls-gadget`. A gadget looping in `update` must not block disable or quit (architecture 9.12).

6. A host default response cap of 16 MiB for gadget HTTP. A guest's `max_body_size` may lower it, never raise it; a response over the cap is an `http-error`. Today the body is unbounded: `DEFAULT_MAX_SIZE = u64::MAX` in `crates/torchsnap-core/src/network/http.rs`, and `crates/torchsnap-core/src/caps/http.rs` uses only the guest's `max_body_size`.

## Breaks

No builds outside the repository are affected (none exist before U7), and no WIT change; bundled gadgets and fixtures need no rebuild for this step.

## Decisions

- 2026-11-20: guest bounds yes, in this step, before any gadget-drawn UI (Q27); from the earlier steps U2 and U8.
- 2026-11-20: the budget values (48 MiB fuel, 16 MiB read cap) are first values, checked against real gadgets later (architecture 17.2, 17.4).
- 2026-11-20: the refusal of blocking network and command imports inside UI calls comes with the launcher-views step; the network and command ones go entirely in the async step (Q37).

- 2026-11-20, Jakob: if the spike shows that neither epochs nor fuel bound guest time under Winch, our own views are built anyway and a working time limit becomes a precondition of the third-party readiness step.

## Open questions

- Epoch deadline or wasm fuel for item 3: the spike's result decides.
- The cap values against real gadgets are unverified.

## Done when

- Tests: the looping fixture is stopped and the gadget is reported misbehaving; the memory-growing fixture hits the limit; the aliased-string fixture fails the lift at 48 MiB; `read_file` refuses a FIFO, a directory, a symlink resolving to a non-regular file and a file over 16 MiB, and still reads a regular file under the cap; an HTTP response over 16 MiB is an `http-error`, a guest `max_body_size` below the cap is honoured and one above it is clamped.
- A gadget looping in `update` does not block disable or quit.
- `just fullcycle` green; CHANGELOG entry.
- The todo "No CPU or memory limits on WASM guest execution" is deleted with its references handled once this lands (the maintainer's call; it also carries the hostcall fuel).

## Relations

- Part of: [Rebuild the gadget API and gadget UI on one declarative model](01M7V7NPYBDJYBJDA0HGQHS6R5-rebuild-the-gadget-api-and-gadget-ui-on-one-declarative-model.md)
- Depends on: [Give gadgets the new interface with optional exports and effects](01M7V7QEP11PYST6WWFNDR3V9Y-give-gadgets-the-new-interface-with-optional-exports-and-effects.md)
- Depends on: [Spike the open technical questions of the gadget API rebuild](01M7V7PC1ZG5TZC4MGAA1H4KR6-spike-the-open-technical-questions-of-the-gadget-api-rebuild.md)
- Relates to: [Check gadget display names, link hosts and parent segments in asset paths](01M7TY9C88NCKG34QE7NA8QSA5-check-gadget-display-names-link-hosts-and-parent-segments-in-asset-paths.md)
- Relates to: [No CPU or memory limits on WASM guest execution](01KWFZ4KKAQ7SPWNM2NCKET1GD-no-cpu-or-memory-limits-on-wasm-guest-execution.md)
- Relates to: [Add host-side cancellation to blocking host imports](01KQF7H3R969ZKC9G2QMK7FBSR-add-host-side-cancellation-to-blocking-host-imports.md)
