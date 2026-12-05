---
title: "Move the windows state and repeated patterns into shared models and components"
kind: investigation
component: ui
origin: discussion
tags: [gpui-rewrite]
---
# Move the windows state and repeated patterns into shared models and components

The windows in torchsnap-app have more code than the whole UI library
(2026-11-24, production lines): launcher 5 950, settings 4 527, console
1 885, welcome 849, update 609; together 16 756 against torchsnap-ui's
14 412. Jakob: plugging UI components together should not take that much;
the windows hold much state and repeat much that belongs in one reusable
place. Split each window into rendering, state and glue, find repeated
patterns (keys, selection, paging, view sessions, jobs, layout arithmetic),
and propose what moves into models or shared components, with effort.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
