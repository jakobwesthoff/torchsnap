---
title: "Reduce the gallery to a render harness for visual tests"
kind: refactor
component: ui
origin: discussion
tags: [gpui-rewrite, testing]
---
# Reduce the gallery to a render harness for visual tests

The gallery in `crates/torchsnap-ui/src/gallery` (1 888 production lines,
2026-11-24) is unusable as a tool (its window does not scroll and is too
small), and its only real consumer is the visual test
`crates/torchsnap-ui/tests/visual.rs`, which renders all 134 stories in
light and dark against 268 reference PNGs. Delete the gallery window and
move the stories into the visual tests, so the library's production code
holds no test scenes.

## Goal

- Delete `examples/gallery.rs` and the `Gallery` window code.
- Move the story files and `src/test_support/visual.rs` into
  `crates/torchsnap-ui/tests/visual/`. Every reference PNG stays
  byte-identical; that is the acceptance check.
- Remove the `src/gallery/` exemption from the product-word rule in
  `crates/torchsnap-app/tests/architecture.rs` (`UI_WORD_EXEMPT`).

About 165 lines leave the repository and about 2 000 leave the crate's
`src`. One `pub(crate)` item used by a story would block the move to
`tests/`; the review read only import lines, so check each story's
imports first.

## Findings (architecture review, 2026-11-24)

- Nothing in torchsnap-app uses the gallery; the example window is the
  only code that opens it; no story is unused.
- Effort: S for the deletion, M for the move.
- Not checked: nothing built or run; the window's scroll fault was not
  diagnosed (moot once the window is gone).

Full report: [Gallery review 2026-11-24](_assets/01M8755VV1V3FJQ9WKTKPHYV9T-reduce-the-gallery-to-a-render-harness-for-visual-tests/gallery-review-2026-11-24.md)

## Decisions

- 2026-11-24, Jakob: delete the gallery window (`examples/gallery.rs`).
- 2026-11-24, lead: move the stories and the visual harness into
  `crates/torchsnap-ui/tests/visual/`, with every reference PNG unchanged
  as the acceptance check.
- 2026-11-24: no GPUI Kit dependency (ADR 131), so the harness needs no
  room for Kit scenes.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
