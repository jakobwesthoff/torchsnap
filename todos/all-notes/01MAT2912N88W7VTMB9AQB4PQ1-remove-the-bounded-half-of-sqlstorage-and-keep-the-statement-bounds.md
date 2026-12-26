---
title: "Remove the bounded half of `SqlStorage` and keep the statement bounds with the gadget database"
kind: refactor
component: backend
origin: review
tags: [cleanup, simplification]
---
# Remove the bounded half of `SqlStorage` and keep the statement bounds with the gadget database

`SqlStorage` has a second set of methods that run a statement under a gadget's time, size and abort limits. Only its own tests call them: a gadget's database has been a `GuestDatabase` with its own worker since the statement limits moved there. The cleanup review of 2026-12-26 found this. One reviewer found the unused methods, and two proposed independently to move the machinery behind them to the gadget database. It was read in the code and not tried.

## Today

In `crates/torchsnap-storage/src/sql_storage.rs` (1156 lines), `SqlStorage::open_bounded`, `execute_bounded`, `query_map_bounded` and `rollback_open_transaction` have no caller outside `sql_storage_tests.rs`. The search covered all crates, the gadget workspace, benches, examples and tools. The runtime does call a `rollback_open_transaction`, but the one of `GuestDatabase`. The methods are `pub` in a library crate, so the compiler does not report them.

They keep an `Option` alive all the way down: `open_with`, `run_migrations`, `query_map_on`, `BoundsGuard::install` and `InstalledBounds` each take the bounds or the statement slot as optional, because `SqlStorage` had no worker that could be given up.

The rest of the machinery has one user, `guest_sql/`, but lives in the file of the host's stores: `StatementBounds`, `GuestStatement`, `ClockSlot`, `StatementClock`, `WorkerSeams`, `LockWait`, `SchemaLook`, `InstalledBounds`, `BoundsGuard`, `migrate_bounded`, `set_limits`, `restore_limits` and `PROGRESS_INTERVAL`. For it, `sql_storage.rs` imports `SleepStep` back from `guest_sql`.

## Proposal

1. Delete the four methods. `open_with` becomes part of `open`; `run_migrations` and `query_map_on` lose their bounds.
2. `BoundsGuard::install` and `InstalledBounds::install` take a `GuestStatement`, not an `Option`, and the clock in `InstalledBounds` is no longer optional. `query_map_looking` keeps its optional bounds, since the host's queries pass none.
3. Move the types above to `guest_sql/bounds.rs`. `busy.rs` then imports `ClockSlot` and `LockWait` from there.

About 60 lines of production code go and about 350 move. `sql_storage.rs` is then the host's store and nothing else. No further module tree is needed.

## The tests

Most tests of the four methods check something that a test of `GuestDatabase` or of the runtime checks as well, and can go:

| Test in `sql_storage_tests.rs` | Counterpart |
|---|---|
| `a_statement_that_never_ends_stops_at_the_deadline` | `a_statement_sqlite_stops_answers_with_its_error_and_the_database_stays_usable` (`guest_sql/tests.rs`) |
| `a_statement_stops_at_once_when_its_abort_flag_is_set` | `a_statement_of_a_call_that_is_turned_off_is_stopped` (`sql_tests.rs` of the runtime) |
| `an_execute_that_never_ends...` | `an_execute_that_never_ends_stops_with_the_call_limit` (runtime) |
| `a_result_over_the_cap_stops_the_query` | `a_result_past_the_cap_is_too_large` (runtime) |
| `a_migration_that_never_ends...` | `a_migration_sqlite_stops_fails_the_open_with_the_time_limit` (`guest_sql/tests.rs`) |
| `a_transaction_left_open_is_rolled_back...` | `the_rollback_ends_a_transaction_the_gadget_left_open` (`guest_sql/tests.rs`) |
| `a_statement_with_too_many_instructions...`, the refusal | `a_statement_past_the_instruction_limit_says_it_is_too_large` (`guest_sql/tests.rs`) |
| `an_interrupted_statement_leaves_no_deadline_on_the_connection` | `a_dropped_guard_leaves_no_deadline_behind`  |

These have **no counterpart on the host** and must be moved to `GuestDatabase` before the methods go:

- `many_small_rows_count_with_the_room_their_cells_take`, together with `a_result_under_the_cap_is_returned_whole`.
- `a_stored_value_over_the_cap_cannot_be_read_by_a_bounded_statement`.
- `a_value_over_the_cap_is_refused_and_the_limit_is_lifted_afterwards`, the refusal.
- The refusal of 2001 columns in `a_gadget_statement_holds_2000_columns_and_refuses_more`. The test of the gadget database covers only the 2000 that are allowed.
- `a_statement_with_too_many_function_arguments...` (127 allowed, 128 refused).
- `without_an_open_transaction_the_rollback_changes_nothing`.
- That the limits are back to their old values afterwards, which four tests check in passing, `a_migration_within_the_deadline_runs_and_leaves_the_connection_unbounded` among them. One test at `BoundsGuard` is enough.

For the value, column and argument limits there are tests of the SDK's fake and of the constants in `gadget-sql`, but these do not run the host's code.

The tests of `materialize_row`, `set_limits` and `InstalledBounds` (`a_wide_row_is_refused_before_it_is_copied` and its neighbours) do not use the four methods. They stay, and move with the code they test.

## Watch out for

- rusqlite 0.43 changed `BoundsGuard` (it holds the connection exclusively) and added two tests that call `BoundsGuard::install(..., None)`: `a_statement_s_deadline_needs_no_memory_after_the_first` and `a_dropped_guard_leaves_no_deadline_behind`. They need a `GuestStatement` afterwards. The four methods are still there and still without a caller after that update.
- `sql_storage.rs` keeps one import from `guest_sql`, `alloc::ensure_installed`. It has to run before the first SQLite connection of the process, the host's included.

Against it: the move alone changes no behaviour, and the bounds are security code. The deletion is worth doing even if the move is not.

## Done when

`rg '_bounded' crates/torchsnap-storage/src/sql_storage.rs` finds nothing, each test in the second list has a successor that runs against `GuestDatabase` or `BoundsGuard`, and the storage and runtime tests pass.

Effort: medium.

## Relations

- Relates to: [Add an in-memory constructor to SqlStorage for tests](01M1KD7A5VTV5AWHDT1AMSZ2DR-add-an-in-memory-constructor-to-sqlstorage-for-tests.md), which builds on `open_with`
