---
title: "Resize a console column with the keyboard"
kind: improvement
component: ui
status: needs-discussion
impact: low
origin: review
tags: [accessibility]
---
# Resize a console column with the keyboard

In the developer console, the user can change the width of the Source column only with the mouse. ADR 90 asks that every control of `crates/torchsnap-ui` has a role and can be reached with Tab, and that a gap becomes a todo.

## Problem

Read in the code: `ColumnHeader::handle` in `crates/torchsnap-ui/src/scroll/columns.rs` draws the handle on the right edge of a column with `Resize::Drag`. It reacts to a drag, and a double click fits the column to its content. It is no tab stop, has no key and is hidden from screen readers. In the console, `ConsoleWindow` in `crates/torchsnap-app/src/windows/console/view.rs` gives only the Source column such a handle.

## Impact

Somebody without a mouse can't make a long source readable by widening the column, or give the message more room.

## Open questions

- Does the handle become a tab stop of its own, with Left and Right for the width and Enter to fit it? That adds a stop between the toolbar and the list, and `tab_walks_the_toolbar_in_order_and_the_rows_are_no_tab_stops` in `view_tests.rs` checks the order.
- Or does the list, which is one tab stop already, get a key for the width?
- Which role and value does the handle tell a screen reader? AccessKit has the role `Splitter`.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
