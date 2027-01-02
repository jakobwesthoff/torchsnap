// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The import of a word list as a job of the SDK (`jobs::Job`).
//!
//! The driver of the SDK runs a chunk, pauses so a keystroke is answered,
//! and runs the next chunk. A chunk is [`ImportJob::step`], a plain
//! function over the transaction of the chunk. The driver commits the
//! checkpoint in the same transaction as the rows, so after a stop of the
//! gadget the rows and the checkpoint agree.
//!
//! # Phases
//!
//! 1. Prepare: reads the active generation, removes leftovers above it and
//!    finds the next entry id.
//! 2. Import: reads lines, turns them into rows and writes them in
//!    batches. Each batch is a unit of work, so a step ends near its slice.
//!    When the text is used up, the acceptance rule decides whether it is a
//!    whole word list.
//! 3. Switch: one chunk that makes the new generation the active one.
//! 4. Finish: removes the old generation.
//!
//! A step that fails, or a cancel, runs [`ImportJob::clean_up`]. Before the
//! switch it removes the rows above the active generation and records why;
//! the old data stays live throughout. From the switch on the new data is
//! live, so it removes the old generation below it and records nothing.
//!
//! # The text
//!
//! A checkpoint cannot hold an open file or a decoder, so the text of the
//! running import lives in memory, outside the checkpoint. A download is only
//! in memory, and the reader of a picked file closes with the instance, so
//! after a stop of the gadget the text is gone. A job that was cut during
//! its import ends with a reason that asks for a new download or a new
//! import of the file, and the old data stays.

use std::cell::RefCell;
use std::io::Read;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::filesystem::FileReader;
use torchsnap_gadget_sdk::jobs::{Budget, EndReason, Job, JobError, JobOptions, Progress, Step};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::{SqlHandle, Transaction};

use crate::Msg;
use crate::import::status::{ImportSource, headwords_line, record_failure};
use crate::import::{
    BATCH_TERM_ROWS, ImportError, Leftovers, META_ACTIVE_GEN, META_ENTRIES, META_FAILURE,
    META_FILE_NAME, META_FILE_SIZE, META_HEADWORDS, META_IMPORTED_AT, META_LICENSE, META_VERSION,
    Parsing, Pending, SourceInfo, Statements, clean_up,
};
use crate::input::file_source::FileSource;
use crate::input::parser::LineSplitter;
use crate::input::source::{self, is_too_large};
use crate::sql::{SqlError, SqlValue, meta_get};
use crate::ui::settings_view::{StatusMsg, StatusView};
use crate::ui::view::{DictView, ViewMsg};

/// How many bytes one read of the text brings in.
const READ_CHUNK: usize = 64 * 1024;

pub struct ImportJob;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Prepare,
    Import,
    Switch,
    Finish,
}

/// What the import needs to go on after a stop of the gadget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub source: ImportSource,
    pub info: SourceInfo,
    pub phase: Phase,
    /// The active generation when the import began, 0 for none.
    pub active: i64,
    /// The generation the import writes.
    pub generation: i64,
    pub parsing: Parsing,
}

impl Checkpoint {
    pub fn new(source: ImportSource, info: SourceInfo) -> Self {
        Self {
            source,
            info,
            phase: Phase::Prepare,
            active: 0,
            generation: 0,
            parsing: Parsing::default(),
        }
    }
}

/// How a job runs and whom it tells: the views that show it, and the gadget
/// when it ended.
pub fn options() -> JobOptions<Msg> {
    JobOptions::new()
        .notify_view::<DictView>(|| ViewMsg::StatusChanged)
        .notify_view::<StatusView>(|| StatusMsg::StatusChanged)
        .on_end(Msg::ImportEnded)
}

// =========================================================
// The text of the running import
// =========================================================

/// The text the import reads, and how it is going. It is not part of the
/// checkpoint: a file and a decoder cannot be stored.
struct Live {
    generation: i64,
    text: Box<dyn Read>,
    splitter: LineSplitter,
    used_up: bool,
    started: Instant,
    steps: u64,
    longest_step: Duration,
}

thread_local! {
    static LIVE: RefCell<Option<Live>> = const { RefCell::new(None) };
    static DOWNLOADED: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
    static PICKED: RefCell<Option<FileReader>> = const { RefCell::new(None) };
}

/// What the end of the gadget's instance does to the text in memory: it
/// is gone. A test calls it where the host would stop the instance.
#[cfg(test)]
pub fn forget_live() {
    LIVE.with_borrow_mut(|live| *live = None);
    DOWNLOADED.with_borrow_mut(|bytes| *bytes = None);
    PICKED.with_borrow_mut(|reader| *reader = None);
}

/// Hands the downloaded archive to the import that follows. It stays in
/// memory only.
pub fn keep_download(bytes: Vec<u8>) {
    DOWNLOADED.with_borrow_mut(|slot| *slot = Some(bytes));
}

/// Hands the reader of the picked file to the import that follows. It stays
/// in memory only, and a newer pick replaces it.
pub fn keep_picked(reader: FileReader) {
    PICKED.with_borrow_mut(|slot| *slot = Some(reader));
}

/// Opens the text of the checkpoint's source.
fn open_text(checkpoint: &Checkpoint) -> Result<Box<dyn Read>, ImportError> {
    match checkpoint.source {
        ImportSource::File => {
            let reader = PICKED.with_borrow_mut(Option::take).ok_or_else(|| {
                ImportError::SourceGone(
                    "The import was interrupted. Import the file again.".to_owned(),
                )
            })?;
            source::open_reader(FileSource::new(reader)).map_err(|error| {
                ImportError::Read(format!("the chosen file cannot be read: {error}"))
            })
        }
        ImportSource::Download => DOWNLOADED
            .with_borrow_mut(Option::take)
            .map(source::open)
            .ok_or_else(|| {
                ImportError::Read(
                    "the downloaded word list is gone, since the gadget stopped meanwhile. \
                     Download it again"
                        .to_owned(),
                )
            }),
    }
}

impl Live {
    fn open(checkpoint: &Checkpoint) -> Result<Self, ImportError> {
        Ok(Self {
            generation: checkpoint.generation,
            text: open_text(checkpoint)?,
            splitter: LineSplitter::new(),
            used_up: false,
            started: Instant::now(),
            steps: 0,
            longest_step: Duration::ZERO,
        })
    }

    /// The next line of the text, reading more bytes when the buffered ones
    /// hold no complete line.
    fn next_line(&mut self) -> Result<Option<Result<String, ()>>, ImportError> {
        loop {
            if let Some(line) = self.splitter.next_line() {
                return Ok(Some(line.map_err(|_| ())));
            }
            if self.used_up {
                return Ok(self.splitter.finish().map(|line| line.map_err(|_| ())));
            }
            let mut buffer = vec![0_u8; READ_CHUNK];
            let read = loop {
                match self.text.read(&mut buffer) {
                    Ok(read) => break read,
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(error) if is_too_large(&error) => {
                        return Err(ImportError::NotAWordList(
                            "the text is longer than a word list can be".to_owned(),
                        ));
                    }
                    Err(error) => return Err(ImportError::Read(error.to_string())),
                }
            };
            if read == 0 {
                self.used_up = true;
            } else {
                self.splitter.feed(&buffer[..read]);
            }
        }
    }
}

// =========================================================
// The job
// =========================================================

impl Job for ImportJob {
    const KEY: &'static str = "import";
    type Checkpoint = Checkpoint;

    fn step(
        checkpoint: &mut Checkpoint,
        tx: &Transaction<'_>,
        budget: &Budget,
    ) -> Result<Step, JobError> {
        let started = Instant::now();
        let step = match checkpoint.phase {
            Phase::Prepare => prepare(checkpoint, tx, budget),
            Phase::Import => import(checkpoint, tx, budget),
            Phase::Switch => switch(checkpoint, tx),
            Phase::Finish => finish(checkpoint, tx, budget),
        }
        .map_err(|error| JobError::new(error.to_string()))?;
        let elapsed = started.elapsed();
        LIVE.with_borrow_mut(|live| {
            if let Some(live) = live {
                live.steps += 1;
                live.longest_step = live.longest_step.max(elapsed);
            }
        });
        Ok(step)
    }

    /// Removes what the failed or stopped import leaves behind and records
    /// why it has no data.
    ///
    /// Before the switch the import left rows above the active generation.
    /// From the switch on the new data is live, so the leftovers are the
    /// old generation below it, and the import did not fail as far as the
    /// user can tell: nothing is recorded, the cause only goes to the log.
    fn clean_up(
        checkpoint: &mut Checkpoint,
        tx: &Transaction<'_>,
        budget: &Budget,
        why: &EndReason,
    ) -> Result<Step, JobError> {
        LIVE.with_borrow_mut(|live| *live = None);
        let switched = checkpoint.phase == Phase::Finish;
        let leftovers = if switched {
            Leftovers::Below(checkpoint.generation)
        } else {
            Leftovers::Above(stored_generation(tx)?)
        };
        loop {
            if clean_up(tx, leftovers)? == 0 {
                break;
            }
            if budget.spent() {
                return Ok(Step::More(Progress {
                    done: 0,
                    total: None,
                    detail: Some("Cleaning up".to_owned()),
                }));
            }
        }
        if switched {
            if let EndReason::Failed(reason) = why {
                warn!(reason = reason.to_string(); "Could not remove the old dictionary data of the import: {reason}");
            }
            return Ok(Step::Done);
        }
        match why {
            EndReason::Failed(reason) => record_failure(tx, reason)?,
            EndReason::Interrupted { .. } => {
                record_failure(tx, "The last import was interrupted")?;
            }
            // The user asked for it, or another import replaces this one.
            _ => {}
        }
        Ok(Step::Done)
    }
}

fn stored_generation(db: &SqlHandle) -> Result<i64, SqlError> {
    Ok(meta_get(db, META_ACTIVE_GEN)?
        .and_then(|text| text.parse().ok())
        .unwrap_or(0))
}

/// The progress of the lines read so far.
fn progress(checkpoint: &Checkpoint, detail: Option<String>) -> Step {
    let parsing = &checkpoint.parsing;
    let total = parsing.header.stats.map(|stats| stats.main);
    Step::More(Progress {
        done: parsing.counts.lines,
        total,
        detail: detail.or_else(|| Some(headwords_line(parsing.counts.lines, total))),
    })
}

// ---- prepare --------------------------------------------------

fn prepare(
    checkpoint: &mut Checkpoint,
    tx: &Transaction<'_>,
    budget: &Budget,
) -> Result<Step, ImportError> {
    // A replacing import has the generation of the one it replaces, and
    // must not read that one's text.
    LIVE.with_borrow_mut(|live| *live = None);
    let active = stored_generation(tx)?;
    checkpoint.active = active;
    checkpoint.generation = active + 1;
    // Leftovers of an earlier import that the job table does not know of.
    while clean_up(tx, Leftovers::Above(active))? > 0 {
        if budget.spent() {
            return Ok(progress(checkpoint, Some("Preparing".to_owned())));
        }
    }
    let next = tx.query_one("SELECT COALESCE(MAX(id), 0) + 1 FROM entry", &[])?;
    if let Some(next) = next.and_then(|row| row.integer(0)) {
        checkpoint.parsing.next_entry_id = next;
    }
    checkpoint.phase = Phase::Import;
    Ok(progress(checkpoint, Some("Preparing".to_owned())))
}

// ---- import ---------------------------------------------------

fn import(
    checkpoint: &mut Checkpoint,
    tx: &Transaction<'_>,
    budget: &Budget,
) -> Result<Step, ImportError> {
    LIVE.with_borrow_mut(|slot| {
        if slot
            .as_ref()
            .is_none_or(|live| live.generation != checkpoint.generation)
        {
            *slot = Some(Live::open(checkpoint)?);
        }
        let live = slot.as_mut().expect("the text was opened above");

        let statements = Statements::new(checkpoint.generation);
        loop {
            let mut pending = Pending::default();
            let exhausted = fill(live, &mut checkpoint.parsing, &mut pending)?;
            statements.write(tx, &mut pending)?;
            if exhausted {
                checkpoint.parsing.accept()?;
                checkpoint.phase = Phase::Switch;
                return Ok(progress(checkpoint, None));
            }
            if budget.spent() {
                return Ok(progress(checkpoint, None));
            }
        }
    })
}

/// Parses lines into `pending` until a batch is full or the text is used
/// up. Returns whether the text is used up.
fn fill(
    live: &mut Live,
    parsing: &mut Parsing,
    pending: &mut Pending,
) -> Result<bool, ImportError> {
    while pending.term_rows() < BATCH_TERM_ROWS {
        let Some(line) = live.next_line()? else {
            return Ok(true);
        };
        parsing.take_line(line, pending);
    }
    Ok(false)
}

// ---- switch and finish ----------------------------------------

/// The facts about the data of an import, which the switch writes.
pub(crate) fn facts_of(checkpoint: &Checkpoint) -> [(&'static str, String); 8] {
    let parsing = &checkpoint.parsing;
    [
        (META_ACTIVE_GEN, checkpoint.generation.to_string()),
        (
            META_VERSION,
            parsing.header.version.clone().unwrap_or_default(),
        ),
        (
            META_LICENSE,
            parsing.header.license.clone().unwrap_or_default(),
        ),
        (META_ENTRIES, parsing.counts.parts.to_string()),
        (META_HEADWORDS, parsing.counts.lines.to_string()),
        (META_FILE_NAME, checkpoint.info.name.clone()),
        (META_FILE_SIZE, checkpoint.info.size.to_string()),
        (META_IMPORTED_AT, checkpoint.info.imported_at.to_string()),
    ]
}

/// The new generation goes live in this chunk, together with the facts
/// about it.
fn switch(checkpoint: &mut Checkpoint, tx: &Transaction<'_>) -> Result<Step, ImportError> {
    let rows: Vec<Vec<SqlValue>> = facts_of(checkpoint)
        .into_iter()
        .map(|(key, value)| vec![SqlValue::Text(key.to_owned()), SqlValue::Text(value)])
        .collect();
    tx.execute_batch(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)",
        &rows,
    )?;
    tx.execute(
        "DELETE FROM meta WHERE key = ?",
        &[SqlValue::Text(META_FAILURE.to_owned())],
    )?;
    checkpoint.phase = Phase::Finish;
    Ok(progress(checkpoint, Some("Finishing".to_owned())))
}

/// Removes the old generation, a chunk at a time.
fn finish(
    checkpoint: &mut Checkpoint,
    tx: &Transaction<'_>,
    budget: &Budget,
) -> Result<Step, ImportError> {
    while clean_up(tx, Leftovers::Below(checkpoint.generation))? > 0 {
        if budget.spent() {
            return Ok(progress(checkpoint, Some("Finishing".to_owned())));
        }
    }
    LIVE.with_borrow_mut(|live| {
        if let Some(live) = live.take() {
            info!(
                seconds = live.started.elapsed().as_secs(), steps = live.steps, longest_ms = live.longest_step.as_millis() as u64; "Worked on the dictionary import for {} s in {} steps, the longest {} ms",
                live.started.elapsed().as_secs(),
                live.steps,
                live.longest_step.as_millis()
            );
        }
    });
    Ok(Step::Done)
}

#[cfg(test)]
#[path = "import_job_tests.rs"]
mod tests;
