---
title: "Revisit hiding the search query and command text in the log file"
kind: improvement
component: backend
status: needs-discussion
horizon: someday
origin: request
tags: [gpui-rewrite, logging, privacy]
---
# Revisit hiding the search query and command text in the log file

When the log file was decided to carry the console's detail (2026-11-17, asqr 01M7NKJ0WGGPG12432YHM6CM4G), Jakob kept the `query` of a search and the `command` of a command hidden as `<hidden>` "erstmal komplett" and asked for a todo "was das dann später mal beleuchtet und wir drüber nachdenken".

## Question

Whether a search query or a command line belongs in a file that users attach to bug reports, and if so in which form (always, only at debug or trace level, only while the developer console is on, shortened). The reason for hiding them today is that the file travels with bug reports (ADR 0101).

What else to hide belongs here too. The file hides the keys `query`, `command` and `argv`. A gadget can log typed text under any other key: the website-metadata helper of the gadget SDK logs `domain` (`gadgets/gadget-sdk/src/website_metadata.rs`), and open-url passes the host it parsed from the typed query to it.

## Revisit when

Someone needs query or command text from a user's log to debug a report. The log level setting of the Developer page exists (ADR 0111).
