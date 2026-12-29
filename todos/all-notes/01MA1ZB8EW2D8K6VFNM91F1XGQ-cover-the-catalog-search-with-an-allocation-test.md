---
title: "Cover the catalog search with an allocation test"
kind: chore
component: gadget-host
impact: low
origin: discussion
tags: [performance, testing]
---
# Cover the catalog search with an allocation test

No test counts the allocations of the catalog search, so a change that
brings back a copy per entry and keystroke passes every test. Decided on
2026-12-17 to add one, as `crates/torchsnap-base/tests/search_allocations.rs`
does for the console filter.

## Today

`GadgetHost::search_catalogs_static` in
`crates/torchsnap-gadget-host/src/lib.rs` runs on every keystroke without
a prefix. A measurement on 2026-12-17 over an app launcher catalog of 240
apps, one release build on the Linux development machine, counted 58
allocations for a query with one hit (`Safari`) and 2337 for one with
176 hits (`s`). These counts were taken while each hit's texts and actions were copied into
its result. Since `25eb87450` and `b56ff291b` a hit points into the published
list (`Hits::matched` in
`crates/torchsnap-gadget-services/src/host_api/commands/types.rs`), so a match
copies no entry. The counts have not been measured since.

## Proposal

A test binary of its own with a counting global allocator per thread,
like `search_allocations.rs`, since a global allocator is process-wide.
It asserts a bound per hit plus a fixed part, over a catalog where most
entries miss.

`search_catalogs_static` is private. The test needs a seam: a public,
doc-hidden entry point, or a test-support function in the crate behind a
feature that the integration test enables.

## Done when

- A test fails when the catalog search allocates per entry that misses.
