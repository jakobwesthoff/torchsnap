// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The task that runs a job: a chunk, a pause, a chunk.
//!
//! A chunk is one synchronous function call between two awaits, so no
//! transaction is open while the task waits, and dropping the task at its
//! await (a replacement, a closed session, a stopped gadget) loses nothing
//! that was committed.

use std::cell::RefCell;
use std::collections::HashMap;

use serde::de::DeserializeOwned;
use torchsnap_gadget_ui::Cmd;

use super::store::{self, Stored};
use super::{
    Budget, EndReason, Job, JobError, JobOptions, JobOutcome, JobStatus, Phase, Progress, Resume,
    Step, Tx,
};
use crate::sql_storage::{self, SqlHandle};
use crate::time;

/// Tells a view to look at the job's status again.
pub(super) type Notifier = Box<dyn Fn() + Send>;

/// How a chunk is paced.
struct Pacing {
    slice: std::time::Duration,
    pause: std::time::Duration,
}

// =========================================================
// The run: what the driver knows between two chunks
// =========================================================

/// What the chunks do.
enum Work {
    Stepping,
    CleaningUp(EndReason),
}

/// A job's state in memory. What is committed is also in its row, so a
/// run that is dropped can be rebuilt from the row.
pub(super) struct Run<J: Job> {
    checkpoint: J::Checkpoint,
    /// The JSON of the last checkpoint that was committed. A failed chunk
    /// leaves `checkpoint` half changed, so the clean-up starts from this.
    committed: String,
    work: Work,
    progress: Progress,
    started_at_ms: i64,
    /// What the next save writes as the attempts: the count a resume
    /// raised, until a chunk commits and starts the count again.
    attempts: u32,
    /// The run that waits for the clean-up of the one it replaces.
    replacement: Option<(J::Checkpoint, String)>,
    /// Whether the status table exists as far as this run knows. A chunk
    /// that rolls back takes the table with it.
    table_ready: bool,
}

impl<J: Job> Run<J> {
    /// A run that has not written anything yet.
    fn fresh(checkpoint: J::Checkpoint, committed: String) -> Self {
        Self {
            checkpoint,
            committed,
            work: Work::Stepping,
            progress: Progress::default(),
            started_at_ms: time::now_unix_ms(),
            attempts: 0,
            replacement: None,
            table_ready: false,
        }
    }

    fn status(&self, phase: Phase) -> JobStatus {
        JobStatus {
            phase,
            progress: self.progress.clone(),
            attempts: self.attempts,
            started_at_ms: self.started_at_ms,
            updated_at_ms: time::now_unix_ms(),
        }
    }
}

/// How a driver begins.
pub(super) enum Launch<J: Job> {
    /// From a checkpoint the author made. What an earlier run left in the
    /// table is cleaned up first.
    Fresh(J::Checkpoint),
    /// From the row an interrupted run left.
    Resumed(Run<J>),
}

fn encode<J: Job>(checkpoint: &J::Checkpoint) -> Result<String, JobError> {
    Ok(serde_json::to_string(checkpoint)?)
}

fn decode<T: DeserializeOwned>(json: &str) -> Result<T, JobError> {
    Ok(serde_json::from_str(json)?)
}

// =========================================================
// Starting the task
// =========================================================

pub(super) fn launch<J: Job, M: 'static>(launch: Launch<J>, options: JobOptions<M>) -> Cmd<M> {
    let JobOptions {
        slice,
        pause,
        notifiers,
        on_end,
    } = options;
    let pacing = Pacing { slice, pause };
    match on_end {
        Some(message) => Cmd::task(J::KEY, async move {
            message(drive::<J>(launch, pacing, notifiers).await)
        }),
        None => Cmd::run(J::KEY, async move {
            match drive::<J>(launch, pacing, notifiers).await {
                JobOutcome::Ended(EndReason::Failed(text)) => Err(text),
                JobOutcome::Done | JobOutcome::Ended(_) => Ok(()),
            }
        }),
    }
}

// =========================================================
// Cancel: a flag the driver reads before each chunk
// =========================================================

/// The drivers that run in this component, by job key. A component has one
/// thread, so the registry needs no lock.
#[derive(Default)]
struct Registry {
    next_id: u64,
    running: HashMap<&'static str, Running>,
}

struct Running {
    id: u64,
    cancel_requested: bool,
}

thread_local! {
    static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default());
}

/// The entry of one driver in the registry. A driver that is dropped (a
/// replaced task, a stopped gadget) takes its entry with it, unless the
/// driver that replaced it registered the key again meanwhile.
struct Registration {
    key: &'static str,
    id: u64,
}

impl Registration {
    fn new(key: &'static str) -> Self {
        let id = REGISTRY.with(|registry| {
            let mut registry = registry.borrow_mut();
            registry.next_id += 1;
            let id = registry.next_id;
            registry.running.insert(
                key,
                Running {
                    id,
                    cancel_requested: false,
                },
            );
            id
        });
        Self { key, id }
    }

    /// Whether a cancel was asked for since the last call. A flag is read
    /// once.
    fn take_cancel(&self) -> bool {
        REGISTRY.with(|registry| {
            registry
                .borrow_mut()
                .running
                .get_mut(self.key)
                .filter(|running| running.id == self.id)
                .is_some_and(|running| std::mem::take(&mut running.cancel_requested))
        })
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        // The registry is gone when the thread ends and drops the tasks.
        let _ = REGISTRY.try_with(|registry| {
            let mut registry = registry.borrow_mut();
            if registry
                .running
                .get(self.key)
                .is_some_and(|running| running.id == self.id)
            {
                registry.running.remove(self.key);
            }
        });
    }
}

pub(super) fn cancel_command<J: Job, M>() -> Cmd<M> {
    // The flag is set when the task runs, which is when the gadget's call
    // that returned the command ends. The command is a value until then.
    Cmd::run(format!("{}/cancel", J::KEY), async {
        REGISTRY.with(|registry| {
            if let Some(running) = registry.borrow_mut().running.get_mut(J::KEY) {
                running.cancel_requested = true;
            }
        });
        Ok(())
    })
}

// =========================================================
// The loop
// =========================================================

async fn drive<J: Job>(launch: Launch<J>, pacing: Pacing, notifiers: Vec<Notifier>) -> JobOutcome {
    let registration = Registration::new(J::KEY);
    let mut driver = Driver::<J> {
        launch: Some(launch),
        run: None,
    };
    loop {
        if registration.take_cancel() {
            driver.cancel();
        }
        let chunk = driver.chunk(&pacing);
        for notify in &notifiers {
            notify();
        }
        if let Chunk::Finished(outcome) = chunk {
            return outcome;
        }
        // The only await: no transaction is open here.
        if let Err(error) = time::sleep(pacing.pause).await {
            return JobOutcome::Ended(EndReason::Failed(format!(
                "the job could not wait between two chunks: {error:?}"
            )));
        }
    }
}

enum Chunk {
    Continue,
    Finished(JobOutcome),
}

struct Driver<J: Job> {
    /// What the first chunk turns into a run.
    launch: Option<Launch<J>>,
    run: Option<Run<J>>,
}

impl<J: Job> Driver<J> {
    /// Turn a running job into its clean-up. A job that is being cleaned up
    /// already is not asked again.
    fn cancel(&mut self) {
        if let Some(run) = &mut self.run
            && matches!(run.work, Work::Stepping)
        {
            run.work = Work::CleaningUp(EndReason::Cancelled);
        }
    }

    /// One chunk. A failure of the database itself, which no clean-up could
    /// work around, ends the job at once.
    fn chunk(&mut self, pacing: &Pacing) -> Chunk {
        match self.try_chunk(pacing) {
            Ok(chunk) => chunk,
            Err(error) => Chunk::Finished(JobOutcome::Ended(EndReason::Failed(error.to_string()))),
        }
    }

    fn try_chunk(&mut self, pacing: &Pacing) -> Result<Chunk, JobError> {
        let db = sql_storage::connection();
        let tx = Tx::begin(&db)?;
        if let Some(launch) = self.launch.take() {
            self.run = Some(match launch {
                Launch::Fresh(checkpoint) => begin_fresh::<J>(&tx, checkpoint)?,
                Launch::Resumed(run) => run,
            });
        }
        let run = self.run.as_mut().expect("the first chunk made the run");
        if !run.table_ready {
            store::ensure_table(&|sql, params| tx.execute(sql, params))?;
        }

        let budget = Budget::new(pacing.slice);
        let outcome = match &run.work {
            Work::Stepping => J::step(&mut run.checkpoint, &tx, &budget),
            Work::CleaningUp(reason) => J::clean_up(&mut run.checkpoint, &tx, &budget, reason),
        };
        let step = match outcome {
            Ok(step) => step,
            Err(error) => {
                // The host rolls the chunk back when the transaction drops,
                // and the failure's own writes need a transaction of their own.
                drop(tx);
                return Ok(fail(run, &db, error));
            }
        };
        match commit::<J>(run, tx, step) {
            Ok(chunk) => Ok(chunk),
            Err(error) => Ok(fail(run, &db, error)),
        }
    }
}

/// The run of a start. What an earlier run of the job left in the table is
/// cleaned up first, with the reason it was replaced.
fn begin_fresh<J: Job>(tx: &Tx<'_>, checkpoint: J::Checkpoint) -> Result<Run<J>, JobError> {
    store::ensure_table(&|sql, params| tx.execute(sql, params))?;
    let json = encode::<J>(&checkpoint)?;
    let Some(left) = store::load(&|sql, params| tx.query(sql, params), J::KEY)? else {
        return Ok(Run::fresh(checkpoint, json));
    };
    let reason = match left.status.phase {
        Phase::Running => EndReason::Cancelled,
        Phase::CleaningUp(reason) => reason,
        Phase::Done | Phase::Ended(_) => return Ok(Run::fresh(checkpoint, json)),
    };
    // A checkpoint that no longer decodes cannot be cleaned up, and the new
    // run has to start anyway.
    let Ok(old) = decode::<J::Checkpoint>(&left.checkpoint) else {
        crate::warn!(
            "The checkpoint the job {} left no longer decodes, so it is not cleaned up",
            J::KEY
        );
        return Ok(Run::fresh(checkpoint, json));
    };
    Ok(Run {
        checkpoint: old,
        committed: left.checkpoint,
        work: Work::CleaningUp(reason),
        progress: left.status.progress,
        started_at_ms: left.status.started_at_ms,
        attempts: 0,
        replacement: Some((checkpoint, json)),
        table_ready: true,
    })
}

// =========================================================
// Ending a chunk
// =========================================================

/// Write the checkpoint and the status into the chunk's transaction and
/// commit it. An error leaves the transaction dropped, so the host rolls
/// the chunk back.
fn commit<J: Job>(run: &mut Run<J>, tx: Tx<'_>, step: Step) -> Result<Chunk, JobError> {
    let execute = |sql: &str, params: &[_]| tx.execute(sql, params);
    match (step, &run.work) {
        (Step::More(progress), work) => {
            let json = encode::<J>(&run.checkpoint)?;
            let phase = match work {
                Work::Stepping => Phase::Running,
                Work::CleaningUp(reason) => Phase::CleaningUp(reason.clone()),
            };
            run.progress = progress;
            run.attempts = 0;
            store::save(
                &execute,
                J::KEY,
                &Stored {
                    checkpoint: json.clone(),
                    status: run.status(phase),
                },
            )?;
            tx.commit()?;
            run.committed = json;
            run.table_ready = true;
            Ok(Chunk::Continue)
        }
        (Step::Done, Work::Stepping) => {
            let json = encode::<J>(&run.checkpoint)?;
            // A finished job has done all of its work.
            run.progress.done = run.progress.total.unwrap_or(run.progress.done);
            run.attempts = 0;
            store::save(
                &execute,
                J::KEY,
                &Stored {
                    checkpoint: json,
                    status: run.status(Phase::Done),
                },
            )?;
            tx.commit()?;
            run.table_ready = true;
            Ok(Chunk::Finished(JobOutcome::Done))
        }
        (Step::Done, Work::CleaningUp(reason)) => {
            let reason = reason.clone();
            match run.replacement.take() {
                Some((checkpoint, json)) => {
                    // The replaced run is gone: the row now belongs to the
                    // run that replaces it.
                    let mut next = Run::<J>::fresh(checkpoint, json.clone());
                    store::save(
                        &execute,
                        J::KEY,
                        &Stored {
                            checkpoint: json,
                            status: next.status(Phase::Running),
                        },
                    )?;
                    tx.commit()?;
                    next.table_ready = true;
                    *run = next;
                    Ok(Chunk::Continue)
                }
                None => {
                    let json = encode::<J>(&run.checkpoint)?;
                    run.attempts = 0;
                    store::save(
                        &execute,
                        J::KEY,
                        &Stored {
                            checkpoint: json,
                            status: run.status(Phase::Ended(reason.clone())),
                        },
                    )?;
                    tx.commit()?;
                    run.table_ready = true;
                    Ok(Chunk::Finished(JobOutcome::Ended(reason)))
                }
            }
        }
    }
}

/// A chunk failed and was rolled back. A failed step turns the job into
/// its clean-up, which starts from the last committed checkpoint. A failed
/// clean-up ends the job: another try would fail the same way.
fn fail<J: Job>(run: &mut Run<J>, db: &SqlHandle, error: JobError) -> Chunk {
    match &run.work {
        Work::Stepping => match decode::<J::Checkpoint>(&run.committed) {
            Ok(checkpoint) => {
                run.checkpoint = checkpoint;
                run.work = Work::CleaningUp(EndReason::Failed(error.to_string()));
                run.replacement = None;
                Chunk::Continue
            }
            Err(decode_error) => {
                let reason = EndReason::Failed(format!(
                    "{error} (the checkpoint cannot be read back for the clean-up: {decode_error})"
                ));
                end_without_clean_up(run, db, &reason);
                Chunk::Finished(JobOutcome::Ended(reason))
            }
        },
        Work::CleaningUp(cause) => {
            let reason = EndReason::Failed(match cause {
                EndReason::Failed(text) => format!("{text} (the clean-up failed too: {error})"),
                EndReason::Cancelled => format!("the clean-up after the cancel failed: {error}"),
                EndReason::Interrupted { .. } => {
                    format!("the clean-up after the interruption failed: {error}")
                }
            });
            end_without_clean_up(run, db, &reason);
            Chunk::Finished(JobOutcome::Ended(reason))
        }
    }
}

/// Record that the job ended for `reason`, in a transaction of its own.
/// The row keeps the last committed checkpoint. A database that cannot take
/// this write has the job's last status, and the job's own outcome still
/// reaches the gadget.
fn end_without_clean_up<J: Job>(run: &mut Run<J>, db: &SqlHandle, reason: &EndReason) {
    let written = Tx::begin(db).map_err(JobError::from).and_then(|tx| {
        store::ensure_table(&|sql, params| tx.execute(sql, params))?;
        store::save(
            &|sql, params| tx.execute(sql, params),
            J::KEY,
            &Stored {
                checkpoint: run.committed.clone(),
                status: run.status(Phase::Ended(reason.clone())),
            },
        )?;
        tx.commit().map_err(JobError::from)
    });
    if let Err(error) = written {
        crate::warn!("Could not record the end of the job {}: {error}", J::KEY);
    }
}

// =========================================================
// Resume
// =========================================================

/// Read what an interrupted job left and decide, by `policy`, whether it
/// goes on. The count of interruptions is written before the first chunk
/// runs, so a chunk that takes the instance down is counted.
pub(super) fn prepare_resume<J: Job>(policy: Resume) -> Result<Option<Run<J>>, JobError> {
    let db = sql_storage::connection();
    let tx = Tx::begin(&db)?;
    let Some(stored) = store::load(&|sql, params| tx.query(sql, params), J::KEY)? else {
        return Ok(None);
    };
    let (work, interrupted_while_cleaning) = match &stored.status.phase {
        Phase::Running => (Work::Stepping, false),
        Phase::CleaningUp(reason) => (Work::CleaningUp(reason.clone()), true),
        Phase::Done | Phase::Ended(_) => return Ok(None),
    };
    let attempts = stored.status.attempts.saturating_add(1);
    let given_up = attempts > policy.max_retries();

    let mut status = stored.status;
    status.attempts = attempts;
    let execute = |sql: &str, params: &[_]| tx.execute(sql, params);

    // A row that was cleaning when the gadget stopped, and whose clean-up
    // was interrupted too often, ends as it was heading to, without another try.
    if given_up && interrupted_while_cleaning {
        let Work::CleaningUp(reason) = work else {
            unreachable!("a cleaning row has a clean-up")
        };
        status.phase = Phase::Ended(reason);
        status.updated_at_ms = time::now_unix_ms();
        store::save(
            &execute,
            J::KEY,
            &Stored {
                checkpoint: stored.checkpoint,
                status,
            },
        )?;
        tx.commit()?;
        return Ok(None);
    }

    let work = if given_up {
        Work::CleaningUp(EndReason::Interrupted { attempts })
    } else {
        work
    };
    let checkpoint = match decode::<J::Checkpoint>(&stored.checkpoint) {
        Ok(checkpoint) => checkpoint,
        Err(error) => {
            // An old shape of the checkpoint cannot be resumed or cleaned
            // up. The row says so, and a view can offer a new start.
            status.phase = Phase::Ended(EndReason::Failed(format!(
                "the checkpoint of the interrupted job no longer reads: {error}"
            )));
            status.updated_at_ms = time::now_unix_ms();
            store::save(
                &execute,
                J::KEY,
                &Stored {
                    checkpoint: stored.checkpoint,
                    status,
                },
            )?;
            tx.commit()?;
            return Ok(None);
        }
    };
    status.phase = match &work {
        Work::Stepping => Phase::Running,
        Work::CleaningUp(reason) => Phase::CleaningUp(reason.clone()),
    };
    status.updated_at_ms = time::now_unix_ms();
    store::save(
        &execute,
        J::KEY,
        &Stored {
            checkpoint: stored.checkpoint.clone(),
            status: status.clone(),
        },
    )?;
    tx.commit()?;
    Ok(Some(Run {
        checkpoint,
        committed: stored.checkpoint,
        work,
        progress: status.progress,
        started_at_ms: status.started_at_ms,
        attempts,
        replacement: None,
        table_ready: true,
    }))
}
