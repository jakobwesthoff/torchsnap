---
title: "A gadget SQL call with many statements aborts the app"
kind: bug
component: gadget-host
impact: high
origin: review
tags: [security]
---
# A gadget SQL call with many statements aborts the app

A gadget can crash Torchsnap with one SQL call that holds many statements, for example `SELECT(1);` repeated 100 000 times. rusqlite 0.40.2 checks for a second statement by calling itself once per statement of the remaining text (`Connection::prepare_with_flags`, which prepares the tail through `prepare` again), keeping every prepared statement alive on the way down, so the thread runs out of stack and the process aborts.

## Problem

Gadget SQL reaches `conn.execute` and `conn.prepare` unchanged in `src-tauri/src/storage/sql_storage.rs` (`execute_on`, `query_map_on`). Nothing before them refuses a second statement.

Reproduced on the GPUI rewrite on 2026-11-21: a call of 100 000 `SELECT(1);` aborted the process with "thread 'torchsnap-sql' has overflowed its stack". `main` uses the same rusqlite version and the same path; not run on `main` itself.

## Decision

Jakob, 2026-11-21: no patch release for `main`. The GPUI rewrite refuses a second statement without recursion (shared `gadget-sql` crate, `statement::prepare_one`), and the next release from the rewrite ends this bug. Close this todo with that release.
