---
title: "Page the result list and views through one StopGeometry"
kind: improvement
component: ui
horizon: next
origin: discussion
tags: [gpui-rewrite, ux]
---
# Page the result list and views through one StopGeometry

U4 step C19b (`b3fcd977`) left the result list on its row-based paging while launcher views page through `StopGeometry`. The U4 plan (`plans/rw-u4-plan.md`, 3.5.4) wanted both on one geometry in points. Jakob decided on 2026-11-23 to take this on with the next work so both behave the same: "nummer 3 klingt so als sollten wir das auch direkt angehen damit wir hier das gleiche verhalten haben."

## Problem

Two models exist side by side (read in the code, 2026-11-23):

- The result list counts rows. `ListState::page_size` and `set_page_size` in `crates/torchsnap-app/src/windows/launcher/results.rs` hold a row count up to `PAGE_SIZE`; `page_rows` in `crates/torchsnap-app/src/windows/launcher/mod.rs` derives it from the card room, the notice, the inline frame and the footer height with `placement::rows_that_fit`; PageUp and PageDown in `crates/torchsnap-app/src/windows/launcher/actions.rs` move by `list.page_size()`.
- Views use `StopGeometry` in `crates/torchsnap-app/src/windows/launcher/view_stops.rs` (`page_down`, `page_up`), which pages by a room in points and crosses section headers by their height.

The plan said the result list builds the same geometry from its rows and the U3 inline, `page_rows` becomes a function of it, and the existing tests pass unchanged.

## Goal

One paging model. The result list builds a `StopGeometry` from its rows and the inline frame and pages through it, so PageUp, PageDown, scroll-to-show and the number of rows that fit behave the same in a result list and in a view. The result list's behaviour stays as its tests pin it (`results.rs` tests such as `page_keys_jump_eight_rows_and_clamp`, `inline_tests.rs`, `actions.rs`).

## Open questions

- Whether `ListState` keeps its window of rows or the geometry replaces it.
- Whether `PAGE_SIZE` stays a cap on the rows drawn once pages are measured in points.

## Done when

The result list pages through `StopGeometry`, `page_rows` and the row-count paging of `ListState` are gone or reduced to a view of the geometry, every existing paging test passes, and a test pins that a list of rows and a view with equal stops page identically.
