---
title: "Re-check gpui-ce as an alternative to the pinned Zed gpui"
kind: investigation
component: ui
horizon: someday
origin: discussion
tags: [dependencies, gpui-rewrite]
---
# Re-check gpui-ce as an alternative to the pinned Zed gpui

Torchsnap's UI uses Zed's gpui pinned at commit `2ef6b6b4` (raised from `faf8f0b6` on 2026-12-04, together with Rust 1.100.0 and the macOS 12 minimum, ADR 65). Until then newer Zed commits failed on stable Rust 1.98.1. On 2026-11-16 Jakob decided to keep the pin and watch gpui-ce, a community copy of Zed's gpui crates published as `gpui-ce` on crates.io. This todo holds the baseline so a later probe build can be compared.

## Baseline on 2026-11-16

- gpui-ce: repo `gpui-ce/gpui-ce`, Apache-2.0, crates.io `gpui-ce` 0.3.0 (MSRV 1.95; 0.3.2 and 0.3.3 yanked), one owner, about 80 of the last 100 commits from two authors, last upstream sync 2026-09-03 (Zed `b1a7ef0`). Builds on stable Rust 1.98.1.
- Probe build of a copy of the repo against gpui-ce: `torchsnap-ui` failed with 99 errors (123 with tests); `torchsnap-app` was not reached.
- About 90 errors were colours (`rgb().into()`, `.opacity()`), mechanical. The hard part is the text system (Parley): `ShapedLine::x_for_index`, `closest_index_for_x`, `Window::notify_text_input_changed`, `notify_text_selection_changed`, `ScrollEvent` and `gpui_apple::AppleTextSystem` were missing. The text field, IME and its screen-reader reporting rest on them.
- Estimate then: one to two weeks of migration, with a risk to IME and accessibility in the text field. Licences of its new dependencies (`palette`, `parley`, `swash`) were not checked.
- Cheaper alternative found at the same time: a newer Zed pin fails only on three `Option::map_or_default` calls in `gpui_macos/src/window.rs`; a `[patch]` rewriting them was not tried. Outcome (2026-12-04): Rust 1.100.0 made a newer Zed build, so the pin was raised without a patch or a fork.

Full research: `/Users/jakob/playground/2026_11_15_torchsnap-gpui-launcher-experiment/plans/asqr/research-gpui-ce.md`.

## When re-checking

Repeat the probe in a scratch copy, compare the error counts and the missing text-system APIs, look at maintainers and upstream sync cadence, and run the licence check of CLAUDE.md for any new dependency before adoption.

## Revisit when

The next pin raise is hard (a Zed update that needs a patch, a fork or a nightly), a needed Zed feature or fix is stuck upstream, or gpui-ce announces a release that syncs with Zed. The pin raise of 2026-12-04 was easy and did not bring this back.
