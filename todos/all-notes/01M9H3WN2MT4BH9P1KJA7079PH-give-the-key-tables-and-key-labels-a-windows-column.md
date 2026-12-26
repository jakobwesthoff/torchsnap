---
title: "Give the key tables and key labels a Windows column"
kind: feature
component: ui
horizon: someday
origin: discussion
tags: [windows, ux]
---
# Give the key tables and key labels a Windows column

ADR 0034 keeps keys in tables with one column per system, a macOS one and a Linux one. `Keys::on(os)` in `crates/torchsnap-ui/src/key_table.rs` gives every system other than macOS the Linux key, so Windows would run on the Linux column unchanged. The labels have a macOS and a Linux form as well (`Modifier::labels` in `crates/torchsnap-ui/src/keys.rs`: `⌃` or `Ctrl`, `⌘` or `Super`), and every system but macOS gets the Linux one, so Windows would show `Super` for its Windows key.

## Scope

- Decide whether Windows needs its own column or shares Linux's, and add the column to the tables of each crate if it does.
- Give the labels a Windows form where it differs from Linux's (for the Super key, "Win" is the usual name; not checked against the accelerator syntax).
- Choose a default global shortcut that Windows does not already take: [Make the launcher display work on Windows](01KMH12N6R0MQ94RWAV32ECZDM-make-the-launcher-display-work-on-windows.md) notes that Win+Space belongs to the input method.

## Revisit when

When Windows support starts.

## Relations

- Part of: [Support Windows](01M9H3QDA0EWFMJYT941029D2Y-support-windows.md)
