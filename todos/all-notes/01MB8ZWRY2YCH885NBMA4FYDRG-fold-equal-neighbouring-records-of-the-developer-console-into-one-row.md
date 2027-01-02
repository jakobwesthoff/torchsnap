---
title: "Fold equal neighbouring records of the developer console into one row with a counter"
kind: improvement
component: ui
impact: low
horizon: someday
origin: discussion
tags: [logging, ux]
---
# Fold equal neighbouring records of the developer console into one row with a counter

When a gadget writes the same record many times in a row, the developer
console shows one line for each. Browser consoles show such a run as one line
with a counter, which keeps the other lines in sight. The developer console
should do the same.

## Context

In a log of 332 lines looked at on 2027-01-01, 70 lines equalled the line
before them. All 70 were the record of a notify that found no open view
(`told_no_view` in `crates/torchsnap-gadget-runtime/src/guest_lane.rs`). That
record is on Trace, so the neighbours still occur there. The other lines
differed in their duration or their operation.

## Proposal

Fold in the console window only (`ConsoleModel` and `rows.rs` in
`crates/torchsnap-app/src/windows/console/`). The log file and the
collected records keep every line.

Two records are equal when level, source, target, message and fields match.
Their time, duration and operation may differ.

## Open questions

- What a folded row does when it is expanded, selected or copied: all
  records of the run, or the newest one.
- How the filters for an operation and a thread treat a run whose records
  belong to several.

## Decisions

- 2027-01-01: not now. Without the notify record no equal neighbours were
  left in that log, and the filter, the selection, the expanding and the
  copying would all have to handle groups.

## Revisit when

A gadget floods the console with one line, or the notify records on Trace
get in the way.
