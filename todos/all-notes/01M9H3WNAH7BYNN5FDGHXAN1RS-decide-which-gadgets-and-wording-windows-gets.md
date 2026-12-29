---
title: "Decide which gadgets and wording Windows gets"
kind: investigation
component: gadgets
status: needs-discussion
horizon: someday
origin: discussion
tags: [windows, ux]
---
# Decide which gadgets and wording Windows gets

Some of the app is written for macOS. The system commands gadget lists the actions whose `Features` flag the platform sets (`PlatformSystemActions::offered` in `crates/torchsnap-app/src/adapters/system.rs`). macOS and Linux set them, Windows sets none. The bundled Awake gadget (`gadgets/bundled.toml`) wraps a macOS tool; its manifest says `platforms = ["macos"]`, so every other system hides it (ADR 0069). The settings and the welcome window say Dock, menu bar and Finder; the Linux todos about that wording ("Show the macOS-only wording per platform", "Decide how labels that name Finder read on Linux") do not cover Windows. `Features` in `crates/torchsnap-platform/src/lib.rs` hides the settings rows of features a platform lacks.

## Open questions

- Which bundled gadgets work on Windows as they are, which need a Windows implementation and which stay hidden.
- Which Windows system commands are worth offering.
- How the wording reads on Windows (taskbar and notification area for the Dock and menu bar, Explorer for Finder).

## Revisit when

When Windows support starts.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
