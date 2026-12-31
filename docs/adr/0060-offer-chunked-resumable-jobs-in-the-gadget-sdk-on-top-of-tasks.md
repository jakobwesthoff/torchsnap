# 60. Offer chunked, resumable jobs in the gadget SDK on top of tasks

Date: 2026-12-07

## Status

Accepted

Builds on [44. Run a gadget's calls on a lane and its async work in tasks](0044-run-a-gadget-s-calls-on-a-lane-and-its-async-work-in-tasks.md)

Builds on [45. Bound what a gadget guest may use](0045-bound-what-a-gadget-guest-may-use.md)

Builds on [59. Give gadgets batch statements, transactions and file readers](0059-give-gadgets-batch-statements-transactions-and-file-readers.md)

Amended by [92. Lend the SqlHandle from a SQL transaction and give a job's step the Transaction](0092-lend-the-sqlhandle-from-a-sql-transaction-and-give-a-job-s-step-the-transaction.md): `Tx` is gone, and a job's steps get the `Transaction`, which they cannot commit.

## Context

A gadget's calls run one at a time on its lane, each under a time limit
(ADR 44, ADR 45). Work that takes longer than a call, such as filling a
database from a large file, runs as a task that does a chunk, sleeps and
goes on, so that the calls queued meanwhile are answered. Every gadget that
does this had to write the same pieces by hand: a time budget for the chunk,
a transaction that is closed before the task awaits, a checkpoint that is
committed with the chunk's rows, a way to stop that undoes what was written,
and a way to continue after the gadget was turned off. The dictionary
gadget's importer (205,088 entries, about 2.6 million rows) is the first
gadget that needs all of them.

ADR 59 gave gadgets a `Transaction` that the host rolls back when it is
dropped, and `execute_batch`. The gadget API itself needs no change for a
job: tasks, `time::sleep`, `sql_storage` and `notify` exist.

## Decision

The SDK gets a `jobs` module, built on `Cmd::task`. It adds no WIT, no
manifest key and no host code, so a gadget that uses it loads on a host of
the same API version.

**The job.** A `Job` type has a key (`KEY`), a serde `Checkpoint` and two
plain functions, `step` and `clean_up`. Each gets the checkpoint, a `Tx` and
a `Budget`, and returns `Step::More(Progress)`, `Step::Done` or a `JobError`.
The functions are not `async`, so a transaction cannot be open at an await.
`Tx` wraps the transaction of ADR 59, begun `immediate`, and offers
`execute`, `execute_batch` and `query`. It has no commit: the driver commits.

**The driver.** `jobs::start` returns a `Cmd::task` under the job's key. Each
chunk begins a transaction, runs `step` (or `clean_up`), writes the
checkpoint and the status in the same transaction, commits, notifies the
views the author named and sleeps for the pause. The defaults are a slice
of 100 ms and a pause of 50 ms, both options. The first chunk runs in the
call that starts the job.

**The budget.** `Budget` measures the slice on a monotonic clock,
`time::Instant`, which is the platform clock in a gadget and a fake clock
under the `testing` feature. A step checks `Budget::spent()` between units of
work. The driver does not interrupt a unit, so a step ends one unit after
its slice.

**Failure.** A step that returns an error, or a chunk whose commit fails,
rolls back as a whole. The job then runs `clean_up` in chunks of their own,
from the checkpoint of the last committed chunk, and ends as
`EndReason::Failed`. A clean-up that fails ends the job without another
try, with both reasons in the text. A database that cannot be opened ends
the job as failed.

**Cancel.** `jobs::cancel` sets a flag that the driver reads before its next
chunk. The job then runs `clean_up` to its end with `EndReason::Cancelled`.
`jobs::start` first cleans up what an earlier run of the same key left in
the status table, so a start also replaces a running job.

**Resume.** `jobs::resume`, called in the gadget's `start`, continues a job
whose row says it was running or cleaning up, from its last committed
checkpoint. The attempts counter in the row is raised before the first
chunk runs, and each committed chunk sets it to 0. `Resume::retries(n)` is
the number of interruptions at the same checkpoint the job survives
(`retry_once` is 1). The next interruption cleans a running job up as
`EndReason::Interrupted { attempts }`, and ends a job whose clean-up was
interrupted that often with its reason and no further try. A checkpoint
that no longer decodes ends the job as failed.

**The status table.** The first chunk's transaction creates
`_torchsnap_jobs` with `CREATE TABLE IF NOT EXISTS`: one row for each key
with the checkpoint as JSON, the phase (`running`, `cleaning`, `done`,
`ended`), the end reason, the progress, the attempts and two times. The
prefix `_torchsnap_` belongs to the SDK. The host's SQL policy allows both
the name and the statement inside a transaction of a gadget. A gadget that
starts jobs needs `[storage.sql]`.

**Views.** `jobs::status` reads the row. `jobs::progress_card` builds a
column from the kit's `progress` (with a fraction when the total is
known), a line of text and, for a failed or interrupted job, a Retry button
that sends the author's message. `JobOptions::notify_view` names the views
to `notify` after each chunk, and `JobOptions::on_end` the message the
gadget gets when the job has ended.

**Tests.** The `testing` feature has `Fakes::clock_step` and
`Fakes::advance_clock` for the monotonic clock, which `elapse` also moves,
and `testing::run_job` to run a job chunk by chunk. `testing::restart`
stops the gadget between two chunks.

## Consequences

- A gadget gets long work with a checkpoint, cancel and resume by
  implementing two functions. The dictionary gadget's importer moves onto
  it.
- Each chunk is a poll of one task inside one call on the lane, so a call
  made during a job waits for at most the chunk that runs. The pause is where
  the queued calls get in. A runtime test with a fixture gadget on the real
  host checks that a lane call during a job waits for no longer than a
  slice, the pause and a margin.
- Throughput is bounded by the slice and the pause: a job spends the pause
  of each chunk asleep. Whether a shorter pause pays is for a measurement
  with the dictionary.
- A job runs only inside the gadget. A host that turns the gadget off ends
  the job at its next await, and the next start continues it. A job that
  must go on while the gadget is off needs host jobs, which this decision
  does not provide. The `Job` trait keeps the shape such a host feature
  would use.
- A step that overshoots its slice keeps the lane for that long. The
  author keeps each unit of work small.
- The table `_torchsnap_jobs` is part of the gadget's database, counts
  against its size bound and is not removed when a job ends, so a view can
  show the last outcome.
