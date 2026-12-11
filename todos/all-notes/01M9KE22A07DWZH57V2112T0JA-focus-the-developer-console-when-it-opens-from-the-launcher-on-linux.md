---
title: "Focus the developer console when it opens from the launcher on Linux"
kind: bug
component: ui
impact: low
origin: implementation
tags: [linux]
---
# Focus the developer console when it opens from the launcher on Linux

Seen on 2026-12-11 in the Fedora GNOME VM (Wayland, debug build of branch `linux`): a console opened through the launcher command "Developer Tools" did not react to Ctrl+F, twice, until a click into the window. After the click Ctrl+F focused the filter field. Ctrl+W closed the fresh console, so the window has the keyboard focus, but apparently no element inside it does. Not checked on macOS or KDE.

## Problem

Not investigated. The console's key handling is in `crates/torchsnap-app/src/windows/console/keys.rs`. A likely place is where the console window opens and which element, if any, gets the focus then.

## Done when

A console opened from the launcher takes Ctrl+F and the other console keys right away, on GNOME and on macOS.
