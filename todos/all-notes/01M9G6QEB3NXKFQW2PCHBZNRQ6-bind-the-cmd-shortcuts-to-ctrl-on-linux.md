---
title: "Bind the Cmd shortcuts to Ctrl on Linux"
kind: bug
component: ui
origin: implementation
tags: [linux]
---
# Bind the Cmd shortcuts to Ctrl on Linux

The key bindings of the app and its components are written with `cmd-`, such as `cmd-k` and `cmd-f` in the console and `cmd-c`, `cmd-a` and `cmd-left` in the text fields (`rg '"cmd-' crates/torchsnap-app/src crates/torchsnap-ui/src` counts 175, most in tests). GPUI reads `cmd` as the platform modifier, which is the Super key on Linux (`gpui-0.3.0/src/platform/keystroke.rs`, around line 170). On Linux the shortcuts would then need Super, which GNOME keeps for itself, instead of Ctrl. Read in the code on 2026-12-10, not tried. The console's key hints in the GNOME VM show the Mac glyph for Cmd.

## Proposal

- Write the bindings that mean "the command key of the platform" with GPUI's `secondary-` modifier, which is Cmd on macOS and Ctrl elsewhere (`keystroke.rs`, around line 158).
- The text field binds Emacs keys with `ctrl-` on macOS (`ctrl-a`, `ctrl-e`, `ctrl-w`, tests in `crates/torchsnap-ui/src/text/text_field_tests.rs`). On Linux `ctrl-a` must select all, so those bindings stay macOS only.
- The key hints and the shortcut labels take their spelling from `host_os()` (`crates/torchsnap-ui/src/keys.rs`); check that they show "Ctrl" on Linux once the bindings change.
- The global shortcut is a separate matter (GlobalShortcuts portal todo).
- Word keys are a second split that `secondary-` does not cover. The field moves and deletes by word with Option on macOS (`alt-left`, `alt-right`, `alt-backspace`, `alt-delete`, and the `shift-alt-` selections) and deletes to the start with `cmd-backspace`. GTK uses Ctrl for these (`ctrl-left`, `ctrl-backspace` and so on), and Alt+Left there is "back". So the word bindings are a macOS list and a Linux list, like the Emacs keys.

## Decisions

- 2026-12-10, Jakob: the command keys use `secondary-`; the Emacs keys of the text field stay macOS only.

## Done when

- On the GNOME VM, Ctrl+C, Ctrl+V, Ctrl+A and Ctrl+F work in the console and the settings, and the hints say Ctrl.
- macOS behaves as before; its visual references do not change.

## Relations

- Part of: [Ship a first Linux release](01M9FYKC9TSP8QMV13R1WWRHME-ship-a-first-linux-release.md)
- Relates to: [Build a keybind system with user rebinding and gadget shortcuts](01KMH12N6R0MQ94RWAV32ECZDN-build-a-keybind-system-with-user-rebinding-and-gadget-shortcuts.md)
