---
title: "Remove the installable theme set that only its own tests install"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, rendering, simplification]
---
# Remove the installable theme set that only its own tests install

The theme of `torchsnap-ui` is built for an exchangeable set of colours: `ThemeSet { light, dark }`, `Theme::install(set, cx)`, a stored set in the global theme state and `installed_set`, which every change of appearance or of Reduce Motion reads back so a custom set survives it. The app never installs a set. The only caller of `Theme::install` and the only `ThemeSet` other than `ThemeSet::standard()` are in the theme's own tests.

## Changes a decision

ADR 0033 (Build the UI in GPUI and split the host into crates with a fixed layering), "The ui crate": "`Theme::install(ThemeSet, cx)` replaces the colours of both appearances. `ThemeSet` holds colours only; metrics and fonts stay the standard ones." The todo [Decide that `torchsnap-ui` is Torchsnap's own component crate and not a library for others](01MAT296YVWVSTG103V0Y22GYG-decide-that-torchsnap-ui-is-torchsnaps-own-component-crate-and-not-a.md) has the text of the amending ADR for this and two related points.

## Finding

`crates/torchsnap-ui/src/theme/mod.rs`: `ThemeSet` and `ThemeSet::standard` (from line 51), `Theme::install` (line 136), `installed_set` (153), `ThemeState::set` (201), and the places that rebuild the theme from the installed set (`sync` at 112, `set_reduce_motion` at 162, `force` at 184). The module doc (line 12) says an app "installs its own `ThemeSet` with `Theme::install`". `rg 'Theme::install|ThemeSet' crates` outside this file finds `theme/tests.rs` only (10 lines).

## Why it is worth less than it costs

The case is a second colour set: a user theme or a high-contrast set. Neither exists or is planned in the todos; ADR 52 fixes the colours to the Radix scales. The cost is small in lines (about 50 with tests) but it shapes the state: the theme is stored twice (the resolved `Theme` and the `set` it came from), and each mutation has to carry the set along.

## Proposal

`Theme::new(appearance, reduce_motion)` reads `Colors::light()` or `Colors::dark()` directly. `ThemeSet`, `Theme::install`, `installed_set` and `ThemeState::set` go, with their tests.

What it loses: the hook for a second set. If a high-contrast theme comes, it is a third arm in `Theme::new` keyed by a setting, which needs no install API either.

## Effort and risk

Small. No pixels change.

## To assess

- Is a user-selectable theme or a high-contrast set wanted before 1.0?

Found by Fable in the review of 2026-11-29 (rendering).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds; two places rebuild from the installed set (`sync`, `force`), not three.
