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
176 hits (`s`). The count grows with the hits, as each hit's texts and
actions are copied into its result. Before the catalog was a shared slice
the same search made about 4100 allocations.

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
