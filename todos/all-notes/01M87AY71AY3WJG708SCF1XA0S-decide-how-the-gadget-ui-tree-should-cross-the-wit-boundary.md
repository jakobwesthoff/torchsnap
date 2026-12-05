---
title: "Decide how the gadget UI tree should cross the WIT boundary"
kind: investigation
component: gadget-sdk
status: needs-discussion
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

## Findings (architecture review, 2026-11-24)

- The string-kind table exists because wasmtime compares variants, records and enums by case count and name (`typecheck_variant`), so a typed tree cannot gain a kind without breaking built gadgets. WIT also has no recursive types, so even a typed tree stays a flat table with indices.
- The table is not what costs lines. Each kind is described by hand in 8 places (node, builder, `vocabulary.rs`, two encoder sites, two validator sites, `vocabulary.json`), and two test files (about 1 050 lines) keep them equal.
- (a) typed variants: reject. Breaks ADR 115's promise; the hybrid with an `extension` node carries each property twice after the first release.
- (b) JSON blob: sound, removes the forest rules and index table, but needs tolerant serde wrappers, a schema file for ADR 126 and a large test migration. Worth deciding only after the step below, while the packages are 0.x.
- (d) New in-between: a host-side builder resource, additive by functions, but more hostcalls and a second builder; not recommended now.
- Needed in every design: counts and sizes, wire rules (flat table), keys, clean text, placement, repairs (about 1 600 lines of the validator). Only about 170 lines of the validator (`Props`, `collect`, `decode`) exist because WIT no longer types the tree.
- Recommendation: keep the WIT (c). Declare each kind once as a serde struct over the prop list and derive decoder, encoder and `vocabulary.json` from it. Saves roughly 700 to 900 lines (estimate) and removes the 4-way duplication. Effort: spike S, move M.
- Open: keep the version-skew machinery (`requires-ui`, `fallback`, class; about 110 lines, unused so far)? Recommend keep. Decide the blob before 1.0? Recommend after the spike. A serde-over-props spike is needed first: serde fails whole on a bad value, today's rule repairs one property.

Full report: [UI tree wire format review 2026-11-24](_assets/01M87AY71AY3WJG708SCF1XA0S-decide-how-the-gadget-ui-tree-should-cross-the-wit-boundary/wire-format-review-2026-11-24.md)

## Decisions

- 2026-11-24, Jakob: examine option (b), the tree as one serialized blob with shared serde types, further, and compare JSON with binary formats, measured (speed, size). A spike on the throwaway branch rw-wirespike does that; the decision follows its report.
- 2026-11-24, Jakob: drop the version-skew layer (`requires-ui`, `fallback`, class): a newer gadget need not run on an older host. An older gadget must keep running on a newer host within a major version. This amends ADR 115 when the wire change lands.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
