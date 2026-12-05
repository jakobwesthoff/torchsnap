---
title: "Sync the theme with the appearance of every window kind"
kind: bug
component: ui
origin: review
tags: [gpui-rewrite, rewrite-review, ux]
---
# Sync the theme with the appearance of every window kind

Found in the second adversarial review of the GPUI rewrite, 2026-11-20 (finding S4). The update window and the developer console never set the global theme from their own appearance, so they can draw in light while the system is dark, or keep old colours through an appearance change. The gap existed before the reviewed range (`542da996`); the first review missed it.

## Problem

The theme is one global (`crates/torchsnap-ui/src/theme/mod.rs`, `Theme::sync`), set at start by `theme::init` (around line 208) and afterwards only through `theme::set_appearance` and `observe_window_appearance` by the launcher (`windows/launcher/window.rs` around 85, `launcher/mod.rs` around 248), settings (`windows/settings/mod.rs` around 97 and 123) and welcome (`windows/welcome/mod.rs` around 108 and 168). `windows/update/mod.rs` and `windows/console/mod.rs` do neither. Read in the code, not run, 2026-11-20.

## Impact

Started in light, the system turns dark at night, and the user opens "Check for Updates" or the console from the menu bar before any launcher or settings window was shown: the window draws in light. An open update or console window keeps its colours through an appearance change while no launcher is alive.

## Suggested fix

One place in the registry's window build (`crates/torchsnap-app/src/shell/`) sets the theme from the new window's appearance and installs the appearance observer for every window kind. The three per-window copies go, so no later window kind can forget it.

## Test

A window of appearance Dark while the global theme is Light: open the update window and the console, `theme::palette` is the dark palette (red today); the same after a simulated appearance change.
