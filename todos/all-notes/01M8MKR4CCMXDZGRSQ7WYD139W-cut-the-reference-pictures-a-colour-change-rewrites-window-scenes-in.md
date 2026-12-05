---
title: "Cut the reference pictures a colour change rewrites: window scenes in one appearance and one platform set that is kept current"
kind: chore
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, tooling]
---
# Cut the reference pictures a colour change rewrites: window scenes in one appearance and one platform set that is kept current

The screenshot references are 754 PNG files in four sets: stories and window scenes, each for macOS and for Linux, each in light and dark. On `gpui-rewrite` 121 commits changed references, 2001 blobs in all, 172 MB raw and 88 MB of the repository's 184 MB pack. One theme commit rewrote 425 files. The macOS sets cannot be recorded from the Linux machine the work runs on, so they are already behind. Two cuts would roughly halve what each visual change rewrites without losing a component from view.

## Finding

- Counts (2026-11-29): `crates/torchsnap-ui/tests/references/` 222 macOS and 262 Linux PNGs (11 MB); `crates/torchsnap-app/tests/references/` 131 macOS and 139 Linux (41 MB). The window scenes are whole windows at twice the size, for example `launcher-light.png` at 1616 by 1640 pixels; the largest are about 400 KB each.
- Churn, `git log main..gpui-rewrite -- <both reference directories>`: 121 commits, 7 of them with 50 or more PNGs: `10cf31537` (Radix colours) 425, `1a9c49ac2` (harness on Linux) 391, `fb66452e6` (contrast steps) 198, `77d52a7b5` 134, `8640c595e` 131, `1f238a4bb` 93, `037c03b30` 58.
- The macOS sets lag: 20 stories have Linux references and no macOS ones (`comm` over the two listings), and the Linux lead's script notes that a theme change "altered 19 of their references unnoticed". Todo `01M8EG6PGT2RKZMHCR8B1DE307` carries the catch-up for the Mac.
- Almost every window scene is checked in both appearances: `check_both` is called 45 times across `windows/*/screenshots.rs` (launcher 31, settings 9, console 3, welcome 1, update 1; welcome and update call it from a helper), against three scenes that name one appearance (`launcher_mascot_info_light`, `launcher_mascot_info_over_results_dark`, `console_narrowed_light`).
- The stories already draw every component in light and dark. A window scene adds the composition: which components sit where, with which content.

## Why it is worth less than it costs

A scene in the second appearance shows the same layout again in other colours. The colours are the theme's, and the theme is what the 131 stories pin in both appearances, the palette story included. So the dark copy of `launcher-view-list-with-detail-wrapped` protects against a component that picks a colour outside the theme in that one composition, which the colour-literal scan of `just lint` already forbids. For that it doubles the largest files, and every colour or font change rewrites both copies on both platforms.

The second platform set is kept because gates run on Linux while the product ships on macOS. Kept in git but not kept current, it protects nothing: the next run on the Mac fails on every picture changed since, and nobody can tell a regression from lag.

## Proposal

1. Window scenes in one appearance. `check_both` stays for one scene per window (for example the plain launcher, the general settings page, the console, the first welcome page, the available update), so each window is seen once in dark. Every other scene compares the light picture only. That removes about 120 of the 270 window references, the large ones.
2. One platform set at a time is the gate. While the work runs on Linux, the Linux set is the truth and the macOS files are either deleted or marked as not current (a file in the directory that makes the macOS run skip with a clear message). When work returns to the Mac, its set is recorded once from scratch and looked through. That replaces a set that silently rots with a stated rule.
3. Independent of both: record references only at the end of a visual task, not per commit. `just test-visual-update` in every intermediate commit is where most of the 121 commits come from.

What would be lost: with 1, a dark-only fault in a composition that is neither a theme colour nor caught by the lint, such as a picture or a mascot that reads badly on dark. Scenes where that is the point (the mascot scenes already name their appearance) keep the appearance that matters. With 2, a rendering difference between the platforms is found when the Mac set is recorded and compared by eye, not by a gate on each commit; today it is not found either.

## Effort and risk

Small for 1 (a `check_light` beside `check_both`, about 40 call sites, delete the dark files). Rule 2 is a decision more than code. Neither touches product code.

## To assess

- Is seeing every window state in dark worth the doubled pictures to Jakob? He looks at them; the answer is his.
- Should the macOS set be deleted until the Mac run, or kept and marked?
- The pack already holds the 88 MB. Is a history rewrite before the merge to `main` wanted, or only less growth from here on?

Found by Fable in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: decide. Holds (126 commits now; the counts per big commit match).
- Questions for Jakob: (1) window scenes in one appearance, with one dark scene per window? (2) While the work runs on Linux, delete the macOS reference sets or mark them as not current, and record them once from scratch on the Mac? (3) Record references only at the end of a visual task? I lean yes to all three; (3) needs no code.
