---
title: "Let the console columns be resized from the keyboard"
kind: improvement
component: ui
origin: review
tags: [gpui-rewrite, accessibility]
---
# Let the console columns be resized from the keyboard

Found on 2026-11-16 in the adversarial plan review of the rw-console package: the column layer it builds in `crates/torchsnap-ui` (a header with drag handles over the virtual list, after GPUI Kit's table) can only be resized with the mouse, and the handles are kept out of the tab order and the accessibility tree. Jakob decided that only the Source column resizes and that widths last while the console window is open (asqr 01M7JCYVE967VP2PWKBEGNEGWW).

## Goal

A keyboard user can fit the Source column to its content with one key command, the keyboard counterpart of the double click on the header handle. No focusable handle and no stepwise resizing.

## Decisions

- 2026-11-17, Jakob (asqr 01M7MNTJ7JJGAFGSMY1KR35S8R): a command ("fit the Source column to its content") on a key, not a focusable splitter. Up, Down, the Page keys, `s`, `o` and `c` already belong to the record list, so the key must not clash with them, and it appears in the console's key hint strip like the others.

## Relations

- Part of: [Rework the GPUI developer console's layout and keys](01M7JC04HEW5G7ZAZSX0EDRFJH-rework-the-gpui-developer-consoles-layout-and-keys.md)
- Relates to: [Let the console's columns be resized](01M7JC04WXBQGHHQ4VBWC9Y0XJ-let-the-consoles-columns-be-resized.md), the mouse version this extends
