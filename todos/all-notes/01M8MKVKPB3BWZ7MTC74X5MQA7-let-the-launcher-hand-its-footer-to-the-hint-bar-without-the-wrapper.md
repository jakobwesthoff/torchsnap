---
title: "Let the launcher hand its footer to the hint bar without the wrapper types in between"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification]
---
# Let the launcher hand its footer to the hint bar without the wrapper types in between

The launcher's footer passes through three sets of types that say the same thing. The launcher keeps a `FooterLine` with a `FooterLevel` (error or warning) and a `FooterState` of `Hint`s. It turns them into a `LauncherFooter`, whose private `FooterContent` has the variants hints, error and warning. `LauncherFooter::render` turns that into `HintBar::new`, `HintBar::error` or `HintBar::warning` and each `Hint` into a `HintItem`. The middle layer adds an element id and nothing else.

## Finding

- `crates/torchsnap-ui/src/layout/hint_bar.rs`: `HintBar::new(id, primary, hints)`, `HintBar::error(id, message)`, `HintBar::warning(id, message)` (lines 194, 228, 238), `HintItem { combos, label }` with `HintItem::new(combo, label)` and `.also(combo)`.
- `crates/torchsnap-app/src/shared/launcher_parts/launcher_footer.rs` (84 lines, plus tests): `LauncherFooter`, `FooterContent::{Hints, Error, Warning}`, the constructors `hints`, `error`, `warning`, `item(Hint) -> HintItem`, a constant that forwards `HintBar::HEIGHT` (the one-line footer of 2026-12-01 removed `MAX_HEIGHT`). The list of the hidden hints takes the window's bounds inside `HintBar` (ADR 6), so the footer passes no area.
- `crates/torchsnap-app/src/shared/launcher_parts/slots.rs`: `Hint { combo, also, label }` (a `HintItem` with at most two combos) and `FooterState { primary, hints }`.
- `crates/torchsnap-app/src/windows/launcher/mod.rs` (from line 271): `FooterLevel`, `FooterLine`. The match from `FooterLine` to `LauncherFooter::error` or `::warning` is written twice, in `results_panel.rs` (around lines 175 to 190) and `view_panel.rs` (around lines 125 to 140).
- `LauncherFooter` has no user outside the launcher window; the welcome preview, the reason `shared/launcher_parts` exists, uses `ResultRow`, `search_row` and `LauncherMascot` only (`windows/welcome/preview.rs:20`).

## Why it is worth less than it costs

Each layer was reasonable when it was added (a shared part for the preview, a level for the warning), but together a footer text is wrapped three times before it is drawn, and a new kind of footer line (the alert or status node the line has had since `cd33eca7`, a view's own actions in the footer of `01M85WCRF6QN5KDEGX6H0GDN4V`) has to be added in three enums and two matches.

## Proposal

- The launcher builds the `HintBar` itself in one function, `fn footer(&self, ..) -> Option<HintBar>`, used by both panels: a footer line becomes `HintBar::error` or `HintBar::warning`, else the hints.
- `FooterState` holds `HintItem`s (or `slots::Hint` becomes a type alias of it); `item` goes.
- `LauncherFooter` and `FooterContent` go; `LauncherFooter::HEIGHT` in the card arithmetic becomes `HintBar::HEIGHT`.

What it loses: nothing drawn. `launcher_footer_tests.rs` moves onto the launcher's footer function or goes where `hint_bar_tests.rs` covers the same.

## Effort and risk

Small. The architecture test's module rules name `shared/launcher_parts`; check that the launcher may name `torchsnap_ui::layout::HintBar` directly (it already does for `Card` and `SearchRow`).

## To assess

- Should `FooterLine` and its level stay as the launcher's state, with the conversion in one place, or should the state be the `HintBar`'s input directly?

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- The two matches differ: `view_panel.rs` also falls back to `open.trouble_line()` and gives Warning priority. The shared `footer()` must keep that branch.
- 2026-12-26: how the footer line is set has its own todo, [Set the launcher's footer line through functions that know when a key clears it](01MAT293Y0CDZX58JJRQ3KZBTX-set-the-launchers-footer-line-through-functions-that-know-when-a-key.md). Do both in one go.
