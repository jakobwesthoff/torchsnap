---
title: "The full wasm test run of torchsnap-core aborts now and then"
kind: bug
component: gadget-host
origin: implementation
tags: [testing, gpui-rewrite]
---
# The full wasm test run of torchsnap-core aborts now and then

Seen on 2026-11-20 on branch `rw-r3async` (step R3 of the gadget rebuild): `cargo test -p torchsnap-core --lib 'wasm::'` sometimes ends with the test binary itself killed, not a failing test: `process didn't exit successfully: ... torchsnap_core-... 'wasm::' (signal: 6, SIGABRT: process abort signal)`. Two of about four full runs aborted; each module (`bridge`, `host`, `bounds`, `tests`, `events`, `request`) passes alone, and a rerun of the full set passes. The cause is not established.

## What is known

- The aborting run's last lines are ordinary passes in `wasm::source::tests` and `wasm::runtime::tests`; no test reports a failure before the abort.
- Both passing and aborting runs print `memory allocation of 536870912 bytes failed` (three times) and once `memory allocation of 208000000 bytes failed`. The 512 MiB lines come from the `bounds-gadget` test fixture's guest, whose 512 MiB grow is refused on purpose (`crates/torchsnap-core/src/wasm/runtime/bounds_tests.rs`). The 208 MB line is not traced yet. These lines alone do not abort the binary.
- Suspects, unverified: a host-side allocation failing under memory pressure while several memory-heavy tests run in parallel (Rust aborts the process on a failed host allocation), or a thread of the new lane or epoch ticker panicking during teardown.
- Evidence logs (copied from the agent's scratchpad): `plans/evidence/rw-r3async-wasm-run-s1.log` and `plans/evidence/rw-r3async-wasm-run-s2-sigabrt.log` in the GPUI rewrite logbook.
- It kept happening for the rest of R3 and was not fixed there: the first full `wasm::` run of the checks for `df8daf24`, `b3cd019d`, `c3218371` and `eae75da9` died this way and a rerun passed. Kept in the logbook as `plans/rw-r3async-check-<hash>-sigabrt-1.log` (`-sigabrt-first-run.log` for `df8daf24`). R3's log blames memory pressure from the bounds tests; that is still a guess.
- A search of R3's sources (`crates/`, `gadgets/`) finds no constant that explains the 208 MB allocation.

## Impact

`just fullcycle` and the lead's merge gates can fail at random on a correct tree, and a real abort could hide among reruns.

## Suggested next step

Reproduce on the `gpui-rewrite` tip after R3 merges (several full `wasm::` runs), with `RUST_BACKTRACE=1` and `--test-threads` lowered, to tell memory pressure from a panic in a background thread. If memory pressure, run the memory-heavy bounds and source tests serially (a shared lock in the test module) or shrink their sizes.
