---
title: "Return errors where gadget input or the clock can break an expect"
kind: bug
component: gadget-host
impact: high
horizon: next
origin: review
tags: [gpui-rewrite, error-handling, security]
---
# Return errors where gadget input or the clock can break an expect

Found on 2026-11-16 by the error-handling refactor (rw-errors part 7, plan commit 18, "say why each expect cannot fail"): four `expect` calls in core can fail, so no honest reason exists for them and the agent left them unchanged. Two of them are reachable from gadget code, so a WASM gadget can panic the host. Read in the code, not reproduced.

## Problem

- `crates/torchsnap-core/src/wasm/runtime/host/sql.rs`, the SQL handle allocation (`.expect("allocate SQL handle in resource table")`): a gadget that opens about a million handles fills wasmtime's resource table and the push panics. Reachable from guest code.
- `crates/torchsnap-core/src/storage/sql_storage.rs`, `expand_params`: SQL with more `?` placeholders than parameters panics while expanding. The SQL comes from the gadget. Reachable from guest code.
- `crates/torchsnap-core/src/frecency/mod.rs` `now_ms`: `.expect("system clock before Unix epoch")` panics on a clock set before 1970.
- `crates/torchsnap-core/src/caps/http.rs`: the lazily built insecure-TLS client (`insecure_client`) uses a builder whose `build()` can fail; it is `expect`ed.

## Impact

A gadget can crash Torchsnap with ordinary capability calls (the two SQL cases), which breaks the sandbox promise that a faulty gadget only fails itself. The other two crash the app in rare environments.

## Suggested fix

Return the capability's error to the guest instead of panicking (a "too many open handles" SQL error; a parameter-count error naming placeholders and parameters), treat a pre-1970 clock as time 0 or an error that frecency logs and skips, and turn a failed client build into an `HttpCapError`. Test each with a red test first (a fake table at capacity, SQL with one `?` and no params, an injected clock, a failing builder seam). Fits plan commit 18 of the error-handling refactor.

## Relations

- Relates to: [Finish the error-handling refactor](01M7JGR9VH3TWPSY79WK2GYDKS-finish-the-error-handling-refactor.md), plan commit 18 found these
