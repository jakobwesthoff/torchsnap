---
title: "Read no job status from a missing jobs table in the gadget SDK"
kind: bug
component: gadget-sdk
impact: low
origin: implementation
---
# Read no job status from a missing jobs table in the gadget SDK

Seen on 2026-12-11 on the Mac, at the first start of a release bundle with a fresh profile: the log shows `WARN gadget.cap.sql [gadget:dictionary]: query failed: query: prepare SQL query: no such table: _torchsnap_jobs: Error code 1: SQL logic error`. Nothing breaks, but every fresh profile starts with a warning that reads like a fault.

## Problem

`jobs::status` in `gadgets/gadget-sdk/src/jobs/mod.rs` queries `_torchsnap_jobs` through `store::load`, but only starting a job creates the table (`store::ensure_table`). The dictionary gadget reads the status of its import job before any import ran (`gadgets/app-torchsnap-dictionary/src/import/tasks.rs`, `import/status.rs`), so the query fails until the first import. The host logs the failed query at warn level, and `status` logs its own warning. Read in the code; the cause of this one log line was not traced further.

## Suggested fix

Let `status` (and `store::load` for any other reader) treat a missing table as "no job", for example by checking `sqlite_master` first, or create the table on the first read. A test in `gadgets/gadget-sdk/src/jobs/tests.rs` reads the status in a fresh database and expects `None` without a warning.
