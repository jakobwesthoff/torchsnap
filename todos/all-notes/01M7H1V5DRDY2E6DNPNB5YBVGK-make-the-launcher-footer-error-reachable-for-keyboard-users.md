---
title: "Make the launcher footer error reachable for keyboard users"
kind: improvement
component: ui
impact: low
origin: review
tags: [accessibility, gpui-rewrite]
---
# Make the launcher footer error reachable for keyboard users

A failed action shows its message in the launcher footer. `action_error` is set in `crates/torchsnap-app/src/windows/launcher/mod.rs` (around line 507), and the footer is built from it around lines 876-896 as `LauncherFooter::error(error.clone())`. The line carries its full message as its label, but it is not focusable, and a tooltip with the whole message appears on hover only.

## Problem

Keyboard users never get the tooltip text. `TooltipButton` (`crates/torchsnap-ui/src/overlay/tooltip.rs`) already shows its tooltip on keyboard focus, which is why the footer error is not a tab stop: focus stays in the query field, and a focusable footer line would add a tab stop to a window that has none on purpose.

Nothing in `crates/torchsnap-app/src/shared/launcher_parts/launcher_footer.rs` or in the footer code of `launcher/mod.rs` uses `Accessible` or `Role`, so the error line has no status node today.

## Fix

- Give the error line `Role::Status` with the full message as its label, so a screen reader reads it when it appears. The results list in `crates/torchsnap-app/src/windows/launcher/mod.rs` (`results_accessible()`, around line 1055) uses `Accessible::labelled(Role::ListBox, ...)`, which shows the pattern.
- Check that the status node does not repeat what is already visible, so the message is read once and not twice.
- The message is cleared on the next key, which `launcher/mod.rs` already does around line 225. Keep that; the status node needs no extra dismissal.

## Decisions

- 2026-11-17 21:33, Jakob: the footer error is announced once through a status node when it appears; no key in the launcher context shows it in full.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
