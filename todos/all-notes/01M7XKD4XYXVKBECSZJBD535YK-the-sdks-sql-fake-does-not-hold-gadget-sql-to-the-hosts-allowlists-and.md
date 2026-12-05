---
title: "The SDK's SQL fake does not hold gadget SQL to the host's allowlists and caps"
kind: bug
component: gadget-sdk
status: blocked
origin: implementation
tags: [gpui-rewrite, testing]
---
# The SDK's SQL fake does not hold gadget SQL to the host's allowlists and caps

Found while planning the SQL time and memory bounds for gadgets (2026-11-20). The SDK's test fake of `sql-storage` (`gadgets/gadget-sdk/src/testing/host.rs`, module `sql_storage`) mirrors the host's size limits but none of its SQL policy. A gadget's unit tests can pass on SQL that the host refuses, so the author finds out only when the gadget runs in Torchsnap.

## Problem

Read in the code (2026-11-20). `shared_connection` opens an in-memory database with foreign keys on, `SQLITE_LIMIT_LENGTH` at 16 MiB and `SQLITE_LIMIT_COLUMN` at 256, and `query` refuses a result over 16 MiB, all from `torchsnap_gadget_ui::limits`. It installs no authorizer. On the host, `crates/torchsnap-core/src/storage/sql_storage.rs` (`confine_connection`) denies `ATTACH`, `DETACH` and the process-wide pragmas today.

The SQL bounds work adds more on a gadget's connection that the fake would not mirror either:

- a pragma allowlist (a gadget may set `user_version`, `application_id`, `foreign_keys`, `defer_foreign_keys`, `recursive_triggers`, `query_only`, set `journal_mode` only to `wal`, and read the schema pragmas and the settings the host sets; every other pragma fails with "not authorized");
- a function allowlist (`json_patch`, `jsonb_patch`, `json_pretty`, `unhex`, `load_extension`, `dbstat` reads and others refused);
- at most 127 arguments per function, 1 MiB of SQL and 25 000 instructions per statement.

## Suggested fix

Install an authorizer and the same limits on the fake's connection, from one source both sides read, the way `SQL_COLUMNS` and `SQL_RESULT_BYTES` already come from `torchsnap_gadget_ui::limits`. The function and pragma lists then move into a crate both the host and the SDK depend on, or a test compares the two lists.

Tests in the SDK: a pragma, a function and an `ATTACH` the host refuses fail in the fake with the host's message; a statement with 128 function arguments fails; an allowed pragma and function still work.

## Relations

- Depends on: [A gadget's SQL can outrun its time limit and grow host memory without a bound](01M7WE4HCKHV34C2EB2XQ6MPE4-a-gadgets-sql-can-outrun-its-time-limit-and-grow-host-memory-without-a.md)
