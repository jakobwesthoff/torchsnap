---
title: "Add a Developer settings page with the log level, the log folder and the control channel"
kind: feature
component: ui
status: blocked
origin: request
tags: [gpui-rewrite, logging, ux]
---
# Add a Developer settings page with the log level, the log folder and the control channel

Jakob asked for it on 2026-11-17 (chat, after the log file decisions): "können wir das nicht direkt in die settings einbauen mit so einem multiselect der einfach die loglevel auswahl ab der geloggt werden soll durch geht und da drunter könnte auch direkt der pfad zum log und ein open in finder oder open folder knopf oder so. das könnte dann zusammen mit z.B. dem Control socket direkt unter eine neue Kategorie Developer. Ich denke das sollten wir gleich machen. ... default ist dann hier start ab warn".

## Decided

- A new settings category "Developer" in the sidebar.
- A selection of the level from which the log file records: error, warn, info, debug, trace; default warn.
- Below it the log file's path and a button that shows the folder in Finder (through `OpenerJobs::reveal_path`, ADR 0106).
- The control channel switch moves there from the General page (`ControlChannelEnabled`, `settings/pages/general.rs` around line 402).

## Open before planning

Whether the developer console switch (`DevConsoleEnabled`, also on General) moves too (asked 2026-11-17).

## Relations

- Depends on: [Write the console detail of warnings and errors to the log file with larger compressed rotation](01M7NKYY3TZYWG0802D4N74R69-write-the-console-detail-of-warnings-and-errors-to-the-log-file-with.md)
