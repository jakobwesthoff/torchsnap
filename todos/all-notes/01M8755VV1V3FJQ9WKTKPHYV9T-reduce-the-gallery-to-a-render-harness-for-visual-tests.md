---
title: "Reduce the gallery to a render harness for visual tests"
kind: investigation
component: ui
status: blocked
origin: discussion
tags: [gpui-rewrite, testing]
---
# Reduce the gallery to a render harness for visual tests

The gallery in crates/torchsnap-ui (1 888 production lines, 2026-11-24)
shows our components in variants. Jakob opened it once: unusable as a tool
(the window does not scroll and is too small for everything). It seems to
serve visual tests only, which is worth keeping: renderable examples to
compare. Find out what `just test-visual` actually uses (the gallery, the
app's screenshot scenes, or both), and shrink the gallery to what visual
tests need, or drop it. Whether it stays relevant depends on the GPUI Kit
decision.

## Findings (architecture review, 2026-11-24)

- Result: the gallery has one real consumer, `tests/visual.rs`, which renders all 134 stories in light and dark against 268 PNGs. The example window is the only code that opens the gallery window, and no story is unused. Nothing in torchsnap-app uses it.
- Recommendation: delete the example and the `Gallery` window (S). Move the story files and `test_support/visual.rs` into `crates/torchsnap-ui/tests/visual/` (M), with every reference PNG unchanged as the acceptance check. The `src/gallery/` exemption in the architecture test then goes.
- Effort: S for the deletion, M for the full move.
- Lines: about 165 removed from the repository, about 2 000 removed from the ui crate's `src`, since the stories still exist as test code.
- Kit: a render harness needs `capture`, the PNG compare and a scene registry. Kit scenes need their own registry (gpui-pre types differ), and side-by-side views should come from a script joining two PNGs, not one window.
- Open question 1: drop the example window? Recommendation yes; a contact sheet covers a quick look.
- Open question 2: move the stories out of `src/` into `tests/`? Recommendation yes.
- Open question 3: Kit scenes in a separate test target, or both trees in one binary? Recommendation separate target; decide after the spike.
- Not checked: nothing built or run; the window's scroll fault not diagnosed; whether gpui and gpui-pre link into one binary.

Full report: [Gallery review 2026-11-24](_assets/01M8755VV1V3FJQ9WKTKPHYV9T-reduce-the-gallery-to-a-render-harness-for-visual-tests/gallery-review-2026-11-24.md)

## Decisions

- 2026-11-24, Jakob: delete the gallery window (`examples/gallery.rs`).
- 2026-11-24, lead: move the stories and the visual harness into `crates/torchsnap-ui/tests/visual/`, with every reference PNG unchanged as the acceptance check; Kit scenes, if ever, get their own test target.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
- Depends on: [Weigh GPUI Kit on gpui-pre against our own UI components](01M8755BN0R3VYJ618CV5EC59G-weigh-gpui-kit-on-gpui-pre-against-our-own-ui-components.md)
