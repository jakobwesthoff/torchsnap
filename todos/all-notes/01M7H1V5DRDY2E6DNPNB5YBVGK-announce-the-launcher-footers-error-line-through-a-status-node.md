---
title: "Announce the launcher footer's error line through a status node"
kind: improvement
component: ui
impact: low
origin: review
tags: [accessibility, gpui-rewrite]
---
# Announce the launcher footer's error line through a status node

A failed action shows its message in the launcher footer, and since step R3 (branch `rw-r3async`) so do the "Changed, press again" notice of the row dwell and a gadget's `show-message` from a background call. All of them go through `action_error` in `crates/torchsnap-app/src/windows/launcher/mod.rs`, and the footer draws it as `LauncherFooter::error(..)` (`crates/torchsnap-app/src/shared/launcher_parts/launcher_footer.rs`). The line carries its full message as its label, but it is not focusable, a tooltip with the whole message appears on hover only, and no screen reader is told that it appeared.

## Problem

Keyboard users never get the tooltip text. `TooltipButton` (`crates/torchsnap-ui/src/overlay/tooltip.rs`) shows its tooltip on keyboard focus, but the footer error is no tab stop on purpose: focus stays in the query field, and a focusable footer line would add a tab stop to a window that has none.

Nothing in `launcher_footer.rs` or in the footer code of `launcher/mod.rs` uses `Accessible` or `Role`, so the error line has no status node (read 2026-11-20 on the base and in R3).

## Fix

- Give the error line `Role::Status` with the full message as its label, so a screen reader reads it when it appears. `announce.rs` in the launcher already builds a zero-size `Role::Status` node for "No results" (`Accessible::labelled(Role::Status, ..)`), which shows the pattern.
- Check that the status node does not repeat what is already visible, so the message is read once and not twice.
- The message is cleared on the next key (the key handler takes `action_error` unless only a modifier was pressed). Keep that; the status node needs no extra dismissal.
- Test: the footer's accessible node has `Role::Status` and the message as its label, for an action error and for the dwell notice.

## Decisions

- 2026-11-17 21:33, Jakob: the footer error is announced once through a status node when it appears; no key in the launcher context shows it in full.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
