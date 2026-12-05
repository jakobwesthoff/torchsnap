---
title: "Show the attached details of console records in the console"
kind: feature
component: ui
status: needs-discussion
origin: request
tags: [gpui-rewrite, logging, ux]
---
# Show the attached details of console records in the console

Jakob asked for it on 2026-11-17 (asqr 01M7NHWN9264HZ5MH9YQH4N1F9, answered 21:17) when he chose how the developer console shows stack traces: "ein todo bitte, dass wir für solche sachen in zukunft noch was bauen um das auch in der ui richtig anzuzeigen". Records can carry attached details that the console row does not show.

## Starting point

The diagnostics work of round 3 (item rw-diag, todos 01M7MPRS6DA7, 01M7MQECSKA7 and 01M7MVVCB5WG, ADR 0109 once it lands) gives console records a generic list of attached details (a name and multi-line text each). The stack trace of error and warning records is the first kind. The console row shows only a marker that the record has details; Copy and the `c` key copy the record line followed by its details, and "Copy all" stays one line per record. Jakob chose this on 2026-11-17 and asked for the data shape to stay generic "damit ... später eine gute grundlage haben, wenn wir ein generelles anzeigen irgendwie implementieren wollen".

## Goal

A way to look at a record's details inside the console, for any kind of detail, without copying them out. Options named when he chose the marker (not decided): a row that expands on click or Enter (needs variable row heights in the virtual list), or a details pane under the list for the selected record (one more focus stop).

## Open

Which presentation, and whether the release log file and the console should then hold the same content (Jakob's question of the same day).
