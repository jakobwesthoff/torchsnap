---
title: "Let a job own its live state"
kind: refactor
component: gadget-sdk
status: needs-discussion
impact: low
horizon: someday
origin: review
tags: [cleanup, simplification, api-design]
---
# Let a job own its live state

One reviewer of the cleanup review of 2026-12-26 found that the only job we have keeps its working state in global variables, because the SDK's `Job` trait gives it no other place. Read in the code; the target shape is a sketch and was not tried. Changes only the Rust SDK and the dictionary gadget. No WIT change.

## Changes a decision

ADR 0060 (Offer chunked, resumable jobs in the gadget SDK on top of tasks) makes `step` and `clean_up` "two plain functions" over a checkpoint.

- **What it wanted.** All state a job needs after a restart goes into the checkpoint. A function without `self` cannot hide any. The ADR also keeps the shape for jobs that the host might run later.
- **What it costs today.** The dictionary's import has state that cannot be in a checkpoint: an open file, a decoder, a downloaded archive. It lives in three `thread_local!` cells in `gadgets/app-torchsnap-dictionary/src/import/import_job.rs` (`LIVE`, `DOWNLOADED`, `PICKED`). `prepare` and `clean_up` have to clear `LIVE`, the step compares generations so that it does not read an old text, and the tests need `forget_live`.
- **Why it might change.** Its one real user needs globals to live with it.
- **What would be lost.** A step could then use a field that is gone after a restart, and no compiler says so.
- **What the amending ADR would say.** A job is a value that the driver owns. It may hold what cannot be stored. After a restart the driver gets a new value, and the checkpoint must be enough for `clean_up`.

## Sketch

```rust
fn step(&mut self, checkpoint: &mut Self::Checkpoint, tx: .., budget: &Budget) -> ..;

jobs::start(ImportJob::new(source), checkpoint, options());
jobs::resume(ImportJob::without_source(), Resume::retry_once(), options());
```

The driver drops the job when it ends or is replaced, so `LIVE` and its checks go.

One handover remains. The download and the file panel are tasks, and a task's message must be serializable, so it cannot carry the archive or the `FileReader`. The gadget needs one slot, such as an `Rc<RefCell<Option<Source>>>`, that a task fills and `start` empties.

## To decide

- **Change the trait.** About 50 lines go and 30 come, by the reviewer's estimate. Also touched: `jobs/driver.rs`, 1,400 lines of tests, the fixture `job-gadget`, the example in torchsnap-docs `development/interfaces/exports.mdx`, the ADR.
- **Leave it until a second job exists.** The globals are in one file and explained there.

Recommendation: leave it for now, and look again when a second job is written or before version 1.0, whichever comes first. The gain is small for one user, and a second would show whether the shape is right. If the SQL change that removes `Tx` is accepted, it touches the same trait, and then doing both at once is cheap enough to say yes.

## Watch out

- A start that replaces a running job first runs `clean_up` for the old checkpoint, on the new job value (`begin_fresh` in `driver.rs`). `clean_up` clears the live state today. With `self` it must not drop the source that the new run is about to read.
- `removal_task` in `import/tasks.rs` is a second loop of chunks and sleeps, written by hand. It could become the second job, and it would be a good test of the shape.

Effort: medium.

## Relations

- Relates to: [Let SQL transactions lend the `SqlHandle` and return `Row` from every query](01MAT292G5SQQPWD7D1VSV1NEP-let-sql-transactions-lend-the-sqlhandle-and-return-row-from-every-query.md), changes the same trait
- Relates to: [Let the host run a gadget's long work as jobs with progress, cancel and resume in Settings](01M984RPGPM0NN47H6SWPKHFAW-let-the-host-run-a-gadgets-long-work-as-jobs-with-progress-cancel-and.md), which counts on the trait keeping its shape

## Revisit when

A second gadget wants a job, version 1.0 comes near, or the change that removes `Tx` is accepted, whichever is first.
