---
title: "Run the screenshot harness and its tests on Linux"
kind: feature
component: ui
origin: implementation
tags: [linux, testing]
---
# Run the screenshot harness and its tests on Linux

The screenshot harness in `crates/torchsnap-ui/src/test_support/screenshot.rs` lays scenes out with the macOS text system and renders them with GPUI's Metal headless renderer, so it works on macOS only. The first Linux build of the tests (2026-11-25) switched it off there: off macOS, `text_system` panics, and every test that needs it is ignored, with an ignore reason that names this todo. `cargo test` on Linux lists them as ignored. This todo makes them run on Linux.

## Switched off on Linux

- `test_support::screenshot::text_system`: the `#[cfg(not(target_os = "macos"))]` variant panics.
- The focus ring pixel tests, each marked `#[cfg_attr(not(target_os = "macos"), ignore = ...)]`. In `crates/torchsnap-ui/src/controls/` that's two tests each in `button_tests.rs`, `switch_tests.rs`, `slider_tests.rs`, `select_tests.rs`, `segmented_control_tests.rs` and `filter_pill_tests.rs`, plus one in `disclosure_tests.rs`. In torchsnap-app it's `the_focus_ring_shows_round_the_picture_and_not_under_it` in `crates/torchsnap-app/src/windows/settings/pages/emblem/tests.rs`. The disabled-control tests among them also check that the control takes no focus and reports nothing, which goes untested on Linux for now.
- Two font tests in `crates/torchsnap-ui/src/assets_tests.rs`: `gpui_selects_each_mono_face_and_the_family_is_monospace_at_0_6_em` and `gpui_selects_each_face_for_its_weight_and_style`.
- The harness's own `scenes_are_never_captured_at_the_same_time` in `crates/torchsnap-ui/src/test_support/screenshot_tests.rs`.
- The tests behind the `visual-tests` feature: `just test-visual`, the `visual` test of torchsnap-ui and every `screenshots` module of torchsnap-app. `just lint-workspace` and `just check-workspace` compile and lint them on Linux too, but running them there would send every scene into the panic.

## Proposal

- Off macOS, `text_system` returns GPUI's Linux text system, `gpui_wgpu::CosmicTextSystem`, which is what `gpui_linux` builds its platform with (zed: `crates/gpui_linux/src/linux/platform.rs`, at `faf8f0b`). `gpui_platform::current_headless_renderer` already returns a `WgpuHeadlessRenderer` on Linux. This needs `gpui_wgpu` as a Linux-only dependency of torchsnap-ui's `test-support`, and whatever Vulkan or software adapter the headless renderer needs on a machine without a display.
- The ring and font tests compare pixel counts and font ids, not reference images, so they should pass with any rasteriser once the text system and the renderer work. Then the ignore marks go.
- The reference images under `tests/references/` are macOS renderings. Linux needs references of its own, for example a directory per platform, or a tolerance wide enough. Decide during the work.
- If the Linux renderer stays out of reach for long, split each disabled-control test into a part that renders and a part that doesn't, so the focus and event checks run on Linux.

## Relations

- Part of: [Build the gadget UI from layout primitives shared by host and SDK](01M8DAX86ZNK4KTT792XYBC2R7-build-the-gadget-ui-from-layout-primitives-shared-by-host-and-sdk.md)
- Relates to: [Build the GPUI app on Linux](01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md), whose first test build switched these off
