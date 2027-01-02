---
title: "Read no job status from a missing jobs table in the gadget SDK"
kind: bug
component: gadget-sdk
impact: low
origin: implementation
---
# Read no job status from a missing jobs table in the gadget SDK

Seen on 2026-12-11 on a Mac, at the first start of a release bundle with a fresh profile: the log showed a warning of `gadget.cap.sql` for the dictionary gadget, which today reads `Could not complete sql query: query: prepare SQL query: no such table: _torchsnap_jobs: Error code 1: SQL logic error`. Nothing breaks, but every fresh profile starts with a warning that reads like a fault.

## Problem

`jobs::status` in `gadgets/gadget-sdk/src/jobs/mod.rs` queries `_torchsnap_jobs` through `store::load`, but only starting a job creates the table (`store::ensure_table`). The dictionary gadget reads the status of its import job before any import ran (`gadgets/app-torchsnap-dictionary/src/import/tasks.rs`, `import/status.rs`), so the query fails until the first import.

The SDK copes with that: `store::load` takes "no such table" as "no job" and `status` answers `None`. The warning comes from the host, which logs every failed query of a gadget at warn level (`sql_failure` in `crates/torchsnap-gadget-runtime/src/runtime/host/sql.rs`) before the SDK sees the error. Read in the code; the cause of this one log line was not traced further.

## Suggested fix

Do not run the query that fails: let `store::load` look for the table in `sqlite_schema` first and answer `None` when it is missing. Creating the table on the first read is no option, since a gadget that never starts a job must get no table (`a_gadget_that_never_starts_a_job_gets_no_table` in `gadgets/gadget-sdk/src/jobs/tests.rs`).

A test next to it reads the status in a fresh database, expects `None`, and expects that no query failed.
