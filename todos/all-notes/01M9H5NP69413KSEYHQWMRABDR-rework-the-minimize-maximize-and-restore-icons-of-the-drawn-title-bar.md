---
title: "Rework the minimize, maximize and restore icons of the drawn title bar"
kind: improvement
component: ui
impact: low
origin: discussion
tags: [linux, ux]
---
# Rework the minimize, maximize and restore icons of the drawn title bar

When the Linux window buttons of the drawn title bar (ADR 0081) were reviewed on 2026-12-11, the user accepted them as a first version but was not happy with three of the icons. The close button is fine.

## Goal

Window button icons that read as minimize, maximize and restore at a glance, the way users know them from desktop title bars.

## Problem

`crates/torchsnap-ui/src/layout/window_chrome/window_buttons.rs`, `face`, draws the buttons with Heroicons:

- Minimize uses `minus`. The bar sits in the middle of the box, while a minimize glyph usually sits low, near the bottom edge, as a hint at the window going down.
- Maximize uses `arrows-pointing-out` and restore `arrows-pointing-in`. Technically right, but not the glyphs desktops use: GNOME (Adwaita) and Windows draw a square for maximize and two overlapping squares for restore.

## Proposal

Draw the three glyphs ourselves as small SVGs in the style of the Heroicons the title bar uses (stroke width, rounded caps): a low bar for minimize, a square for maximize, two overlapping squares for restore. Compare them against GNOME and KDE in the test VM before choosing.

This touches only the desktops where Torchsnap draws the frame. On macOS the native traffic lights stay (ADR 0081).

## Relations

- Relates to: [Check the drawn title bar on KDE Plasma in a test VM](01M9GZJQKPY8V7RMEQWFNNZ22A-check-the-drawn-title-bar-on-kde-plasma-in-a-test-vm.md), the KDE look may inform the glyphs
