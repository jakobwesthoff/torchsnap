---
title: "Show the attached details of console records in the console"
kind: feature
component: ui
origin: request
tags: [gpui-rewrite, logging, ux]
---
# Show the attached details of console records in the console

Jakob asked for it on 2026-11-17 (asqr 01M7NHWN9264HZ5MH9YQH4N1F9, answered 21:17) when he chose how the developer console shows stack traces: "ein todo bitte, dass wir für solche sachen in zukunft noch was bauen um das auch in der ui richtig anzuzeigen". Records can carry attached details that the console row does not show. He asked again on 2026-12-10: a click on the stack chip of a row should show the stack.

## Starting point

The diagnostics work (merged as a643884f, ADR 0040) gives console records a generic list of attached details (a name and multi-line text each). The stack trace of error and warning records is the first kind. The console row shows only a chip with each detail's name and icon at the end of its field line (`detail_chip` in `crates/torchsnap-app/src/windows/console/rows.rs`); Copy and the `c` key copy the record line followed by its details, and "Copy all" stays one line per record. Jakob chose this on 2026-11-17 and asked for the data shape to stay generic "damit ... später eine gute grundlage haben, wenn wir ein generelles anzeigen irgendwie implementieren wollen".

## Goal

A way to look at a record's details inside the console, for any kind of detail, without copying them out. The expanding row was thought to need variable row heights in the virtual list; the console's list already is `VirtualList::variable` with an estimated row height and rows measured once laid out (`crates/torchsnap-app/src/windows/console/mod.rs`, `crates/torchsnap-ui/src/scroll/virtual_list.rs`, read 2026-11-20), so that cost is gone. A record's details are resolved off the main thread by the console port and copied once ready (`copy_record` in `console/mod.rs`), which an expanded row would have to wait for the same way.

## Decisions

Jakob decided on 2026-12-10 (asqr 01M9FWSVC20YTC46QJ6T83WBE7):

- The row expands: a click on a detail chip, or Enter on the selected row, shows the detail's text under the row and hides it again. A details pane under the list was the alternative and was not chosen.
- It works the same for every kind of detail, not only the stack.
- The stacks stay (the open evaluation of whether records need them at all stays parked); the capture code may be simplified under the complexity rule.

## Open

Whether the release log file and the console should hold the same content (Jakob's question of 2026-11-17); check what each holds today before asking.
