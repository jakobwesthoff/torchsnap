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

## Findings (architecture review, 2026-11-24)

- Result: the windows are large mainly because of what they are, not repetition. Of 21 140 lines in windows and shared, 3 370 (16 %) are screenshot tests counted as production, and `shared/gadget_view` (3 384) serves the launcher only, so the launcher is about 11 000 lines. Windows without screenshots are about 13 800, close to torchsnap-ui (14 400).
- Repeated patterns add up to about 1 450 lines (7 %), about 640 of them test code: screenshot light/dark helper (550 to 650, S), declarative General and Developer pages (300 to 400, M), window shell (100 to 150, S to M), notice and banner merge plus one save-failure model (100 to 130, S to M), timed "Copied" feedback helper (100, S), services, text styles, login wording (about 150 together, S).
- State: only the launcher needs a model (`Launcher` 39 fields, `OpenedView` 41 fields in `view.rs`, `session.rs:16` already has the F6 TODO). It saves no lines, gains headless tests. L. Update's notes cache belongs in `UpdateModel` (S).
- Update (719): 470 real lines, 141 text rules, 108 screenshots. Lean target about 450 production lines. Welcome (974): four hand-built div chains plus its own switch row. On shared Row, Section and a window shell it falls to about 650 with screenshots. M.
- Recommendation: screenshot helper first, then small helpers, window shell, notice merge, declarative pages, welcome, and the launcher model after the layout chain fixes.
- Effort: about 3 to 4 weeks for all but the launcher model (L on its own).
- Open: count test code apart in the size figure (recommend yes). Host-only items in the settings page model, host side only (recommend yes). Launcher model before or after layout fixes (recommend after).

Full report: [Windows review 2026-11-24](_assets/01M8755VZ3A4HH7TKYNN7JTA7V-move-the-windows-state-and-repeated-patterns-into-shared-models-and/windows-review-2026-11-24.md)

## Decisions

- 2026-11-24, Jakob: make welcome and update lean in the next round.
- 2026-11-24, lead: the launcher model comes after the layout fixes of the launcher card chain.
- 2026-11-24, Jakob: split `shared/gadget_view` into separate files and structure components more finely in general, not one file per component. He prefers smaller files over very large ones, as a preference and not a fixed rule: split a file where that makes semantic or architectural sense; a long file is often a sign that the architecture wants a refactor, which is then done when it makes the code better; never split only to make files smaller.

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
