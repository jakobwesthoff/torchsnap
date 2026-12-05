---
title: "Decide how the gadget UI tree should cross the WIT boundary"
kind: investigation
component: gadget-sdk
origin: review
tags: [gpui-rewrite]
---
# Decide how the gadget UI tree should cross the WIT boundary

ADR 115 makes the gadget UI tree cross WIT as node kind names with
property lists, plus `extension` cases for events, effects and
subscriptions, because wasmtime compares WIT types exactly and any new
case or field would stop older gadgets from loading. What WIT no longer
checks, code checks at run time: vocabulary, validator, encoder and the
checked tree, estimated at about 4 500 lines in the 2026-11-24 size
review. Part of that check is needed anyway, since a gadget's tree is
untrusted input. Jakob asked on 2026-11-24 what the table brings and
whether it can be solved better, and chose a targeted investigation.

## Options to compare on the real code

- **a) Typed WIT variants** for nodes, events and effects: less run-time
  checking, but every new component breaks every gadget built before it,
  or the host loads several WIT versions side by side.
- **b) The tree as a serialized blob** (JSON or a binary format) with
  serde types shared by SDK and host: additive evolution through serde
  defaults and ignored unknown fields; decoding and much of validation
  derived instead of hand-written; but WIT no longer shows the tree,
  authors in other languages need a schema, and errors appear at
  decoding.
- **c) The current design** (ADR 115).

## Deliverable

For each option: which code goes, which stays (the untrusted-input
checks stay in any design), what authors and the additive promise of
ADR 115 lose or gain, the effort of a migration, and a recommendation.
Jakob decides; a change of design becomes a new ADR amending ADR 115.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
