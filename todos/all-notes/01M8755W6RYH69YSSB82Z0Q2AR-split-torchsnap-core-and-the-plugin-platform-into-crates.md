---
title: "Split torchsnap-core and the plugin platform into crates"
kind: investigation
component: gadget-host
origin: discussion
tags: [gpui-rewrite, migration, performance]
---
# Split torchsnap-core and the plugin platform into crates

torchsnap-core is one crate of 159 000 lines (39 432 production, about
99 000 test, 2026-11-24). Every change rebuilds all of it, including every
mutant of a mutation run, and its tests cannot run apart. Jakob agrees to
split it, and the plugin platform in particular, for structure, separate
tests and build speed. First proposal (lead, to check in the review):
wasm host runtime, storage and SQL, capabilities, install and catalog,
updates, console. Also look for repeated structures in the platform (for
example the per-capability start, take and error code of command, HTTP
and website metadata). Result: a crate map with dependencies and the
order of the moves.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
