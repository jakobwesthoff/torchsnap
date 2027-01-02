# 143. Offer chunked, resumable jobs in the gadget SDK on top of tasks

Date: 2026-12-07

## Status

Accepted

## Context

Some work of a gadget takes much longer than a call into the gadget should.
The dictionary gadget, for example, fills its database from a file with
about 200,000 entries. Calls into a gadget run one at a time (ADR 107). If
the import ran in a single call, every key the user presses in the gadget's
view would wait until it is over.

So such work has to run as a task (ADR 108) that does a small piece, sleeps
and goes on. That alone is not enough. The user may cancel the work, or quit
Torchsnap in the middle of it. The gadget then needs to know how far it got,
and it has to undo or continue what it began. Each gadget with long work
would have to write all of that itself.

## Decision

**The gadget SDK has a module for long work, `jobs`.** A job is work that is
done in chunks. The author writes two functions: `step` does the next chunk,
and `clean_up` undoes what the job has done so far. The SDK calls them,
sleeps in between and keeps the job's state.

The module is built only on what every gadget can use anyway: tasks, sleep
and the gadget's database. So neither the gadget API nor the host, the part
of Torchsnap that runs the gadgets, needs to know about jobs.

**Each chunk runs in one database transaction, together with the
checkpoint.** The checkpoint is a value in which the author keeps how far
the job got, such as the next line of the file. The SDK stores it in the
same transaction as the rows of the chunk. So the two always agree, no
matter when the gadget stops.

**`step` and `clean_up` are not async.** An async function could wait in the
middle of a transaction. Everything else that the gadget writes meanwhile
would then belong to it and be lost with it (ADR 141). The functions also
can't commit the transaction themselves, as the SDK has to add the
checkpoint first.

**A chunk gets 100 ms, and the job then sleeps for 50 ms.** In the pause the
host makes the calls that have queued up. Both times can be changed for a
job. The SDK can't interrupt a running chunk. So `step` asks after each
small unit of work whether its time is used up.

**A cancelled or failed job is cleaned up.** A chunk that fails is rolled
back. The clean-up then starts from the last stored checkpoint and runs in
chunks as well. Starting a job again first cleans up what an unfinished run
of it has left.

A job can also end without a finished clean-up, for example when the
clean-up itself fails. What is left then stays, also when the job is started
again. Another example is a database that can't begin the transaction of a
chunk. The job then ends at once.

**An interrupted job continues when the gadget starts again.** For that the
gadget calls `jobs::resume` in its start function. The chunk that runs may
be the very thing that crashes the gadget. So the SDK counts how often the
gadget stopped at the same checkpoint. When that happens more often than the
author allows, it cleans the job up instead of trying again.

## Consequences

- A call that arrives during a job waits for the running chunk at most. A
  single unit of work that takes long still holds up the gadget, so the
  author has to keep each unit small.
- A job takes longer than the same work without pauses, as it sleeps after
  every chunk.
- A job runs only while its gadget does. Work that has to go on while the
  gadget is turned off would need support in the host, which does not exist.
- A job started from a view ends when the view closes. The author starts it
  from the gadget itself.
- A gadget with jobs needs a database of its own. The SDK keeps the state in
  the table `_torchsnap_jobs` there, and names that start with `_torchsnap_`
  belong to the SDK. The row of a job stays after its end, so that a view
  can show how it went.
- When an update changes the type of the checkpoint so that a stored one
  can't be read any more, an interrupted job ends as failed. It is not
  cleaned up either.
