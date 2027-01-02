---
title: "Decide whether the release log file and the developer console hold the same content"
kind: investigation
component: backend
status: needs-discussion
origin: discussion
tags: [logging, ux]
---
# Decide whether the release log file and the developer console hold the same content

Open since 2026-11-17: should the release log file and the developer console hold the same content? The question was left open when the console's expandable details landed.

## What each holds today

Read from ADR 0040 ("Which records", "Details and stacks") on 2026-12-10, not checked in the code:

- The log file takes the records of the `log` crate and of gadgets at the level of the setting `log_file.level` (default `warn`) and above. A dependency never goes below warn. A release build writes it, with the console on or off.
- The console takes every record while its switch is on, in a ring of 50,000 records. Its level pills hide Trace by default and show the rest.
- A warn or error line in the file ends with ` stack=<frames>`, at most 40 frames and 8 KiB, under byte budgets of the writer. In the console the same stack is a detail of the record, shown when the row is expanded or copied, with its own capture budget.
- A host record about a gadget carries a stack only in the console, not in the file.
- The record of a start, "Started Torchsnap <version>", is in the file at every level but `off`, below the chosen level too (`crates/torchsnap-app/src/logging/log.rs`, ADR 140; read in the code on 2027-01-01).
- The file bounds what one gadget adds per minute, the warnings about its answers included, and the console has no such bound (`crates/torchsnap-base/src/console/collector.rs`, ADR 139; read in the code on 2027-01-01).

## To decide

Whether the two should be one set of records and details (one level setting, the same stack rules), or whether the console as a live view and the file as a field trace stay different on purpose. Check the code against the list above first, then decide.
