# 45. Bound what a gadget guest may use

Date: 2026-11-20

## Status

Accepted

Amends [10. Give every gadget its own SQL database and file storage, confined to its own state directory](0010-give-every-gadget-its-own-sql-database-and-file-storage-confined-to-its-own-state-directory.md)

Amends [18. Distribute gadgets as archives, bundled or installed through a review queue](0018-distribute-gadgets-as-archives-bundled-or-installed-through-a-review-queue.md)

Amended by [55. Run an FTS5 rebuild in a gadget call under the call's time limit](0055-run-an-fts5-rebuild-in-a-gadget-call-under-the-call-s-time-limit.md)

Amended by [60. Count a gadget call's time limit in wall time and give a gadget one teardown time](0060-count-a-gadget-call-s-time-limit-in-wall-time-and-give-a-gadget-one-teardown-time.md)

Amended by [67. Give gadgets batch statements, transactions and file readers](0067-give-gadgets-batch-statements-transactions-and-file-readers.md)

Amended by [69. Write a gadget's stdout and stderr as its console records](0069-write-a-gadget-s-stdout-and-stderr-as-its-console-records.md)

## Context

A gadget guest ran with no limit on time, memory or the data the host copies
out of it. A `filesystem` read took any path the allowlist passed, so a FIFO
blocked the calling thread, and an HTTP response had no size cap.

Under Winch at wasmtime 49.0.5 an epoch deadline stopped a guest that loops,
and it cost nothing measurable (the runtime now takes wasmtime 51). Wasm fuel costs a factor of 1.8 to 2.5 on
allocation-heavy guest code and does not count a bulk memory instruction by
the bytes it moves.

A gadget needs no permission to wait. `thread::sleep` in a guest is a WASI
clock subscription followed by a blocking `poll`, a host call that the epoch
deadline does not reach.

A failed call into a component poisons its store, so a call that a bound
stops ends the instance, which [12. Let the host own a gadget's enable state, show a failed start and turn a crashed gadget off](0012-let-the-host-own-a-gadget-s-enable-state-show-a-failed-start-and-turn-a-crashed-gadget-off.md) turns off.

## Decision

All values are first values.

**Time.** The time bound is the epoch deadline only, not fuel. One thread
increments the engine's epoch every 50 ms while a guest call runs and sleeps
while none does. Before instantiating and before every export call, on
whichever thread makes it, the host sets the deadline. A call gets 60 seconds
for `query.answer` and the calls of the `ui` export (`ui.describe` included),
and 120 seconds for `enable`, `query.describe`, `update` and `stats`. Instantiating a component also gets 120
seconds. A call that has had its limit stops, and the gadget is turned off
like one that crashed: the limit is a backstop for a call that has very likely
hung. `disable`, and a view's `close` that a turn-off owes, get 2 seconds and
are not a crash: their result is not used, and a turn-off or a quit waits for
them.

**Slow calls.** A call of `query.answer` or of the `ui` export that has run for
2 seconds, and any other call except a teardown one that has run for 10
seconds, is reported slow: a note on the gadget's card and one warn record in
its console name the call, the time it ran and its limit, with the time its
FTS5 rebuilds may take beyond it where it has such time, and when it ends
the note goes with one record that says after how long it ended or was
stopped. A turn-off or a crash takes the note of a call that still runs. The
call goes on. The time is wall time from
the moment the call holds the gadget's store, so a call held up in a SQL
statement or a WASI wait counts as slow, and the epoch ticker looks for slow
calls on each tick. The console's own record for an operation still open after
5 seconds stays: it counts from when the operation opened, so it is the only
record of a call that waits behind another.

**Time in the host.** The limit counts the guest's own compute. The WASI
`poll` and `pollable.block` calls, and the `opener` calls `open-url`,
`open-path` and `reveal-path`, which wait for `/usr/bin/open` to exit, wait
without charging their time to the limit, since the guest is not computing.
Every other host call counts as
guest compute: a copy of a large argument, and a SQL statement, which runs on
the host's CPU for the guest, except an FTS5 rebuild (see SQL). The waiting time is charged to a ceiling of the
limit plus 30 seconds, and a call that reaches the ceiling stops. The WASI
`poll` and `pollable.block` calls are replaced by versions that end at the
ceiling. An `opener` call waits for `/usr/bin/open` at most until the ceiling:
there the host kills `/usr/bin/open` and its process group, and the call stops.
Killing it does not take back a request it has already handed to
LaunchServices. A request, a command or a lookup a gadget starts runs outside the
call, over the `requests` imports, and costs the call nothing.

**Commands.** A command's timeout is the gadget's own, 10 seconds without
one, cut to the matched rule's `timeout-ms-max` and to 30 minutes. Its output
cap per stream is the gadget's own, 4 MiB without one, cut to the rule's
`max-output-bytes` and to 64 MiB. A call whose stdin is longer than the rule's
`max-stdin-bytes` is refused as `denied`: stdin cannot be cut
without the command reading other input than the gadget sent. ADR 18 says the
host does not enforce these per-rule limits; it does, and ADR 21 shows them
in the install review. Writing a command's stdin, waiting for it and
draining its stdout and stderr share the command's timeout. When the timeout passes, the
process group gets a terminate signal and, after up to 250 ms, a kill signal,
and the pipe readers and the stdin writer are abandoned, so a process that
left the group and keeps the pipes open cannot hold the call. That kill
sequence adds up to 500 ms beyond the timeout. After the command exits, the
stdin write gets 500 ms more and the pipe drain 600 ms (500 ms of grace and
100 ms for readers the runtime polls late after a stall), inside the
timeout. A command that exits while another process still holds its pipes
open ends the call after that grace with the command's exit status and the
output read so far, marked `output_incomplete`, and the host logs a warning
on `gadget.cap.command`. The call's timeout is
the only thing that ends a call with `Timeout`. A command does not
outlive its call: the process group is killed whenever the call ends, so a
background process that stays in the command's process group ends with it.

**SQL.** A gadget's SQL statement is interrupted when the guest time the call
has left or the ceiling is used up, whichever comes first, and the statement
fails with an error that names the time limit. A query refuses a result that
would take more than 16 MiB in memory, counting each cell at the room of a
value plus the length of its text or blob, and refuses a row before copying
it. A statement has at most 2 000 columns, SQLite's default. `SQLITE_LIMIT_LENGTH` is 16 MiB for
a gadget's statements, so a gadget can neither write nor read a single value
over 16 MiB: a value the host stored above that cannot be read back by the
gadget. A gadget's migrations run under the same limits with 5 minutes as
their deadline. The database opens, and
the migrations run, when the gadget starts: on the thread that runs its
start, before the guest's `enable`, and not while the app loads its gadgets.
A gadget that is off opens no database, and a migration that reaches its
deadline fails the gadget's start. A turn-off or a quit stops the migrations,
so the deadline holds nothing the user cannot end. While the open still runs
after 2 seconds, and every 30 seconds after, the gadget's console gets a
record that the migrations run; when an open that got one ends, one record
says after how long the database opened, the migrations were stopped by a
turn-off, or the open failed. The host runs the pending migrations of
an open in one transaction of its own, which takes the write lock first
(`BEGIN IMMEDIATE`), reads `user_version` again under it, runs the
migrations past that count and sets `user_version` to the number of
migrations before it commits; a connection that waited for the lock while
another one, such as a given-up open's, ran the same migrations runs
none of them again. A migration that fails rolls back every
migration of that open, so the next start runs them again from the same
database. A migration cannot begin, commit, end or roll back a
transaction of its own: those statements fail with "not authorized", and
savepoints work. A migration file or a call's statement that holds a NUL
byte is refused, since SQLite would end the text there and drop the rest
unseen. A database whose `user_version` is negative or larger
than the number of the gadget's migrations does not open. A gadget may
declare no migration. Each instance opens a connection of its
own and closes it when the instance ends. Time a statement spends waiting
for a lock counts as guest time; the wait ends at the statement's deadline,
when the gadget is turned off, or after 5 seconds. The host's own stores
are not under these limits.

**FTS5 rebuilds.** In a call of `enable`, `query.describe`, `update` or `stats`, the
statement `INSERT INTO t(t) VALUES('rebuild')` runs on a time of its own: 5
minutes in all for the rebuilds of the call, the time a migration gets, in
place of the guest time the call has left. `query.answer`, the calls of the `ui`
export, the teardown calls and the instantiation of the component have none:
the first two hold the lane while the user types or looks at a view, a
turn-off or a quit waits for the teardown calls, and no export of the gadget
runs yet when it is instantiated. The host grants the time only to that text,
with the same name twice, `'rebuild'` in any case and no bound parameter,
schema prefix or second statement, and only when the name stands for an FTS5
virtual table of the temp or else the main schema that no foreign key of
another table names a shadow table of, that no index or trigger of its own
sits on a shadow table of, and whose content is its own,
`content=''` or a plain table of the same schema without a VIRTUAL generated
column. FTS5 reads any non-empty prefix of `content` as that option, so the
host does too. What the host asks for is what the rebuild runs: a plain table
or a view with a column of its own name can carry a trigger that runs any SQL
for the same text, and SQLite allows no trigger on a virtual table; a view or
a virtual table as content runs its own SQL for each row, and a VIRTUAL
generated column is computed on each read; the rebuild empties the shadow
tables, where the foreign key of another table with `ON DELETE CASCADE` runs
the triggers of its table when a gadget has turned `foreign_keys` on; and an
index or a trigger on a shadow table runs with every row the rebuild writes
there. A name
that is anything else, a text the host cannot read with certainty, an FTS3 or
FTS4 table and the other FTS5 commands, `'optimize'` and `'integrity-check'`,
run under the limits of any statement, so an FTS3 or FTS4 rebuild of a very
large database can outlast the call. The time a rebuild runs, up to what is
left of the 5 minutes, is not charged to the call's limit, and the call's
ceiling grows by it. The host chooses one deadline when the statement starts:
the end of the 5 minutes that are left, or, when the call has more guest time
left than that, the statement runs as any statement on the guest time. A
rebuild that runs to the end of the 5 minutes is stopped there. SQLite stops
it at its next look at the deadline, and the statement fails with "the FTS5
rebuild used up the 300 s a call has for rebuilds"; a rebuild SQLite does not
stop is given up like any statement, and the call stops with "an FTS5 rebuild
ran longer than the 300 s a call has for rebuilds". A turn-off ends a rebuild
as it ends any statement.

SQLite looks at its progress handler and at an interrupt only at the end of
a loop and when it returns a row, so a statement without a loop, or one long
instruction, runs on past any deadline. A gadget's connection therefore
lives on a thread of its own, and the call waits for a statement until the
statement's deadline or the gadget's abort, and 250 ms more. A statement
still running then is given up: the call ends as one past its limit, and the
gadget is turned off. The given-up statement is interrupted and its
connection is not used again; the thread ends when the statement does, and
until then the gadget's database does not open again. While a given-up
statement of a gadget runs, the gadget's card in Settings carries a host
note saying so, also while the gadget is off; the note stays through a
turn-off and a start, and goes when the last such statement of the gadget
ends. The gadget's console gets a warning when the first is given up and
a line when the last ends, with the seconds it ran after the give-up. The
migrations of a
start run on that thread the same way, and a turn-off or a quit while the
gadget starts cuts them as it cuts a statement.

A gadget's connection allows only the pragmas and SQL functions that keep
to these bounds; every other one fails with "not authorized". A gadget may
set `user_version`, `application_id`, `foreign_keys`, `defer_foreign_keys`,
`query_only` and `recursive_triggers`, set `journal_mode` to `wal`, run
`quick_check` and `integrity_check` with any value, read the schema
pragmas and read the settings the host chose. It may
call SQLite's core, aggregate, window, date and time, JSON and full-text
search functions, FTS3's `optimize` and R*Tree's `rtreecheck`, among them
`json_patch`, `jsonb_patch`, `json_pretty` and `unhex`, whose time grows
with the product of their arguments' sizes; `rtreedepth`, `rtreenode`,
and every function a later SQLite adds are refused until listed, and so
is the `dbstat` table.

SQLite asks the authorizer about a function only while it resolves the
expression that calls it. It never resolves a column's default, and it
resolves a CHECK constraint, an index expression or a generated column of
a database it loads without asking. So when it opens a gadget's
connection, the host replaces every function the allowlist does not name,
as `pragma_function_list` lists them, by one that fails with "<name>() is
not allowed in a gadget's SQL"; SQLite looks a function up on the
connection before its built-in ones. The same holds for SQLite's internal
functions, which that list does not show and which only the resolver
refuses elsewhere: the nine of `ALTER TABLE`, one of which reads the
schema at an index it does not check, and the four that test SQLite's
expression code. SQLite runs its own `ALTER TABLE` functions in the nested
parse of `ALTER TABLE`, which prefers built-in functions, so renaming,
adding and dropping columns, adding and dropping constraints, and setting
and dropping NOT NULL work. A
column added with a CHECK constraint, a generated column added NOT NULL,
and any column added to a STRICT table make SQLite check the existing
rows in a nested query of `pragma_quick_check` over the table, which the
authorizer allows. `ADD CHECK`, `ADD CONSTRAINT` and `ALTER COLUMN ... SET
NOT NULL` check the existing rows in the nested parse with SQLite's own
`sqlite_fail`. SQLite resolves the expression of an added CHECK first in
the gadget's statement, where the replacement of an internal function
passes SQLite's check for internal functions, and then pastes the
expression's text into the nested parse, where SQLite's own internal
function runs with the gadget's arguments; `sqlite_drop_column` indexes
the connection's schemas with its first argument unchecked. So a gadget's
statement, or migration file, that names one of the nine `ALTER TABLE`
functions is refused before SQLite sees it, with "a gadget's SQL may not
name SQLite's internal function <name>". A name counts in any ASCII case
and wherever no identifier character of SQLite stands next to it, in a
string or a comment as well. The replacement does not reach into the
nested parse either for an expression the schema holds: a generated
column that the row check of `ADD CHECK` or `SET NOT NULL` reads is
computed there with SQLite's own function, and an older host let a gadget
write such a column, since the replacement passed for an ordinary
function. So when the host opens a gadget's database, before the gadget
runs anything on it, it reads the schema, and a database whose schema
names one of the nine does not open: the gadget does not start, with
"the gadget's database names SQLite's internal function <name> in its
schema, which a gadget's SQL may not name" on its card and in its console.
The open fails if a replacement cannot be
registered.

Triggers may fire each other 16 levels deep, foreign key actions included,
and a trigger fires itself when the gadget turns `recursive_triggers` on,
within the same depth. The functions are SQLite's own, those whose time
grows with the product of their arguments' lengths included: `instr`,
`replace`, the two-argument `trim`, `ltrim` and `rtrim`, `like`, `glob`,
`unhex`, `json_patch`, `jsonb_patch` and `json_pretty`. SQLite searches an
index for a pattern's prefix only with its own `like` and `glob`: a LIKE
with an index in `COLLATE NOCASE` and a GLOB with an index in the default
collation. `case_sensitive_like`, which would let a LIKE use the
latter, is refused: SQLite registers its own `like` on the connection
again for it, and when that fails, while a statement of the connection
runs or when memory runs out, it sets the flags on the built-in `like`
that every connection of the process shares (`sqlite3RegisterLikeFunctions`
in SQLite 3.53). A function takes at most 127 arguments, and a statement at most
1 MiB of SQL that compiles to at most 16 384 instructions. A statement of
a migration may compile to at most 32 768 instructions, so a seed of about
16 000 rows in one `INSERT ... VALUES`, two instructions a row, still
runs; past that the open fails with "the migration statement compiles to
more than 32 768 instructions or needs more memory than SQLite could
get". SQLite refuses a program when the next doubling of its room for
instructions would pass the limit, and that room starts at what the
program's first allocation holds, so the largest program that compiles
depends on SQLite's allocator and the limits are its upper bounds.
Measured on Apple Silicon, the host compiles at most 16 382 instructions
for a call and 32 766 for a migration, the SDK's fake 16 384 and 32 768.
A statement of a
migration, with the comments and whitespace before it, may be 32 MiB long,
the largest file the host reads; the host hands SQLite each migration file
with a NUL at its end, so SQLite parses it in place and counts the length
per statement. The host runs a migration file statement by statement and
looks at the deadline and the turn-off before each.

**Indexes on a full-text table's internal tables.** A gadget's statement or
migration cannot create an index on an internal table of a virtual table of
the same schema: `<name>_data`, `_idx`, `_docsize`, `_content` and `_config`
for FTS5, `_content`, `_segments`, `_segdir`, `_docsize` and `_stat` for FTS4.
An FTS5 `'rebuild'` over an expression index on one of them recurses without
end and overflows the stack of the thread that runs it, which aborts the app:
on a thread with a 256 MiB stack it overflows as it does on a small one, over
ten documents. SQLite's authorizer sees the table of each `CREATE INDEX` but
may not read the schema, so the host records the indexes while a statement is
prepared and asks the schema before the statement runs, for a call's
statement and for each statement of a migration. The statement fails with "the
index burn on notes_data is not allowed: indexes on the internal tables of the
full-text table notes are not allowed". The host asks the same before it makes
a virtual table over a table that has the name of one of its internal tables
and an index of its own: FTS4 takes over an existing table named `_stat`,
where SQLite refuses to make the other internal tables over one. A database
that already holds such an index does not open, and the gadget's console says
why. SQLite refuses some other orders of the same objects itself: an FTS5
table, or an FTS4 table other than over `_stat`, over a table that has the
name of one of its internal tables; a rename of a full-text table onto the
names of tables that exist; and an index on the internal tables of a
full-text table that was dropped, which went with it. One order stays open: a
rename gives a full-text table the internal tables of its new name, and a
table a gadget made under such a name before, with an index or a trigger,
becomes one of them when the full-text table has no table of that name of its
own (FTS3 has no `_stat`, an FTS5 table with `columnsize=0` no `_docsize`).
An FTS3 `'automerge=8'`, an insert, `'optimize'` and `'rebuild'` over such an
index ran without aborting. The host does not depend on listing the routes:
after each statement of a gadget that changed the schema, and after each
statement of a migration, it reads the schema for an index or a trigger on an
internal table of a virtual table of the same schema (a temporary trigger can
sit on a table of main). When it finds one the statement fails with the same
refusal, a migration is rolled back, the database is not used again, and the
next open refuses it as above. A table named like an internal table, such as
a gadget's own `notes_data` without a virtual table `notes`, takes an index.

A gadget's own `VACUUM` fails, since SQLite copies the database into a
transient database it attaches with `ATTACH ''`. The gadget asks the host
for one with `sql-handle.vacuum`: the host runs SQLite's `VACUUM` on the
gadget's connection under the bounds of a statement of the call, with
one attached database allowed and an authorizer that allows an attach of
the empty name and otherwise asks the gadget's own; it runs the schema's
`CREATE` statements again under a migration's size limits, and then
truncates the WAL with a checkpoint. The attach limit, the size limits
and the authorizer go back when the VACUUM ends, also when it fails.
`VACUUM INTO`, a gadget's own `ATTACH` and the host's stores stay as [65.
Confine SQL storage connections to their own
database](0010-give-every-gadget-its-own-sql-database-and-file-storage-confined-to-its-own-state-directory.md)
has them. The progress handler stops the VACUUM while it copies the rows;
the copy back into the file, the commit and the checkpoints after it run
on past the deadline, in time that grows with the database. Over a
database of 256 MiB with half its rows deleted the VACUUM took 0.47
seconds, 0.28 of them after the last look at the progress handler, and
the file went from 257 MiB to 128 MiB (debug build, Apple M4 Pro); a
database at the 256 MiB bound fits the call's limits with room to spare.

Every allocation SQLite makes for a gadget's connection is counted against
that connection, and the connection may hold at most 128 MiB. A block
counts with what it takes of the heap, its header and the allocator's
rounding included. A statement that fails out of memory after an
allocation past that was refused ends the call as one past its memory
limit, and the gadget is turned off; a statement that fails for another
reason, after SQLite did without a refused allocation, returns its own
error. SQLite has one memory counter
for the whole process and no limit per connection, so the count sits in an
allocator around SQLite's own: it is installed before SQLite starts, puts a
16-byte header in front of each block that names the connection it is
charged to, and charges everything SQLite allocates on a gadget's thread to
that gadget. The host's own databases are not counted and not limited. If
the allocator cannot be installed because SQLite started before, a gadget's
database does not open. SQLite is built without
`SQLITE_ENABLE_MEMORY_MANAGEMENT`, so each connection keeps its pages in a
cache of its own: with one cache for all, a connection at its limit would
take another's page, which stays charged to the gadget that allocated it.

A gadget's database file may grow to the size its manifest names with
`[storage.sql] max-size`, a whole number of KiB, MiB or GiB such as
`"512 MiB"`, and to 256 MiB without one; its temporary tables may take as
much again in a pager of their own, each counted in pages of its own
size. A `max-size` below 1 MiB, or in another form, refuses the manifest.
One past 4 GiB, the cap of this host, is held to 4 GiB, and the host
writes a warning to the gadget's console when it loads the gadget; the
SDK's test harness prints the same line. The install review names a bound
other than 256 MiB ("its own database of up to 1 GiB"), and an update
that raises the bound counts as a changed permission; a lower or an
equal one does not.
SQLite keeps these bounds on the connection, not in the file, so the host
sets them on every open. A write past a bound fails with SQLite's "database
or disk is full", the text a full disk gives as well; it is an ordinary
statement error, and the gadget stays on. A statement that SQLite gives a
statement journal, such as an `INSERT .. SELECT` into a table with a
constraint, is rolled back alone. Any other write past the bound, and a
commit past it, rolls back the gadget's whole open transaction, and the
gadget's `COMMIT` then fails with "cannot commit - no transaction is
active". FTS5 writes its index at the commit, so its inserts succeed and
the commit fails. Rows deleted from a plain table free pages for later
writes. Deleting many rows of an FTS5 index at the bound fails, since FTS5
writes each deletion as an entry of its own; `DROP TABLE` frees its pages.
A database that grew past the bound before, or whose update lowered the
bound below its size, keeps its data and takes no new page: the gadget
starts, reads work, and a write that needs a new page fails as on a full
disk. The host then writes to the gadget's console how much the database
takes against its bound, and that writes fail until the gadget deletes
rows and runs VACUUM; once a VACUUM shrank it, the bound applies again as
far as the file allows. The
migrations of an open get 16 MiB of room past the bound, or past the file's
size if it is larger, so a full or an oversized database still takes an
update that adds a table; the bound afterwards keeps the pages they added,
so each batch of pending migrations, which only an update of the gadget
brings, grows the file by at most 16 MiB. The temporary tables keep their
bound while the migrations run. The WAL is cut back
to 16 MiB at the first commit after a checkpoint started it over, or to that
commit's size if it is larger.

The SQL fake of the gadget SDK's `testing` feature puts the same rules on
its connection, from the crate `torchsnap-gadget-sql` that the host takes
them from as well: the confinement, the pragma and function allowlists,
the function replacements, the limits on values, columns, function
arguments, SQL length, instructions and trigger depth, the bound of
the database and of its temporary tables that its manifest names, and the
loop that runs
the migrations in one transaction. It has no deadline and
no memory budget, and its database
is in memory, without the WAL limit or the migration headroom.

**Memory.** All linear memories and tables of one store share 256 MiB. A
store may declare at most 128 instances, 16 memories and 16 tables.

**Lifted data.** wasmtime charges every string and list it copies out of the
guest to a hostcall fuel that starts afresh for each lift, that is for the
arguments of one host call and for the result of one export. The host sets it
to 48 MiB.

**Files.** `filesystem.read_file` reads regular files only. It checks the type
before opening, opens without blocking and, on Unix, without following a
symlink in any component (`O_NOFOLLOW_ANY` on macOS, `openat2` with
`RESOLVE_NO_SYMLINKS` on Linux, falling back to `O_NOFOLLOW` where `openat2`
is unavailable), checks the type of the handle again, and refuses a file over
16 MiB. A directory swapped for a symlink after the path was resolved is
refused. A refusal reaches the guest as an `io` error that names no path.

**HTTP.** A response to a gadget request is capped at 16 MiB. The guest's
`max_body_size` can lower the cap and never raises it.

**Asset paths.** An icon path with a `..` segment is dropped with a warning.

A call that a bound stops reports which bound it hit: the time limit, the
ceiling, the memory limit or the memory its database may hold. The size
bound of a gadget's database stops no call: its error is SQLite's and names
no bound.

## Consequences

The values are not measured against real gadgets. The lateness of the epoch
ticker on a resident app is not measured.

A disable or quit that meets a stuck call cuts it, as [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)
says. A call blocked where no abort reaches it waits at most until its
ceiling: 90 seconds for a call with the 60 second limit and 150 seconds for
one with the 120 second limit.

A given-up SQL statement keeps its thread, a core, up to the 128 MiB of its
connection, and possibly the database's write lock until it ends, and the
gadget's database does not open meanwhile. A statement without a loop
ends at the latest after its 16 384 instructions. The bound on its time is
that count times the longest instruction. Most instructions over values
of 16 MiB take 2 to 15 milliseconds, 33 to 245 seconds for the whole
statement. One call of a function whose time grows with the product of
its arguments' lengths takes far longer: from about 14 minutes for `like`
to days for `trim` over such values (see below). A call of `like` costs
about three instructions: `EXPLAIN` of a `max()` over
127 calls of `like` shows 393 instructions, of 30 such `max()` 11 529. So a
statement of 16 384 instructions can hold about 5 000 calls of `like`
over a row of a stored 50 000-byte pattern and a 16 MiB value, and if it
is given up it keeps its worker thread for about 5 000 times 14 minutes,
some seven weeks, an estimate from the one call measured. Migrations
that were given up run at most the one statement they are in, since the
host looks at the deadline and the turn-off before each next statement
and then rolls back. That statement ends at the latest after its 32 768
instructions, 65 to 490 seconds over such values without `like` or
`glob` and twice the time above with them, and a start that tries the
migrations again meets it again. A statement that fires triggers runs at
most to the end of the trigger program it is in, since SQLite looks at the
interrupt each time it enters one, and each program has 16 384
instructions of its own. `count(*)`, `DROP TABLE`, FTS3's `optimize` and
the FTS commands `'optimize'`, `'rebuild'` and `'integrity-check'`, which
reach SQLite as an insert into the index table, take time in proportion to
the size of the database. At the 256 MiB bound, measured through a gadget's
connection in a debug build on an Apple Silicon Mac, `'rebuild'` took 3.1
seconds and `'integrity-check'` 0.8 seconds, `count(*)` and `DROP TABLE`
less than 0.04 seconds, and `'optimize'` and a delete of a tenth of an FTS5
index's rows failed with "database or disk is full". `quick_check` and
`integrity_check`, which a gadget may run over the whole database or one
table, take time in proportion to its size too; SQLite's code calls
`quick_check` linear and `integrity_check`, which also checks every index
against its table, O(N log N). With the database filled to the bound
(debug build, Apple M4 Pro), `quick_check(1)` and `integrity_check(1)`
over the whole database each took 0.09 seconds with rows of 1000 bytes,
0.04 seconds with rows of 64 KiB, 1.2 seconds with an FTS5 index and 5.9
to 6.3 seconds with an R*Tree index, whose check `quick_check` runs as
well; on a table of short texts with an index of them `quick_check(1)`
took 0.16 seconds and `integrity_check(1)` 3.7. SQLite looks at the
progress handler on each page of a B-tree it checks and in the loops of
the index check, and a deadline of 20 ms stopped every check at 20 to
33 ms; only on the database of 64 KiB rows did the checks end their run
of 38 ms and fail on the deadline then. `rtreecheck` over the R*Tree
index at the bound took 8.2 seconds, and the deadline of 20 ms stopped it
at 20 ms: it reads the index through statements of its own, which the
progress handler sees. Sorter spill files and
the tables SQLite builds for one statement stay on disk without a bound for
as long as that statement runs. A gadget's database otherwise takes at most
its bound for the gadget's own writes, 16 MiB more for each update whose
migrations ran, its bound again for its temporary tables, and its WAL,
which an FTS5 `'rebuild'` at the 256 MiB bound grew to 100 MB.
An FTS5 `'rebuild'` through a gadget's connection, in a release build on
an Apple M4 Pro, took 4.9 seconds over a database filled to 256 MiB, 10.2
seconds at 512 MiB and 25.5 seconds at 1 GiB; extrapolated from those
three, a database of 4 GiB takes about 100 to 160 seconds for it, which is
more than the 120 seconds of the longest call and fits the 5 minutes of its
rebuilds.
FTS5 parses a `MATCH` query in one step whose time grows with the square of
its `AND` and `OR` terms, and no deadline reaches into that step. The
memory its database may use ends it at about 200 000 terms, after about 16
seconds measured on an Apple Silicon Mac. An FTS4 phrase of 80 000 words
held SQLite about 2.6 seconds between two looks at the deadline.

The host cannot stop a given-up statement: a thread cannot be ended safely,
so the statement keeps its worker thread until SQLite returns. Open:
`01M7Z8WH0599Y3F6FBFASW40BH-run-gadget-sql-in-a-helper-process-so-a-statement-can-be-stopped-for.md`.

A gadget's `db.vacuum()` runs under the call's time limit. In a release build
on an Apple M4 Pro, a database file of 410 MB with half its rows deleted took
1.06 seconds to vacuum, one of 753 MB 2.19 seconds and one of 1 437 MB 3.65
seconds, so a file at the 4 GiB bound takes about 11 seconds, a linear
extrapolation from those three, under the 60 seconds of a `query.answer` or `ui`
call; a teardown call has 2 seconds.
`db.vacuum()` has no time of its own.

The allocator costs 6 to 7 ns per allocation and release: 14 to 16 ns
against 8 to 9 ns for SQLite's own allocator alone, measured on an Apple
Silicon Mac. Since it charges a block's heap size, it asks SQLite's
allocator for that size on each allocation. An owner can sit a few bytes
past its budget: a block is refused on the size SQLite asked for, and the
allocator's rounding is charged once the block exists. The host's own SQLite use stays far below a gadget's budget: listing a
clipboard history of 2 000 entries of 128 000 characters took SQLite 25 MiB
at most.

One call of `like` or `glob` runs in one instruction, in time that grows
with the pattern's length times the value's, and no deadline stops it. A
pattern of `%`, 49 997 characters and `b`, just under SQLite's 50 000
bytes for a pattern, took 25.5 seconds against 512 KiB of `a` and half of
that against 256 KiB (debug build, Apple M4 Pro), so against a value of
16 MiB about 14 minutes. The other such functions, each in its worst case
at 64 KiB and 128 KiB (debug build, Apple M4 Pro): `instr` of half the
value plus `b` in a value of `a` took 20 and 80 milliseconds, `replace`
of the same 19 and 82 milliseconds, `trim` of a value of `a` by a set of
`b` that ends in `a` 5.5 and 22 seconds, `unhex` of a value of `-` whose
ignore set ends in `-` 0.59 and 2.4 seconds, and `json_patch` of two
objects of 4 096 and 8 192 keys, 40 KB and 80 KB each, 0.16 and 0.69
seconds. Each took four times as long at twice the size, so over values
of 16 MiB, 128 times the larger size, about 16 000 times as long, an
extrapolation: about 22 minutes for `instr` or `replace`, 11 hours for
`unhex` and four days for `trim`. `json_pretty` repeats its indent once
per level of every line, and its result is held to the 16 MiB a value may
take; without that limit it wrote 130 MB in 45 milliseconds. A call of
any of them is given up at its deadline and the gadget turned off; the
statement keeps its worker thread, a core, until it ends, and the
gadget's database does not open again meanwhile. A statement of many such
calls keeps it for weeks or longer (above). The same holds for these
functions in the expression of a CHECK that `ALTER TABLE` adds, which
SQLite checks the existing rows against. The rest of the app goes on.
