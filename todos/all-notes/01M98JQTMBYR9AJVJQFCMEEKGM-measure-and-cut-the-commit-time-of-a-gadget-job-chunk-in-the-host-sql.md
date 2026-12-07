---
title: "Measure and cut the commit time of a gadget job chunk in the host SQL storage"
kind: improvement
component: backend
status: needs-discussion
impact: low
horizon: someday
origin: implementation
tags: [performance]
---
# Measure and cut the commit time of a gadget job chunk in the host SQL storage

An option, not a plan. When the dictionary gadget imports the Ding word
list as an SDK job, each chunk's `tx.commit()` takes 10 to 23 ms, on
average 19 ms. Over a first import of about 280 chunks (1,000-row
batches) that is 5.5 s of about 50 s; with 2,000-row batches the import
takes 39.8 s in 214 chunks. Measured on mother on 2026-12-07 through the
real runtime with a temporary timing probe in the SDK driver
(`notes-step4b.md`, "Step 4c", in the Linux logbook). The helper's own
checkpoint and status write in the same transaction costs 0.2 ms, so the
helper is not the cost.

## Suspected cause

Not measured on its own: SQLite's WAL autocheckpoint, which runs on the
committing connection with an fsync once the WAL passes its page limit.
The commit time rises from 10 to 23 ms over an import as the database
grows.

## Options

- Time the commit split into the WAL write and the checkpoint first.
- Raise `wal_autocheckpoint` for gadget databases, or checkpoint less
  often while a job runs, and checkpoint once when it ends. Up to about
  5 s of a 40 s import.
- Downsides: a larger WAL between checkpoints (the dictionary's vacuum
  already writes up to 97 MiB of WAL), more disk use counted against a
  gadget's `max-size`, and a longer checkpoint at the end.

## Also seen

Each `execute_batch` call has a fixed cost of about 1.2 ms (500-row
against 1,000-row batches). The step-3 host benchmark (2 M rows/s) used
one table without indexes and does not show it.

## Revisit when

A gadget's long work through jobs is too slow for its users, or the
host-run jobs of the related todo are taken up.

## Relations

- Relates to: [Let the host run a gadget's long work as jobs with progress, cancel and resume](01M984RPGPM0NN47H6SWPKHFAW-let-the-host-run-a-gadgets-long-work-as-jobs-with-progress-cancel-and.md)
