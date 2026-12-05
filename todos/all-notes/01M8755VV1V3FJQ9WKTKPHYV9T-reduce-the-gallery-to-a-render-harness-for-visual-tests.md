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

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
- Depends on: [Weigh GPUI Kit on gpui-pre against our own UI components](01M8755BN0R3VYJ618CV5EC59G-weigh-gpui-kit-on-gpui-pre-against-our-own-ui-components.md)
