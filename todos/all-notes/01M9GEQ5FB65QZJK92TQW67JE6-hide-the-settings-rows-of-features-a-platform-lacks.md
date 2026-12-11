---
title: "Hide the settings rows of features a platform lacks"
kind: feature
component: platform
origin: discussion
tags: [linux, ux]
---
# Hide the settings rows of features a platform lacks

The General settings page shows "Show in Dock" and "Launch at login" on every system (`crates/torchsnap-app/src/windows/settings/pages/general.rs`, the Startup section). The platform crate cannot tell the UI that a feature does not exist: a service only fails with `PlatformError::Unsupported` when called, and the page shows that as an error line, the same as a broken service. Linux has no Dock, so the row has to go there. Decided in the platform-separation round of 2026-12-10.

## Proposal

- A small value type in `crates/torchsnap-platform/src/lib.rs`, `Features { dock, login_item }`, as a field of `Platform`. macOS: both true. Unsupported: both false. Fake: set through `FakeState`. Linux: `dock: false`, `login_item: true` once XDG autostart exists (login item todo).
- A field is added only when a row or a start step reads it. The global shortcut is the second one, `global_shortcut`: false on Linux in the first release, where the app registers no shortcut. Without it the General page shows, in place of the shortcut recorder, a short explanation of how to define a keyboard shortcut in the desktop that runs `torchsnap` (GNOME: Settings, Keyboard, Custom Shortcuts); a second start toggles the launcher. The recorders for gadget shortcuts on a gadget's settings page (`crates/torchsnap-app/src/windows/settings/pages/gadget.rs`, `crates/torchsnap-app/src/shared/shortcut_section.rs`) are hidden as well.
- The page copies `Features` at construction and builds each row only when its feature exists: `.children(features.dock.then(|| dock_row))`. The settings have no search index, so a hidden row needs no further bookkeeping. With two or three rows a plain condition per row is enough; an annotation on rows is worth it only if many follow.
- `dock::init` (`crates/torchsnap-app/src/dock.rs`) returns early when `dock` is false instead of logging an error.
- The `show_in_dock` key stays in the settings schema, so a `settings.json` moved between systems loses nothing.

## Decisions

- 2026-12-10, Jakob: a `Features` struct of the platform, not a method per service and not reacting to `Unsupported`.
- 2026-12-10, Jakob: on Linux the General page explains how to set up the desktop's keyboard shortcut in place of the recorder.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
- Relates to: [Decide whether the Show in Dock setting is worth keeping](01M90EGNVKKQYCCNKKQGFAZ7YH-decide-whether-the-show-in-dock-setting-is-worth-keeping.md), the row this hides on Linux
- Relates to: [Register the global shortcut on Wayland through the GlobalShortcuts portal](01KPV9HWX9RS2HRDBJCVH1YPWP-register-the-global-shortcut-on-wayland-through-the-globalshortcuts.md), which would give the recorder back to Linux
