// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The import of a word list into the database, as a state machine that a
//! task drives in short steps.
//!
//! The host runs one call of a gadget at a time and drops a call that
//! waits more than three seconds for the lane, so an import that took
//! the lane for ten seconds would freeze the launcher. [`Import::step`]
//! therefore does a bounded amount of work, about [`STEP_BUDGET`] of wall
//! time, and returns. The task sleeps between steps, which is where the
//! keystrokes of the launcher get in.
//!
//! A step is a plain synchronous function over the connection. A step that
//! writes rows opens its transaction, writes, and commits before it
//! returns, so no transaction is ever open across the task's await. A step
//! that fails rolls back on the same path. A task that is cancelled
//! between two steps therefore leaves nothing open.
//!
//! # Generations
//!
//! The import writes under the generation after the active one, while
//! `meta.active_gen` keeps pointing at the data the gadget answers from.
//! The switch is one short transaction on `meta`. Rows of a generation
//! that is not active are leftovers of an interrupted import or the old
//! data after a switch, and [`clean_up`] removes them in chunks that each
//! fit a step.
//!
//! # Phases
//!
//! 1. Start: reads the active generation and the running marker.
//! 2. Prepare: removes leftovers of an earlier, interrupted import.
//! 3. Import: parses lines and inserts them. The first transaction also
//!    commits the running marker, so an interruption leaves a trace the
//!    gadget finds on its next start ([`recovery`]).
//! 4. Switch: when the text is used up and accepted, makes the new
//!    generation the active one.
//! 5. Finish: removes the old generation.
//!
//! An import that fails goes to Discard instead of the switch: it removes
//! its own generation and records the reason, and the old data stays live.

use std::io::Read;
use std::time::Duration;

use crate::parser::{Header, LineError, LineSplitter, ParsedLine, collapse_whitespace, parse_line};
use crate::rows::{inner_words, terms_of};
use crate::source::is_too_large;
use crate::sql::{Sql, SqlError, SqlValue, meta_get};
use crate::status::PROGRESS_KEYS;

// =========================================================
// Tunables
// =========================================================

/// How much wall time one step may take before it stops at the next
/// opportunity. A step ends after a batch of rows, so it can overshoot by
/// the time of one batch.
pub const STEP_BUDGET: Duration = Duration::from_millis(100);

/// How many bytes of text one read brings in.
const READ_CHUNK: usize = 64 * 1024;

/// How many term rows wait before the batch is written.
const BATCH_TERM_ROWS: usize = 2000;

/// How many rows one statement of a table carries. The limit is the
/// number of instructions SQLite may compile one statement to
/// (`MAX_GUEST_INSTRUCTIONS`); `statement_sizes_stay_under_the_instruction_limit`
/// finds the most that compile and keeps these a margin below.
pub const ENTRY_ROWS_PER_STATEMENT: usize = 500;
pub const TERM_ROWS_PER_STATEMENT: usize = 500;
pub const WORD_ROWS_PER_STATEMENT: usize = 500;

/// How many rows one delete of a clean-up chunk removes at most.
pub const CLEAN_UP_ROWS: i64 = 5000;

/// The share of malformed lines from which the import refuses the file.
const MALFORMED_PERCENT: u64 = 1;

/// A second interruption of an import is not retried by itself.
const MAX_ATTEMPTS: i64 = 2;

// Keys of the `meta` table.
pub const META_ACTIVE_GEN: &str = "active_gen";
pub const META_VERSION: &str = "source_version";
pub const META_LICENSE: &str = "license";
pub const META_ENTRIES: &str = "entries";
pub const META_HEADWORDS: &str = "headwords";
pub const META_FILE_NAME: &str = "file_name";
pub const META_FILE_SIZE: &str = "file_size";
pub const META_IMPORTED_AT: &str = "imported_at";
pub const META_STATE: &str = "import_state";
pub const META_ATTEMPTS: &str = "import_attempts";
pub const META_FAILURE: &str = "last_failure";
const STATE_RUNNING: &str = "running";

// =========================================================
// Clock
// =========================================================

/// A monotonic clock, so the step budget can be tested without waiting.
pub trait Clock {
    /// The time since an arbitrary start that does not change.
    fn now(&self) -> Duration;
}

/// The clock of the platform.
pub struct SystemClock {
    start: std::time::Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            start: std::time::Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.start.elapsed()
    }
}

// =========================================================
// Errors and results
// =========================================================

/// Why an import ended without data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// The text is not a Ding word list.
    NotAWordList(String),
    /// The text is a word list that stops before its end.
    Incomplete(String),
    /// Too many lines are not entries.
    TooManyMalformed {
        malformed: u64,
        total: u64,
        first: String,
    },
    /// The bytes could not be read.
    Read(String),
    /// The database has no room left.
    Full,
    /// The database refused a statement.
    Database(String),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAWordList(why) => write!(f, "This is not a Ding word list: {why}"),
            Self::Incomplete(why) => write!(f, "The word list is incomplete: {why}"),
            Self::TooManyMalformed {
                malformed,
                total,
                first,
            } => write!(
                f,
                "{malformed} of {total} lines are no entries, so this is not a Ding word list. The first: {first}"
            ),
            Self::Read(why) => write!(f, "The word list could not be read: {why}"),
            Self::Full => write!(f, "The dictionary store is full"),
            Self::Database(why) => write!(f, "The dictionary store refused a statement: {why}"),
        }
    }
}

impl From<SqlError> for ImportError {
    fn from(error: SqlError) -> Self {
        match error {
            SqlError::Full => Self::Full,
            other => Self::Database(other.to_string()),
        }
    }
}

/// What the file was, for the record in `meta`.
#[derive(Debug, Clone)]
pub struct SourceInfo {
    pub name: String,
    pub size: u64,
    /// Unix seconds.
    pub imported_at: i64,
}

/// The rows an import has written so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    /// Entry lines parsed: the headwords of the status.
    pub lines: u64,
    /// Parts of one side over all lines: the entries of the status.
    pub parts: u64,
    pub terms: u64,
    pub words: u64,
    pub malformed: u64,
}

/// Where the import is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Start,
    Prepare,
    Import,
    Switch,
    Finish,
    Discard,
    Done,
}

/// What a step reports while the import goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub phase: Phase,
    pub counts: Counts,
    /// The lines the header promises, once the header is read.
    pub expected_lines: Option<u64>,
}

/// An import that ended with data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub generation: i64,
    pub counts: Counts,
    /// The new data is live, but the old generation could not be removed
    /// completely. The next import or start removes the rest.
    pub warning: Option<String>,
}

/// What one step did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Working(Progress),
    Finished(Summary),
    Failed(ImportError),
}

/// How the time of the steps divides, for the measurement of what a batch
/// insert of the host could win.
#[derive(Debug, Clone, Copy, Default)]
pub struct Timings {
    /// Time in statements and transaction control.
    pub sql: Duration,
    /// Time in everything else of the import steps: reading, decoding,
    /// parsing, folding and building the rows.
    pub other: Duration,
    pub statements: u64,
    /// The longest single step.
    pub longest_step: Duration,
}

// =========================================================
// The state machine
// =========================================================

/// The rows that wait for their statement.
#[derive(Default)]
struct Pending {
    entries: Vec<SqlValue>,
    terms: Vec<SqlValue>,
    words: Vec<SqlValue>,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.terms.is_empty() && self.words.is_empty()
    }

    fn term_rows(&self) -> usize {
        self.terms.len() / TermTable::PARAMETERS
    }
}

pub struct Import<C: Clock> {
    reader: Box<dyn Read>,
    clock: C,
    info: SourceInfo,
    phase: Phase,
    /// The generation that is live when the import starts, 0 for none.
    active: i64,
    /// Whether `active` was read. A failure before that must not clean up,
    /// as it would take the live data for leftovers.
    active_known: bool,
    generation: i64,
    attempts: i64,
    marker_written: bool,
    splitter: LineSplitter,
    input_used_up: bool,
    header: Header,
    counts: Counts,
    first_malformed: Option<String>,
    next_entry_id: i64,
    line_number: u64,
    pending: Pending,
    templates: Option<Templates>,
    failure: Option<ImportError>,
    timings: Timings,
}

impl<C: Clock> Import<C> {
    pub fn new(reader: Box<dyn Read>, clock: C, info: SourceInfo) -> Self {
        Self {
            reader,
            clock,
            info,
            phase: Phase::Start,
            active: 0,
            active_known: false,
            generation: 0,
            attempts: 0,
            marker_written: false,
            splitter: LineSplitter::new(),
            input_used_up: false,
            header: Header::default(),
            counts: Counts::default(),
            first_malformed: None,
            next_entry_id: 1,
            line_number: 0,
            pending: Pending::default(),
            templates: None,
            failure: None,
            timings: Timings::default(),
        }
    }

    pub fn progress(&self) -> Progress {
        Progress {
            phase: self.phase,
            counts: self.counts,
            expected_lines: self.header.stats.map(|stats| stats.main),
        }
    }

    pub fn timings(&self) -> Timings {
        self.timings
    }

    /// The generation this import writes. Known after the first step.
    pub fn generation(&self) -> i64 {
        self.generation
    }

    /// Does one step of work and returns. Call again until the outcome is
    /// not [`Outcome::Working`].
    pub fn step(&mut self, db: &impl Sql) -> Outcome {
        let started = self.clock.now();
        let sql_before = self.timings.sql;
        let outcome = self.run_step(db, started);
        let elapsed = self.clock.now().saturating_sub(started);
        let sql_in_step = self.timings.sql - sql_before;
        self.timings.other += elapsed.saturating_sub(sql_in_step);
        self.timings.longest_step = self.timings.longest_step.max(elapsed);
        outcome
    }

    fn run_step(&mut self, db: &impl Sql, started: Duration) -> Outcome {
        let result = match self.phase {
            Phase::Start => self.start(db),
            Phase::Prepare => self.prepare(db, started),
            Phase::Import => self.import(db, started),
            Phase::Switch => self.switch(db),
            Phase::Finish => return self.finish(db, started),
            Phase::Discard => return self.discard(db, started),
            Phase::Done => unreachable!("the caller stops at a final outcome"),
        };
        match result {
            Ok(()) => Outcome::Working(self.progress()),
            Err(error) => {
                self.failure = Some(error);
                self.phase = Phase::Discard;
                Outcome::Working(self.progress())
            }
        }
    }

    fn over_budget(&self, started: Duration) -> bool {
        self.clock.now().saturating_sub(started) >= STEP_BUDGET
    }

    // ---- start and prepare ------------------------------------

    fn start(&mut self, db: &impl Sql) -> Result<(), ImportError> {
        self.active = meta_get(db, META_ACTIVE_GEN)?
            .and_then(|text| text.parse().ok())
            .unwrap_or(0);
        self.generation = self.active + 1;
        let interrupted = meta_get(db, META_STATE)?.as_deref() == Some(STATE_RUNNING);
        let earlier = meta_get(db, META_ATTEMPTS)?
            .and_then(|text| text.parse::<i64>().ok())
            .unwrap_or(0);
        self.attempts = if interrupted { earlier + 1 } else { 1 };
        self.active_known = true;
        self.phase = Phase::Prepare;
        Ok(())
    }

    /// Removes what an interrupted import left behind: every generation
    /// above the active one.
    fn prepare(&mut self, db: &impl Sql, started: Duration) -> Result<(), ImportError> {
        let active = self.active;
        loop {
            let removed = self.timed(|| clean_up(db, Leftovers::Above(active)))?;
            if removed == 0 {
                break;
            }
            if self.over_budget(started) {
                return Ok(());
            }
        }
        let rows = self.timed(|| db.query("SELECT COALESCE(MAX(id), 0) + 1 FROM entry", &[]))?;
        if let Some(SqlValue::Integer(next)) = rows.first().and_then(|row| row.first()) {
            self.next_entry_id = *next;
        }
        self.templates = Some(Templates::new(self.generation));
        self.phase = Phase::Import;
        Ok(())
    }

    // ---- import -----------------------------------------------

    /// One transaction of rows: parses lines and writes their rows until
    /// the budget is used up or the text ends, then commits.
    fn import(&mut self, db: &impl Sql, started: Duration) -> Result<(), ImportError> {
        self.timed(|| db.execute("BEGIN", &[]))?;
        match self.import_in_transaction(db, started) {
            Ok(exhausted) => {
                self.timed(|| db.execute("COMMIT", &[]))
                    .inspect_err(|_| self.rollback(db))?;
                if exhausted {
                    self.accept()?;
                    self.phase = Phase::Switch;
                }
                Ok(())
            }
            Err(error) => {
                self.rollback(db);
                Err(error)
            }
        }
    }

    fn rollback(&mut self, db: &impl Sql) {
        // A failed rollback leaves the connection as it is, and the
        // import is over either way.
        let _ = self.timed(|| db.execute("ROLLBACK", &[]));
    }

    /// Whether the text is used up and every row written.
    fn import_in_transaction(
        &mut self,
        db: &impl Sql,
        started: Duration,
    ) -> Result<bool, ImportError> {
        if !self.marker_written {
            // The marker commits with the first rows. If the process dies
            // before that commit, nothing was written and nothing needs
            // clean-up.
            let attempts = self.attempts.to_string();
            self.timed(|| {
                db.execute(
                    "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?), (?, ?)",
                    &[
                        SqlValue::Text(META_STATE.to_owned()),
                        SqlValue::Text(STATE_RUNNING.to_owned()),
                        SqlValue::Text(META_ATTEMPTS.to_owned()),
                        SqlValue::Text(attempts),
                    ],
                )
            })?;
            self.marker_written = true;
        }
        loop {
            let exhausted = self.fill_pending()?;
            self.flush(db)?;
            if exhausted {
                return Ok(true);
            }
            if self.over_budget(started) {
                return Ok(false);
            }
        }
    }

    /// Parses lines into rows until a batch is full or the text is used
    /// up. Returns whether the text is used up.
    fn fill_pending(&mut self) -> Result<bool, ImportError> {
        while self.pending.term_rows() < BATCH_TERM_ROWS {
            let Some(line) = self.next_line()? else {
                return Ok(true);
            };
            self.take_line(line);
        }
        Ok(false)
    }

    /// The next line of the text, reading more bytes when the buffered
    /// ones hold no complete line.
    fn next_line(&mut self) -> Result<Option<Result<String, ()>>, ImportError> {
        loop {
            if let Some(line) = self.splitter.next_line() {
                return Ok(Some(line.map_err(|_| ())));
            }
            if self.input_used_up {
                return Ok(self.splitter.finish().map(|line| line.map_err(|_| ())));
            }
            let mut buffer = vec![0_u8; READ_CHUNK];
            let read = loop {
                match self.reader.read(&mut buffer) {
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
                self.input_used_up = true;
            } else {
                self.splitter.feed(&buffer[..read]);
            }
        }
    }

    fn take_line(&mut self, line: Result<String, ()>) {
        self.line_number += 1;
        let line = match line {
            Ok(line) => line,
            Err(()) => {
                self.count_malformed("a line that is not valid UTF-8");
                return;
            }
        };
        if line.trim().is_empty() || self.header.absorb(&line) {
            return;
        }
        match parse_line(&line) {
            Ok(parsed) => self.add_rows(&line, &parsed),
            Err(error) => self.count_malformed(&describe(self.line_number, error)),
        }
    }

    fn count_malformed(&mut self, reason: &str) {
        self.counts.malformed += 1;
        self.first_malformed
            .get_or_insert_with(|| format!("line {}: {reason}", self.line_number));
    }

    fn add_rows(&mut self, line: &str, parsed: &ParsedLine) {
        let id = self.next_entry_id;
        self.next_entry_id += 1;
        self.counts.lines += 1;
        self.counts.parts += parsed.part_count() as u64;

        let (german, english) = line
            .split_once(" :: ")
            .expect("a parsed line has its separator");
        self.pending.entries.extend([
            SqlValue::Integer(id),
            SqlValue::Integer(self.line_number as i64),
            SqlValue::Text(collapse_whitespace(german)),
            SqlValue::Text(collapse_whitespace(english)),
        ]);
        for term in terms_of(parsed) {
            let kind = SqlValue::Integer(term.kind());
            let part = SqlValue::Integer(term.part as i64);
            let language = SqlValue::Integer(term.language as i64);
            for (position, word) in inner_words(&term.key) {
                self.pending.words.extend([
                    kind.clone(),
                    SqlValue::Text(word.to_owned()),
                    part.clone(),
                    SqlValue::Integer(id),
                    language.clone(),
                    SqlValue::Integer(position as i64),
                ]);
                self.counts.words += 1;
            }
            self.pending.terms.extend([
                kind,
                SqlValue::Text(term.key),
                part,
                SqlValue::Integer(id),
                language,
                SqlValue::Integer(term.synonym as i64),
                SqlValue::Integer(term.synonyms as i64),
                SqlValue::Integer(term.flags),
            ]);
            self.counts.terms += 1;
        }
    }

    /// Writes the waiting rows, entries first.
    fn flush(&mut self, db: &impl Sql) -> Result<(), ImportError> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let templates = self
            .templates
            .as_ref()
            .expect("the import phase has its statements");
        let mut pending = std::mem::take(&mut self.pending);
        let mut statements = 0;
        let started = self.clock.now();
        let result = (|| {
            statements += write_rows(db, &mut pending.entries, &templates.entry)?;
            statements += write_rows(db, &mut pending.terms, &templates.term)?;
            statements += write_rows(db, &mut pending.words, &templates.word)?;
            Ok::<(), SqlError>(())
        })();
        self.timings.sql += self.clock.now().saturating_sub(started);
        self.timings.statements += statements;
        result.map_err(ImportError::from)
    }

    /// The rule that decides whether the text read is a whole Ding word
    /// list, before anything of it goes live.
    fn accept(&self) -> Result<(), ImportError> {
        if self.header.version.is_none() || self.header.license.is_none() {
            return Err(ImportError::NotAWordList(
                "its header lines Version and License are missing".to_owned(),
            ));
        }
        if self.counts.lines == 0 {
            return Err(ImportError::NotAWordList("it has no entries".to_owned()));
        }
        let total = self.counts.lines + self.counts.malformed;
        if self.counts.malformed * 100 >= total * MALFORMED_PERCENT {
            return Err(ImportError::TooManyMalformed {
                malformed: self.counts.malformed,
                total,
                first: self.first_malformed.clone().unwrap_or_default(),
            });
        }
        if let Some(stats) = self.header.stats {
            if self.counts.lines != stats.main {
                return Err(ImportError::Incomplete(format!(
                    "the header promises {} entries and the file holds {}",
                    stats.main, self.counts.lines
                )));
            }
            if self.counts.parts != stats.entries {
                return Err(ImportError::Incomplete(format!(
                    "the header promises {} translations and the file holds {}",
                    stats.entries, self.counts.parts
                )));
            }
        }
        Ok(())
    }

    // ---- switch, finish and discard ---------------------------

    /// The new generation goes live in one short transaction, together with
    /// the facts about it. The running marker goes with it.
    fn switch(&mut self, db: &impl Sql) -> Result<(), ImportError> {
        let facts = [
            (META_ACTIVE_GEN, self.generation.to_string()),
            (
                META_VERSION,
                self.header.version.clone().unwrap_or_default(),
            ),
            (
                META_LICENSE,
                self.header.license.clone().unwrap_or_default(),
            ),
            (META_ENTRIES, self.counts.parts.to_string()),
            (META_HEADWORDS, self.counts.lines.to_string()),
            (META_FILE_NAME, self.info.name.clone()),
            (META_FILE_SIZE, self.info.size.to_string()),
            (META_IMPORTED_AT, self.info.imported_at.to_string()),
        ];
        let mut sql = String::from("INSERT OR REPLACE INTO meta (key, value) VALUES ");
        sql.push_str(&vec!["(?, ?)"; facts.len()].join(", "));
        let params: Vec<SqlValue> = facts
            .into_iter()
            .flat_map(|(key, value)| [SqlValue::Text(key.to_owned()), SqlValue::Text(value)])
            .collect();
        self.timed(|| db.execute("BEGIN", &[]))?;
        let written = self.timed(|| {
            db.execute(&sql, &params)?;
            db.execute(
                "DELETE FROM meta WHERE key IN (?, ?, ?, ?, ?, ?)",
                &[
                    SqlValue::Text(META_STATE.to_owned()),
                    SqlValue::Text(META_ATTEMPTS.to_owned()),
                    SqlValue::Text(META_FAILURE.to_owned()),
                    SqlValue::Text(PROGRESS_KEYS[0].to_owned()),
                    SqlValue::Text(PROGRESS_KEYS[1].to_owned()),
                    SqlValue::Text(PROGRESS_KEYS[2].to_owned()),
                ],
            )?;
            db.execute("COMMIT", &[])
        });
        if let Err(error) = written {
            self.rollback(db);
            return Err(error.into());
        }
        self.phase = Phase::Finish;
        Ok(())
    }

    /// Removes the old generation, a chunk at a time.
    fn finish(&mut self, db: &impl Sql, started: Duration) -> Outcome {
        let generation = self.generation;
        loop {
            match self.timed(|| clean_up(db, Leftovers::Below(generation))) {
                Ok(0) => return self.finished(None),
                Ok(_) if self.over_budget(started) => return Outcome::Working(self.progress()),
                Ok(_) => {}
                Err(error) => return self.finished(Some(error.to_string())),
            }
        }
    }

    fn finished(&mut self, warning: Option<String>) -> Outcome {
        self.phase = Phase::Done;
        Outcome::Finished(Summary {
            generation: self.generation,
            counts: self.counts,
            warning,
        })
    }

    /// Removes the rows of this import and records why it failed. The old
    /// data was never touched.
    fn discard(&mut self, db: &impl Sql, started: Duration) -> Outcome {
        let reason = self
            .failure
            .clone()
            .expect("the discard phase follows a failure");
        // The rows of this import lie above the active generation. When the
        // active generation is not known, anything removed could be live.
        let active = self.active;
        let known = self.active_known;
        loop {
            if !known {
                break;
            }
            match self.timed(|| clean_up(db, Leftovers::Above(active))) {
                Ok(0) => break,
                Ok(_) if self.over_budget(started) => return Outcome::Working(self.progress()),
                Ok(_) => {}
                // What stays is removed by the next import or start, since
                // it lies above the active generation.
                Err(_) => break,
            }
        }
        let record = self.timed(|| {
            db.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)",
                &[
                    SqlValue::Text(META_FAILURE.to_owned()),
                    SqlValue::Text(reason.to_string()),
                ],
            )?;
            db.execute(
                "DELETE FROM meta WHERE key IN (?, ?, ?, ?, ?)",
                &[
                    SqlValue::Text(META_STATE.to_owned()),
                    SqlValue::Text(META_ATTEMPTS.to_owned()),
                    SqlValue::Text(PROGRESS_KEYS[0].to_owned()),
                    SqlValue::Text(PROGRESS_KEYS[1].to_owned()),
                    SqlValue::Text(PROGRESS_KEYS[2].to_owned()),
                ],
            )
        });
        // A failure that cannot be recorded still ends the import with its
        // reason, which the caller shows.
        drop(record);
        self.phase = Phase::Done;
        Outcome::Failed(reason)
    }

    /// Runs `work` and adds its time to the time spent in statements.
    fn timed<T>(&mut self, work: impl FnOnce() -> T) -> T {
        let started = self.clock.now();
        let result = work();
        self.timings.sql += self.clock.now().saturating_sub(started);
        self.timings.statements += 1;
        result
    }
}

fn describe(line: u64, error: LineError) -> String {
    format!("line {line}: {error}")
}

// =========================================================
// Statements
// =========================================================

/// The text of the insert of one table for a number of rows. The text of
/// a full statement is built once per import.
struct Template {
    prefix: String,
    row: String,
    rows_per_statement: usize,
    parameters: usize,
    full: String,
}

impl Template {
    fn new(prefix: String, row: String, parameters: usize, rows_per_statement: usize) -> Self {
        let mut template = Self {
            prefix,
            row,
            rows_per_statement,
            parameters,
            full: String::new(),
        };
        template.full = template.statement(rows_per_statement);
        template
    }

    fn statement(&self, rows: usize) -> String {
        let mut sql = self.prefix.clone();
        for index in 0..rows {
            if index > 0 {
                sql.push_str(", ");
            }
            sql.push_str(&self.row);
        }
        sql
    }
}

struct EntryTable;
struct TermTable;
struct WordTable;

impl EntryTable {
    const PARAMETERS: usize = 4;
}
impl TermTable {
    const PARAMETERS: usize = 8;
}
impl WordTable {
    const PARAMETERS: usize = 6;
}

struct Templates {
    entry: Template,
    term: Template,
    word: Template,
}

impl Templates {
    /// The generation is part of the statement's text, so no row carries
    /// it as a parameter.
    fn new(generation: i64) -> Self {
        Self {
            entry: Template::new(
                "INSERT INTO entry (id, gen, line, de, en) VALUES ".to_owned(),
                format!("(?, {generation}, ?, ?, ?)"),
                EntryTable::PARAMETERS,
                ENTRY_ROWS_PER_STATEMENT,
            ),
            // OR IGNORE: a line's terms are made unique before they get
            // here, so this only guards against a duplicate that would
            // otherwise fail an hour-long import at its last line.
            term: Template::new(
                "INSERT OR IGNORE INTO term (gen, kind, key, part, entry_id, lang, synonym, synonyms, flags) VALUES "
                    .to_owned(),
                format!("({generation}, ?, ?, ?, ?, ?, ?, ?, ?)"),
                TermTable::PARAMETERS,
                TERM_ROWS_PER_STATEMENT,
            ),
            word: Template::new(
                "INSERT OR IGNORE INTO word (gen, kind, key, part, entry_id, lang, position) VALUES "
                    .to_owned(),
                format!("({generation}, ?, ?, ?, ?, ?, ?)"),
                WordTable::PARAMETERS,
                WORD_ROWS_PER_STATEMENT,
            ),
        }
    }
}

/// Writes the rows in `values` in statements of the template's size and
/// empties `values`. Returns the number of statements.
fn write_rows(
    db: &impl Sql,
    values: &mut Vec<SqlValue>,
    template: &Template,
) -> Result<u64, SqlError> {
    let per_statement = template.rows_per_statement * template.parameters;
    let mut statements = 0;
    for chunk in values.chunks(per_statement) {
        if chunk.len() == per_statement {
            db.execute(&template.full, chunk)?;
        } else {
            db.execute(
                &template.statement(chunk.len() / template.parameters),
                chunk,
            )?;
        }
        statements += 1;
    }
    values.clear();
    Ok(statements)
}

// =========================================================
// Clean-up of generations
// =========================================================

/// Which rows are leftovers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leftovers {
    /// Every generation after this one: the rows of an import that did not
    /// finish.
    Above(i64),
    /// Every generation before this one: the old data after a switch.
    Below(i64),
}

/// Removes one chunk of leftover rows, at most [`CLEAN_UP_ROWS`] from one
/// table, and returns how many it removed. Zero means nothing is left.
///
/// The tables with a composite key delete by the key as a row value, which
/// SQLite answers from the primary key without a scan, and the bundled
/// SQLite has no `DELETE ... LIMIT`.
pub fn clean_up(db: &impl Sql, which: Leftovers) -> Result<u64, SqlError> {
    let (comparison, bound) = match which {
        Leftovers::Above(generation) => (">", generation),
        Leftovers::Below(generation) => ("<", generation),
    };
    let statements = [
        format!(
            "DELETE FROM word WHERE (gen, kind, key, part, entry_id, lang, position) IN \
             (SELECT gen, kind, key, part, entry_id, lang, position FROM word \
              WHERE gen {comparison} ? LIMIT {CLEAN_UP_ROWS})"
        ),
        format!(
            "DELETE FROM term WHERE (gen, kind, key, part, entry_id, lang) IN \
             (SELECT gen, kind, key, part, entry_id, lang FROM term \
              WHERE gen {comparison} ? LIMIT {CLEAN_UP_ROWS})"
        ),
        format!(
            "DELETE FROM entry WHERE id IN \
             (SELECT id FROM entry WHERE gen {comparison} ? LIMIT {CLEAN_UP_ROWS})"
        ),
    ];
    // Words and terms go before their entries, so a reader that still
    // looks at the generation finds no term without its entry.
    for sql in &statements {
        let removed = db.execute(sql, &[SqlValue::Integer(bound)])?;
        if removed > 0 {
            return Ok(removed);
        }
    }
    Ok(0)
}

/// Makes the dictionary uninstalled: nothing is live from this statement
/// on. The rows stay until [`clean_up`] removes them chunk by chunk, so
/// no reader sees a half-removed generation.
pub fn deactivate(db: &impl Sql) -> Result<(), SqlError> {
    db.execute("DELETE FROM meta", &[]).map(drop)
}

// =========================================================
// Recovery after an interrupted import
// =========================================================

/// What the gadget does at its start about an import that was running when
/// the gadget stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    /// No import was running.
    Nothing,
    /// An import was interrupted for the first time. The gadget starts it
    /// again from the file.
    Restart,
    /// The import was interrupted twice. The gadget says so and waits for
    /// the user to retry.
    Interrupted,
}

pub fn recovery(db: &impl Sql) -> Result<Recovery, SqlError> {
    if meta_get(db, META_STATE)?.as_deref() != Some(STATE_RUNNING) {
        return Ok(Recovery::Nothing);
    }
    let attempts = meta_get(db, META_ATTEMPTS)?
        .and_then(|text| text.parse::<i64>().ok())
        .unwrap_or(1);
    Ok(if attempts < MAX_ATTEMPTS {
        Recovery::Restart
    } else {
        Recovery::Interrupted
    })
}

/// The reason of the last failed import, if one is recorded.
pub fn last_failure(db: &impl Sql) -> Result<Option<String>, SqlError> {
    meta_get(db, META_FAILURE)
}

#[cfg(test)]
#[path = "import_tests.rs"]
mod tests;
