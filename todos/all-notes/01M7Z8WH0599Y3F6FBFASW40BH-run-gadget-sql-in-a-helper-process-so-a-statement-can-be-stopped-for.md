---
title: "Run gadget SQL in a helper process so a statement can be stopped for good"
kind: improvement
component: gadget-host
horizon: next
origin: discussion
tags: [concurrency, capabilities, gpui-rewrite]
---
# Run gadget SQL in a helper process so a statement can be stopped for good

Each gadget's SQL connection lives on a thread of its own, `torchsnap-sql`. When a statement outlasts the call deadline, the host gives it up: the call traps, which counts as a crash of the gadget (ADR 0115), but the thread keeps running until SQLite returns, because a thread cannot be killed safely. A process can. Running each gadget's SQL in a helper process lets the host stop a runaway statement for good with SIGKILL. Jakob chose this route on 2026-11-23 (asqr 01M83THQCK1FW9HY2X2JQMXS3Z) over bounded ports of `trim`, `unhex` and `json_patch`, which are ruled out; the merged SQL rules stay as decided. He decided the design on 2026-11-23 (Decisions below). The generic helper mechanism of ADR 63 (`torchsnap_base::helper`, with the compile helper as its first kind) is in place, so this work adds SQL as its second kind; *The SQL kind in the generic mechanism* below says what that changes in the design.

## Problem

Measured tails of one call on 16 MiB values (debug build with SQLite at opt-level 1, Apple M4 Pro): `trim` about 100 h, `unhex` about 11.6 h, `json_patch` about 8 h (the measured points, 162 ms at 64 KiB and 691 ms at 128 KiB, put it nearer 3 h), `instr` and `replace` about 22 min, `like`/`glob` about 14 min (ADR 0045). SQLite checks the progress handler and an interrupt only at loop ends and row returns, so one long instruction cannot be stopped, and a statement of 16 384 instructions can chain thousands of such calls.

While a given-up worker runs it holds one core, up to the 128 MiB of its connection (`crates/torchsnap-storage/src/guest_sql/alloc.rs`), possibly the write lock, and sorter spills and temp tables on disk. The gadget's database does not open again until it ends: turning the gadget on fails with "the gadget's previous SQL statement is still ending" (`crates/torchsnap-gadget-services/src/caps/sql_storage.rs`), shown as a card note by sqlrules commit 6. The app and other gadgets are not affected.

## Today's seam

Everything outside `crates/torchsnap-storage/src/guest_sql` reaches a gadget's database through `GuestDatabase` and its methods (`crates/torchsnap-storage/src/guest_sql`): `open(path, migrations, bounds, given_up, limits)` from `SqlStorageCap::open_cut_by` at gadget start, before the guest's `enable` (`crates/torchsnap-gadget-runtime/src/bridge/start.rs`); `execute`, `execute_batch`, `query`, `begin`, `commit`, `rollback`, `end_dropped` and `vacuum` from the WIT `sql-handle` and its transactions (ADR 0059) (`crates/torchsnap-gadget-runtime/src/runtime/host/sql.rs`); `database_bytes` from the size warning at open; `rollback_open_transaction` from `clear_caps` when the instance ends (`crates/torchsnap-gadget-runtime/src/runtime/instance.rs`). Calls of one instance never overlap ("Every call holds the store mutex for its full duration", `instance.rs`), so a helper never has more than one request in flight. The host's own stores (`SqlStorage`, which frecency and website metadata use) share `open_confined`, `configure_connection`, `execute_on` and `query_map_on` with the gadget path (`crates/torchsnap-storage/src/sql_storage.rs`) and stay in the app process. The gadget database file is `<app data>/gadget-home/<id>/sql/storage.sqlite3`.

## Blobs came after this design

A gadget's blobs lie in its database since ADR 0119, and Torchsnap shows a stored blob as a picture (ADR 0121). The design below does not cover them yet:

- `Request` needs the operations of `crates/torchsnap-storage/src/guest_sql/blob.rs`: write, read, copy and delete. They work on chunks of 1 MiB, which fit into the planned frame.
- A picture is read while a call of the gadget may be running (`GuestDatabase::read`), so "never more than one request in flight" no longer holds. The reads of a picture must not wait behind a long statement for good, and giving one up must not end the helper.
- The estimate of the size was made without them.

The transfer itself is no obstacle by the numbers below: 16 MiB out and back took 20.7 ms.

## Designs

All three keep `GuestDatabase` as the seam and kill to stop a statement.

- **A. One helper per gadget instance, own executable (recommended).** `Contents/MacOS/torchsnap-helper-sql`, linking SQLite, rusqlite and `torchsnap-gadget-sql` and using none of GPUI, wasmtime or tokio (tokio is in its dependency graph through `torchsnap-base`). A kill hits one gadget only, and SQLite's process-wide state (allocator hook, `like` flags) becomes per gadget. Hardened runtime without the two entitlement exceptions of ADR 0017. Cost: a second binary to build, bundle, verify, sign and notarize.
- **B. One helper per instance, the app re-executing itself** with a hidden flag checked first in `main`, like `--verify-update` (`crates/torchsnap-app/src/main.rs`, `crates/torchsnap-app/src/update/verify_mode.rs`). No packaging change, but each helper loads the app's frameworks (AppKit, Metal and others) and inherits `disable-library-validation` and `allow-unsigned-executable-memory`. B can turn into A later by changing the launcher path.
- **C. One shared helper for all gadgets.** Lowest memory, but a give-up kills every gadget's connection, a hostile gadget can trigger kills over and over, and every client needs a reconnect path. Not recommended: it gives up the isolation the work is for.

Rejected outright: `fork` without `exec` from the multithreaded app; a warm pool of spare helpers (spawn is cheap, and a reused process would carry one gadget's state into the next); spawning on the first SQL call (migrations run at start, ADR 0045).

| | A own binary | B re-exec | C shared |
|---|---|---|---|
| Kill affects | one gadget | one gadget | all gadgets |
| Spawn per gadget start | ~1.4 ms | ~4.2 ms | once |
| Idle RSS before SQLite | ~1.9 MiB | ~8.7 MiB | ~1.9 MiB once |
| Entitlements | none | the app's two | none |
| Packaging work | bundle, verify, sign, notarize | none | as A |

Numbers from a std-only stand-in, release build, Apple M4 Pro, 2026-11-23, unsigned; B's stand-in links the app's 17 frameworks. 64-byte round trip over a socketpair 6.1 µs mean; 16 MiB out and back 20.7 ms median; SIGKILL to reaped 0.3 to 0.5 ms. Not measured: a signed helper, the real helper with SQLite, spawn under load.

## The SQL kind in the generic mechanism

`torchsnap_base::helper` already provides the framing (a `u32`
little-endian length and a postcard payload, refused over the kind's
`max_frame` before allocating), the `Hello` handshake with `PROTOCOL` and
the kind's `Identity`, `Supervisor<H>` with start, call with a deadline,
`Killer`, close and reap, `serve::<H>` on the helper side, `Program`
(found next to the app's executable, or the test binary re-executed with
`Program::test_binary`), and the packaging through one row of
`packaging/helpers.toml`: `just start`, `just bundle`, `just bundle-smoke`,
`tools/bundle-app`, `just signed-bundle`, `tools/verify-bundle` and the
update rehearsal read the table (`docs/development.md`, "Adding a helper
kind"). For SQL that means:

- The crate is `torchsnap-helper-sql`: library with the kind `Sql`, the
  `guest_sql` worker code and `SqlServer`; bin `torchsnap-helper-sql`.
  `torchsnap-storage` uses `Supervisor<Sql>`.
- `Request` covers the whole seam: `Migration`, `Open`, `Execute`,
  `ExecuteBatch`, `Query`, `Begin`, `Commit`, `Rollback`, `EndDropped`,
  `RollbackOpenTransaction`, `Vacuum`, `DatabaseBytes`, `Close`. The
  transaction state moves into the helper with the connection; the app
  keeps only the given-up flag. `Identity` is a build id, which with
  `PROTOCOL` catches a helper from a swapped bundle. `Failure.code`
  carries what the host downcasts today.
- One long-lived helper per gadget instance; `SqlServer::handle` keeps
  the connection and the transaction state across calls. `max_frame` is
  about 64 MiB plus slack.
- `GuestDatabase` holds a `Supervisor<Sql>` and a `Killer` and keeps the
  decided policy: kill at deadline plus `GRACE`, then `Abandoned`; kill at
  turn-off; close all at quit with one shared 500 ms wait.
- The helper's environment carries `TMPDIR` (through `Program`'s
  environment), so SQLite's temp files land in the user's temp directory
  and not in `/var/tmp`. The supervisor clears every other variable.
- Pipes replace the socketpair: stdin carries requests, stdout frames,
  stderr goes to the stderr sink (the gadget console) and the kept tail.
  A helper ends on EOF of its stdin, so it needs no `getppid` or kqueue
  backstop.
- `verify-bundle --check-helpers` runs the app's hidden `--check-helpers`
  mode; the SQL kind adds its self-check there (open an in-memory
  database and run `select 1`).

## Design A in detail

**Lifecycle.** Spawned in `GuestDatabase::open` at gadget start; the first request opens the database and runs the migrations. At instance end `clear_caps` asks the helper to roll back an open transaction (reported back, so the console record about the rolled-back transaction stays) and to close; after `CLOSE_WAIT` (500 ms) the host kills it. At deadline plus `GRACE` (250 ms) the host sends SIGKILL, reaps, marks the database unusable and returns `Abandoned`, which traps the call and counts as a crash, as today. At turn-off (ADR 0044) the host kills at once. The helper ends on EOF of its stdin, which comes when the app ends. At quit all helpers close at once with one shared 500 ms wait, which removes the per-gadget sequence of rollback and close waits (the gadgets' quit steps already run side by side, ADR 0044).

**Crate and bundle.** The crate `crates/torchsnap-helper-sql` receives the `guest_sql` worker code: worker, bounds guard with the progress handler, busy handler, per-owner allocator, size bounds. The architecture test (`crates/torchsnap-architecture/tests/architecture/`) gets a rule for it (the leaf rules ban `gpui*` and every `torchsnap-*` crate outside their `may_use` list). The architecture test already holds every `torchsnap-helper-*` crate to its row in `CORE_FAMILY_LAYERS`. Packaging is the table row (above). The app has no App Sandbox entitlement, so the child needs none.

**Update swap.** The updater replaces the bundle on disk (`adapters/bundle_swap.rs`), and a user can replace the app in Finder while it runs; the old app would then spawn the new helper. The helper's first frame names a protocol version and a build id, and on a mismatch the host refuses the open with "Torchsnap was updated; quit and reopen it". B has the same problem.

**IPC.** The generic mechanism's pipes and frames (above). The frame cap must stay above the largest legal frame: a result is capped at 64 MiB and a value at 16 MiB, migrations at 32 MiB each and sent one per frame. `Failure.code` carries what the host downcasts today (budget refusal, `MigrationTooLarge`, `SchemaNamesAlterFunction`, out of memory, deadline) and its text keeps the error texts the gadget gets. `time_left` is a duration since an `Instant` does not cross processes. Estimated cost: 10 to 20 µs per small call instead of 5 to 10 µs; a 16 MiB result about 10 ms more.

**After a kill.** SQLite's commit survives a process crash at any point (WAL, `synchronous = normal`). The advisory locks die with the descriptors, so the database opens again at once; the next opener rolls back the open transaction and recovers the WAL index; temp files are unlinked at creation and freed at exit; a large WAL is cut back to 16 MiB at the next checkpoint. The gadget sees what it sees today (trap, counted as a crash, console says why), but the "still running" card note and the "still ending" refusal go away, as do `GivenUpWorkers` and `HostNoteKind::SqlWorker`. One Warn record stays. A helper's stderr goes into the gadget's console; an unexpected exit traps and counts as a crash like a component's (ADR 0012, ADR 0115), with the exit status and the last stderr lines. A crash in SQLite reached by gadget SQL (such as the stack overflow that a call with many statements caused in 0.16) then ends the helper, not the app.

**Bounds before and after.** The call deadline stays in the host, which sends `time_left`. The progress-handler deadline, the 5 s lock wait, the 128 MiB per connection, the connection limits (64 MiB result, 16 MiB value, 2 000 columns, 16 384 instructions, 1 MiB SQL, 127 arguments), the database size bounds, the 5 min migrations, the authorizer and allowlists move into the helper unchanged. New: a hard end of a statement at deadline plus `GRACE`; VACUUM's copy-back becomes a real bound. An FTS5 rebuild has no budget of its own since ADR 0045: it runs under the call's wall-time limit (60 or 120 s), and a large rebuild belongs in a migration (5 minutes). Hostcall fuel stays in wasmtime.

**Tests without sleeps.** `SqlServer::handle` called directly for the SQL behaviour; the process path through `Program::test_binary` and `serve_test_entry` (the compile tests in `crates/torchsnap-gadget-runtime/src/runtime/cached_component_tests.rs` show the pattern); a test-only `Hang` request with an injected `GRACE` makes the kill deterministic, then checks `Abandoned`, the reaped child, reopening at once, committed rows present, uncommitted rows gone and `PRAGMA integrity_check`; a test-only `Abort` for the crash path; a fake helper with another protocol version for the handshake. Test-only kinds sit behind a cargo feature release builds do not enable. `bundle-smoke` in `just fullcycle` checks the helper in the bundle.

**Portability.** `just check-portable` and CI check the portable crates (`check-portable` in `just/quality.just`) on Linux and Windows. The client is `cfg(unix)`; on other targets `GuestDatabase::open` returns "gadget SQL needs a Unix host". The helper crate must compile on both, and the recipe gets `-p torchsnap-helper-sql`.

**WIT and SDK.** No change. `sql-handle.execute`, `query` and `vacuum` keep their signatures and error texts. The SDK's SQL fake stays in-process.

## Plan and size

Builds on the merged SQL rules (commit bdb6e291; commit 2 moves code out of `guest_sql`). About 8 commits, an estimated +2 500 / -900 lines with tests:

The generic mechanism took over the framing and codec, the start, handshake, kill and reap, and the packaging apart from the table row. The size below predates that and is a loose upper bound.

1. Crate `torchsnap-helper-sql` with the kind `Sql`, the worker code in `SqlServer`, in-process tests, its `CORE_FAMILY_LAYERS` row, its `packaging/helpers.toml` row, and its self-check in `--check-helpers` (L).
2. `GuestDatabase` as a client of `Supervisor<Sql>`: give-up by kill, test helpers through `Program::test_binary`; worker thread, `GivenUpWorkers` and the host note removed; the app process stops installing the per-owner allocator (L).
3. Helper stderr into the console; an unexpected exit traps and counts as a crash (M).
4. Quit and turn-off: close all helpers at once, kill at turn-off (S to M).
5. Docs: a new ADR amending ADR 0045, which holds the SQL bounds and the given-up rule (the numbers 0118, 0119, 0080 and 0046 this step first named are gone since the ADR consolidation of 2026-12-05); the docs site's imports page (https://docs.torchsnap.app/development/interfaces/imports/#time-and-memory-limits) on given-up statements; CHANGELOG; torchsnap-docs note on `next`; delete this todo (M).

## Risks

The update swap under a running app (handshake, needs a test); notarizing the nested helpers, which the compile helper meets first at its first notarized release; process spawning in tests under load; a helper crash becomes a trap instead of today's `Unusable` text, which authors may notice; moving code between crates while other branches touch `guest_sql`; a few MiB per SQL gadget (bundled SQL gadgets: calculator, bangs, dictionary and the clipboard history); a kill during VACUUM's copy-back or a checkpoint is safe by SQLite's design but cannot be placed exactly in a test.

## Follow-ups the helper makes possible

Not part of this work: `sqlite3_hard_heap_limit64` per helper instead of the per-owner allocator (its refusal count, which tells the budget's NOMEM from SQLite's "too large", needs a replacement first); `PRAGMA case_sensitive_like` allowed again, since only the gadget's own connection would see the flag; a memory backstop for the whole helper via `proc_pid_rusage`; a sandbox profile that confines the helper to the gadget's `sql/` directory and the temp directory.

## Decisions (Jakob, 2026-11-23, asqr 01M83W43CEN6D2BC8RKEEAJHWA)

1. Design A: one helper per gadget instance, own executable (now `torchsnap-helper-sql`, renamed on 2026-12-09 so every helper crate shares the prefix).
2. Turn-off: the host kills the helper at once.
3. A helper crash traps and turns the gadget off, with the log record and the error text shown in Settings (Jakob: "mit log und fehler text in settings"), so the Gadgets page tells the user why the gadget went off. The general rule for crashes came later and covers a helper crash too: the gadget starts again, and its fourth crash within an hour turns it off (ADR 0115, ADR 0129).
4. Crate: a new workspace crate, `torchsnap-helper-sql`.
5. Encoding: serde with postcard, after the licence check of the exact versions.
6. When: the next round, after everything on the current list (round 7 of the GPUI rewrite) is done. Jakob, verbatim: "horizon ist nicht someday, sondern wenn wir alles was wir aktuell noch in der liste der abzuarbeitenden dingen haben abgearbeitet haben. also quasi für die nächste runde, die wir dann planen".


