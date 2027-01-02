// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The job helper against the SDK's fakes. The fixture job inserts
//! numbers into a table, one per unit of work, so a test sees which of a
//! chunk's rows were committed and which were rolled back.
//!
//! The fake clock moves 10 ms with each reading, so a slice of 100 ms
//! allows 9 units of work: the budget is created with the first reading
//! and is spent at the tenth.

use std::cell::Cell;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_ui::{Cmd, Event, OpenRequest, View, ui};

use super::*;
use crate::test_support::without_views;
use crate::testing::{self, Fakes, TestGadget};
use crate::{Gadget, GadgetEvent, StartContext, sql_storage};

// =========================================================
// The fixture job
// =========================================================

/// Units of work a 100 ms slice allows on the stepping fake clock.
const PER_CHUNK: u64 = 9;

/// Rows the fixture's clean-up deletes in one chunk.
const CLEAN_PER_CHUNK: u64 = 5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Cursor {
    next: u64,
    total: u64,
    /// A step that ends at or past this number fails, after its inserts.
    fail_at: Option<u64>,
    /// A step that ends at or past this number panics, as a step does
    /// that takes the instance down.
    crash_at: Option<u64>,
    /// The clean-up fails.
    fail_cleanup: bool,
}

impl Cursor {
    fn counting_to(total: u64) -> Self {
        Self {
            next: 0,
            total,
            fail_at: None,
            crash_at: None,
            fail_cleanup: false,
        }
    }
}

struct Counting;

impl Job for Counting {
    const KEY: &'static str = "counting";
    type Checkpoint = Cursor;

    fn step(cursor: &mut Cursor, tx: &Transaction<'_>, budget: &Budget) -> Result<Step, JobError> {
        while !budget.spent() && cursor.next < cursor.total {
            tx.execute(
                "INSERT INTO numbers (n) VALUES (?1)",
                &[(cursor.next as i64).into()],
            )?;
            cursor.next += 1;
        }
        if cursor.crash_at.is_some_and(|at| cursor.next >= at) {
            panic!("the step takes the instance down");
        }
        if cursor.fail_at.is_some_and(|at| cursor.next >= at) {
            return Err("boom".into());
        }
        if cursor.next >= cursor.total {
            return Ok(Step::Done);
        }
        Ok(Step::More(Progress {
            done: cursor.next,
            total: Some(cursor.total),
            detail: Some(format!("{} numbers", cursor.next)),
        }))
    }

    fn clean_up(
        cursor: &mut Cursor,
        tx: &Transaction<'_>,
        _budget: &Budget,
        why: &EndReason,
    ) -> Result<Step, JobError> {
        if cursor.fail_cleanup {
            return Err("cleanup broke".into());
        }
        let deleted = tx.execute(
            "DELETE FROM numbers WHERE n IN (SELECT n FROM numbers LIMIT ?1)",
            &[(CLEAN_PER_CHUNK as i64).into()],
        )?;
        if deleted < CLEAN_PER_CHUNK {
            tx.execute(
                "INSERT INTO cleanups (reason) VALUES (?1)",
                &[format!("{why:?} at {}", cursor.next).into()],
            )?;
            return Ok(Step::Done);
        }
        Ok(Step::More(Progress {
            done: cursor.next,
            total: None,
            detail: None,
        }))
    }
}

struct Board;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum BoardMsg {
    Refresh,
}

impl View for Board {
    const NAME: &'static str = "board";
    type Context = Runner;
    type Msg = BoardMsg;

    fn open(_: &Runner, _: OpenRequest) -> Result<(Self, Cmd<BoardMsg>), String> {
        Ok((Board, Cmd::none()))
    }

    fn update(&mut self, _: &Runner, _: Event<BoardMsg>) -> Cmd<BoardMsg> {
        Cmd::none()
    }

    fn view(&self) -> ui::Primitive<BoardMsg> {
        ui::status_line("board")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Msg {
    Start(Cursor),
    Cancel,
    /// The task is dropped as a session close or a replacement would.
    HardStop,
    Ended(JobOutcome),
}

struct Runner {
    ended: Vec<JobOutcome>,
}

thread_local! {
    /// How many interruptions the fixture's `start` retries.
    static RETRIES: Cell<u32> = const { Cell::new(1) };
    /// The slice and the pause in milliseconds the fixture asks for.
    static PACING: Cell<(u64, u64)> = const { Cell::new((100, 50)) };
    /// Whether the fixture's jobs notify the board view.
    static NOTIFY: Cell<bool> = const { Cell::new(false) };
}

fn options() -> JobOptions<Msg> {
    let (slice, pause) = PACING.with(Cell::get);
    let options = JobOptions::new()
        .slice(Duration::from_millis(slice))
        .pause(Duration::from_millis(pause))
        .on_end(Msg::Ended);
    if NOTIFY.with(Cell::get) {
        options.notify_view::<Board>(|| BoardMsg::Refresh)
    } else {
        options
    }
}

impl Gadget for Runner {
    type Msg = Msg;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        let db = sql_storage::connection();
        for statement in [
            "CREATE TABLE IF NOT EXISTS numbers (n INTEGER PRIMARY KEY)",
            "CREATE TABLE IF NOT EXISTS cleanups (reason TEXT NOT NULL)",
        ] {
            db.execute(statement, &[])
                .map_err(|error| error.to_string())?;
        }
        let policy = Resume::retries(RETRIES.with(Cell::get));
        Ok((
            Runner { ended: Vec::new() },
            resume::<Counting, Msg>(policy, options()),
        ))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        let GadgetEvent::Msg(message) = event else {
            return Cmd::none();
        };
        match message {
            Msg::Start(cursor) => start::<Counting, Msg>(cursor, options()),
            Msg::Cancel => cancel::<Counting, Msg>(),
            Msg::HardStop => Cmd::cancel(Counting::KEY),
            Msg::Ended(outcome) => {
                self.ended.push(outcome);
                Cmd::none()
            }
        }
    }
}

without_views!(Runner);

// =========================================================
// Helpers
// =========================================================

/// The fixture gadget on fresh fakes whose clock steps 10 ms a reading.
fn runner() -> TestGadget<Runner> {
    RETRIES.with(|retries| retries.set(1));
    PACING.with(|pacing| pacing.set((100, 50)));
    NOTIFY.with(|notify| notify.set(false));
    testing::start_with::<Runner>(|fakes| fakes.clock_step(Duration::from_millis(10)))
        .expect("the fixture starts")
}

fn send(gadget: &mut TestGadget<Runner>, message: Msg) {
    let _ = testing::update(gadget, GadgetEvent::Msg(message));
}

fn count(sql: &str) -> i64 {
    let row = sql_storage::connection()
        .query_one(sql, &[])
        .expect("the query runs")
        .expect("a count has a row");
    row.integer(0).expect("a count is an integer")
}

fn numbers() -> i64 {
    count("SELECT count(*) FROM numbers")
}

fn cleanups() -> Vec<String> {
    sql_storage::connection()
        .query("SELECT reason FROM cleanups ORDER BY rowid", &[])
        .expect("the query runs")
        .iter()
        .map(|row| row.text(0).expect("a text").to_owned())
        .collect()
}

fn ended(gadget: &mut TestGadget<Runner>) -> Vec<JobOutcome> {
    testing::with_gadget(gadget, |runner| runner.ended.clone())
}

fn current_status() -> JobStatus {
    status::<Counting>().expect("the job has a status")
}

/// Write a row of the job table by hand, as an earlier run of the gadget
/// left it. `end` is the JSON of an `EndReason`, or empty for none.
fn seed(phase: &str, end: &str, attempts: i64, checkpoint: &str) {
    let db = sql_storage::connection();
    db.execute(store::CREATE_TABLE, &[])
        .expect("creates the table");
    db.execute(
        "INSERT OR REPLACE INTO _torchsnap_jobs \
         (key, checkpoint, phase, end_reason, done, total, detail, attempts, started_at, updated_at) \
         VALUES ('counting', ?1, ?2, NULLIF(?3, ''), 5, 20, NULL, ?4, 1000, 2000)",
        &[
            checkpoint.into(),
            phase.into(),
            end.into(),
            attempts.into(),
        ],
    )
    .expect("seeds the row");
}

fn seed_numbers(up_to: u64) {
    for n in 0..up_to {
        sql_storage::connection()
            .execute("INSERT INTO numbers (n) VALUES (?1)", &[(n as i64).into()])
            .expect("inserts");
    }
}

fn cursor_json(next: u64, total: u64) -> String {
    serde_json::to_string(&Cursor {
        next,
        total,
        ..Cursor::counting_to(total)
    })
    .expect("a cursor encodes")
}

// =========================================================
// The budget
// =========================================================

#[test]
fn a_budget_is_spent_when_the_fake_clock_passes_its_slice() {
    let fakes = testing::fakes();
    fakes.clock_step(Duration::from_millis(10));
    let budget = Budget::new(Duration::from_millis(100));

    let checks_before_spent = std::iter::repeat_with(|| budget.spent())
        .take_while(|spent| !spent)
        .count();

    assert_eq!(checks_before_spent, 9);
}

#[test]
fn a_budget_that_stands_still_is_never_spent_and_keeps_its_time_left() {
    let _fakes = testing::fakes();
    let budget = Budget::new(Duration::from_millis(100));

    assert!(!budget.spent());
    assert_eq!(budget.left(), Duration::from_millis(100));
}

#[test]
fn the_time_left_shrinks_with_the_clock_and_stops_at_zero() {
    let fakes = testing::fakes();
    let budget = Budget::new(Duration::from_millis(100));

    fakes.advance_clock(Duration::from_millis(30));
    assert_eq!(budget.left(), Duration::from_millis(70));

    fakes.advance_clock(Duration::from_secs(5));
    assert_eq!(budget.left(), Duration::ZERO);
    assert!(budget.spent());
}

#[test]
fn a_budget_of_no_time_is_spent_at_once() {
    let _fakes = testing::fakes();

    assert!(Budget::new(Duration::ZERO).spent());
}

#[test]
fn a_budget_reports_its_slice() {
    let _fakes = testing::fakes();

    assert_eq!(
        Budget::new(Duration::from_millis(70)).slice(),
        Duration::from_millis(70)
    );
}

// =========================================================
// A job that runs
// =========================================================

#[test]
fn the_first_chunk_runs_in_the_call_that_starts_the_job() {
    let mut gadget = runner();

    send(&mut gadget, Msg::Start(Cursor::counting_to(20)));

    assert_eq!(numbers() as u64, PER_CHUNK);
}

#[test]
fn a_chunk_commits_its_rows_with_the_checkpoint() {
    let mut gadget = runner();

    send(&mut gadget, Msg::Start(Cursor::counting_to(20)));

    let stored = sql_storage::connection()
        .query_one(
            "SELECT checkpoint FROM _torchsnap_jobs WHERE key = 'counting'",
            &[],
        )
        .expect("the query runs")
        .expect("the job has a row");
    let cursor: Cursor =
        serde_json::from_str(stored.text(0).expect("a text")).expect("the checkpoint decodes");
    assert_eq!(cursor.next, PER_CHUNK);
    assert_eq!(numbers() as u64, cursor.next, "rows and checkpoint agree");
}

#[test]
fn the_job_runs_chunk_after_chunk_to_the_end() {
    let mut gadget = runner();
    send(&mut gadget, Msg::Start(Cursor::counting_to(20)));

    let chunks = testing::run_job::<Runner, Counting>(&mut gadget, 10);

    assert_eq!(chunks, 2, "two more chunks after the one of the start");
    assert_eq!(numbers(), 20);
    assert_eq!(ended(&mut gadget), [JobOutcome::Done]);
    assert!(testing::pending().is_empty(), "no sleep is left");
}

#[test]
fn a_job_that_ends_in_its_first_chunk_needs_no_pause() {
    let mut gadget = runner();

    send(&mut gadget, Msg::Start(Cursor::counting_to(3)));

    assert_eq!(numbers(), 3);
    assert!(testing::pending().is_empty());
    assert_eq!(ended(&mut gadget), [JobOutcome::Done]);
}

#[test]
fn the_run_stops_at_the_chunk_count_it_is_given() {
    let mut gadget = runner();
    send(&mut gadget, Msg::Start(Cursor::counting_to(100)));

    let chunks = testing::run_job::<Runner, Counting>(&mut gadget, 3);

    assert_eq!(chunks, 3);
    assert_eq!(numbers() as u64, 4 * PER_CHUNK);
    assert!(ended(&mut gadget).is_empty());
}

#[test]
fn a_pause_separates_two_chunks() {
    let mut gadget = runner();

    send(&mut gadget, Msg::Start(Cursor::counting_to(100)));

    let sleeps: Vec<String> = testing::pending().into_iter().map(|r| r.target).collect();
    assert_eq!(sleeps, ["50 ms"]);
}

#[test]
fn the_pause_is_the_option_given() {
    let mut gadget = runner();
    PACING.with(|pacing| pacing.set((100, 200)));

    send(&mut gadget, Msg::Start(Cursor::counting_to(100)));

    let sleeps: Vec<String> = testing::pending().into_iter().map(|r| r.target).collect();
    assert_eq!(sleeps, ["200 ms"]);
}

#[test]
fn the_slice_decides_how_many_units_of_work_a_chunk_does() {
    let mut gadget = runner();
    PACING.with(|pacing| pacing.set((50, 50)));

    send(&mut gadget, Msg::Start(Cursor::counting_to(100)));

    assert_eq!(
        numbers(),
        4,
        "a 50 ms slice allows four units at 10 ms a reading"
    );
}

// =========================================================
// Failure
// =========================================================

#[test]
fn an_end_reason_reads_as_words() {
    let read = |reason: EndReason| reason.to_string();

    assert_eq!(read(EndReason::Cancelled), "it was cancelled");
    assert_eq!(read(EndReason::Failed("boom".into())), "boom");
    assert_eq!(
        read(EndReason::Interrupted { attempts: 1 }),
        "the gadget stopped during it 1 time"
    );
    assert_eq!(
        read(EndReason::Interrupted { attempts: 3 }),
        "the gadget stopped during it 3 times"
    );
}

#[test]
fn a_refused_wait_between_two_chunks_ends_the_job_with_the_host_s_words() {
    let mut gadget = runner();
    testing::Fakes::current().refuse_next_start(
        testing::RequestKind::Sleep,
        crate::StartError::Busy("no room".to_owned()),
    );

    send(&mut gadget, Msg::Start(Cursor::counting_to(100)));

    assert_eq!(
        ended(&mut gadget),
        [JobOutcome::Ended(EndReason::Failed(
            "wait between two chunks: start the request: \
             the host is busy: no room"
                .into()
        ))]
    );
}

#[test]
fn a_failing_step_rolls_its_chunk_back_and_the_clean_up_runs() {
    let mut gadget = runner();
    let cursor = Cursor {
        fail_at: Some(12),
        ..Cursor::counting_to(30)
    };
    send(&mut gadget, Msg::Start(cursor));
    assert_eq!(numbers() as u64, PER_CHUNK, "the first chunk committed");

    testing::run_job::<Runner, Counting>(&mut gadget, 1);
    assert_eq!(
        numbers() as u64,
        PER_CHUNK,
        "the failing chunk's rows were rolled back"
    );
    assert_eq!(current_status().phase, Phase::Running);

    testing::run_job::<Runner, Counting>(&mut gadget, 10);
    assert_eq!(numbers(), 0, "the clean-up removed what the job wrote");
    assert_eq!(
        cleanups(),
        [format!("Failed(\"boom\") at {PER_CHUNK}")],
        "the clean-up got the last committed checkpoint and the reason"
    );
    assert_eq!(
        current_status().phase,
        Phase::Ended(EndReason::Failed("boom".into()))
    );
    assert_eq!(
        ended(&mut gadget),
        [JobOutcome::Ended(EndReason::Failed("boom".into()))]
    );
}

#[test]
fn a_step_that_fails_in_its_first_chunk_leaves_no_job_table_behind_it() {
    let mut gadget = runner();
    let cursor = Cursor {
        fail_at: Some(1),
        ..Cursor::counting_to(30)
    };

    send(&mut gadget, Msg::Start(cursor));
    testing::run_job::<Runner, Counting>(&mut gadget, 10);

    assert_eq!(numbers(), 0);
    assert_eq!(
        current_status().phase,
        Phase::Ended(EndReason::Failed("boom".into()))
    );
}

#[test]
fn a_clean_up_that_fails_ends_the_job_with_both_reasons() {
    let mut gadget = runner();
    let cursor = Cursor {
        fail_at: Some(5),
        fail_cleanup: true,
        ..Cursor::counting_to(30)
    };

    send(&mut gadget, Msg::Start(cursor));
    testing::run_job::<Runner, Counting>(&mut gadget, 10);

    let reason = EndReason::Failed("boom (the clean-up failed too: cleanup broke)".into());
    assert_eq!(current_status().phase, Phase::Ended(reason.clone()));
    assert_eq!(ended(&mut gadget), [JobOutcome::Ended(reason)]);
}

#[test]
fn a_clean_up_that_fails_after_a_cancel_says_so() {
    let mut gadget = runner();
    let cursor = Cursor {
        fail_cleanup: true,
        ..Cursor::counting_to(100)
    };
    send(&mut gadget, Msg::Start(cursor));
    send(&mut gadget, Msg::Cancel);

    testing::run_job::<Runner, Counting>(&mut gadget, 10);

    assert_eq!(
        current_status().phase,
        Phase::Ended(EndReason::Failed(
            "clean up after the cancel: cleanup broke".into()
        ))
    );
}

#[test]
fn a_database_that_cannot_be_opened_ends_the_job_failed() {
    let mut gadget = runner();
    Fakes::current().fail_connection(sql_storage::SqlError::Busy(
        "connection: database is locked".into(),
    ));

    send(&mut gadget, Msg::Start(Cursor::counting_to(20)));

    let [JobOutcome::Ended(EndReason::Failed(text))] = &ended(&mut gadget)[..] else {
        panic!("the job ends failed");
    };
    assert!(text.contains("locked"), "the text names the cause: {text}");
    assert_eq!(numbers(), 0);
    assert!(testing::pending().is_empty());
}

// =========================================================
// Cancel
// =========================================================

#[test]
fn a_cancel_runs_the_clean_up_in_chunks_of_their_own() {
    let mut gadget = runner();
    send(&mut gadget, Msg::Start(Cursor::counting_to(30)));
    testing::run_job::<Runner, Counting>(&mut gadget, 1);
    assert_eq!(numbers() as u64, 2 * PER_CHUNK);

    send(&mut gadget, Msg::Cancel);
    assert_eq!(
        numbers() as u64,
        2 * PER_CHUNK,
        "the cancel waits for the pause"
    );
    let chunks = testing::run_job::<Runner, Counting>(&mut gadget, 100);

    assert_eq!(chunks, 4, "18 rows go in chunks of 5, 5, 5 and 3");
    assert_eq!(numbers(), 0);
    assert_eq!(cleanups(), [format!("Cancelled at {}", 2 * PER_CHUNK)]);
    assert_eq!(current_status().phase, Phase::Ended(EndReason::Cancelled));
    assert_eq!(
        ended(&mut gadget),
        [JobOutcome::Ended(EndReason::Cancelled)]
    );
}

#[test]
fn a_cancel_after_the_end_changes_nothing() {
    let mut gadget = runner();
    send(&mut gadget, Msg::Start(Cursor::counting_to(3)));

    send(&mut gadget, Msg::Cancel);

    assert_eq!(current_status().phase, Phase::Done);
    assert_eq!(numbers(), 3);
    assert!(cleanups().is_empty());
}

#[test]
fn a_cancel_without_a_job_changes_nothing() {
    let mut gadget = runner();

    send(&mut gadget, Msg::Cancel);

    assert!(status::<Counting>().is_none());
}

#[test]
fn a_second_cancel_while_the_clean_up_runs_does_not_start_it_over() {
    let mut gadget = runner();
    send(&mut gadget, Msg::Start(Cursor::counting_to(30)));
    send(&mut gadget, Msg::Cancel);
    testing::run_job::<Runner, Counting>(&mut gadget, 1);
    send(&mut gadget, Msg::Cancel);

    testing::run_job::<Runner, Counting>(&mut gadget, 100);

    assert_eq!(cleanups().len(), 1);
    assert_eq!(ended(&mut gadget).len(), 1);
}

#[test]
fn dropping_the_task_between_chunks_leaves_no_transaction_open() {
    let mut gadget = runner();
    send(&mut gadget, Msg::Start(Cursor::counting_to(100)));

    send(&mut gadget, Msg::HardStop);

    assert!(testing::pending().is_empty(), "the pause was cancelled");
    let db = sql_storage::connection();
    let transaction = db
        .begin(sql_storage::BeginMode::Immediate)
        .expect("no transaction is left open");
    transaction.rollback().expect("rolls back");
    assert_eq!(current_status().phase, Phase::Running);
    assert_eq!(numbers() as u64, PER_CHUNK);
}

// =========================================================
// Replacing a job
// =========================================================

#[test]
fn a_start_cleans_up_the_run_it_replaces_before_it_begins() {
    let mut gadget = runner();
    send(&mut gadget, Msg::Start(Cursor::counting_to(30)));
    testing::run_job::<Runner, Counting>(&mut gadget, 1);

    send(&mut gadget, Msg::Start(Cursor::counting_to(10)));
    testing::run_job::<Runner, Counting>(&mut gadget, 100);

    assert_eq!(numbers(), 10, "no row of the first run is left or doubled");
    assert_eq!(cleanups(), [format!("Cancelled at {}", 2 * PER_CHUNK)]);
    assert_eq!(current_status().phase, Phase::Done);
    assert_eq!(
        ended(&mut gadget),
        [JobOutcome::Done],
        "only the run that replaced the first one ends with a message"
    );
}

#[test]
fn a_cancel_during_the_clean_up_of_a_replaced_run_drops_the_replacement() {
    let mut gadget = runner();
    send(&mut gadget, Msg::Start(Cursor::counting_to(30)));
    testing::run_job::<Runner, Counting>(&mut gadget, 1);
    send(&mut gadget, Msg::Start(Cursor::counting_to(10)));
    assert_eq!(
        current_status().phase,
        Phase::CleaningUp(EndReason::Cancelled),
        "the clean-up of the first run takes more than its first chunk"
    );

    send(&mut gadget, Msg::Cancel);
    testing::run_job::<Runner, Counting>(&mut gadget, 100);

    assert_eq!(numbers(), 0, "the replacement never ran a step");
    assert_eq!(cleanups(), [format!("Cancelled at {}", 2 * PER_CHUNK)]);
    assert_eq!(current_status().phase, Phase::Ended(EndReason::Cancelled));
    assert_eq!(
        ended(&mut gadget),
        [JobOutcome::Ended(EndReason::Cancelled)]
    );
}

/// The failure belongs to the replaced run. The start that the user
/// cancelled did not fail.
#[test]
fn a_cancelled_replacement_of_a_failed_run_ends_as_cancelled() {
    let mut gadget = runner();
    seed_numbers(12);
    seed("cleaning", r#"{"Failed":"boom"}"#, 0, &cursor_json(12, 30));
    send(&mut gadget, Msg::Start(Cursor::counting_to(10)));

    send(&mut gadget, Msg::Cancel);
    testing::run_job::<Runner, Counting>(&mut gadget, 100);

    assert_eq!(numbers(), 0);
    assert_eq!(current_status().phase, Phase::Ended(EndReason::Cancelled));
    assert_eq!(
        ended(&mut gadget),
        [JobOutcome::Ended(EndReason::Cancelled)]
    );
}

#[test]
fn a_start_after_a_finished_job_begins_at_once() {
    let mut gadget = runner();
    send(&mut gadget, Msg::Start(Cursor::counting_to(3)));
    let before = current_status();

    send(&mut gadget, Msg::Start(Cursor::counting_to(5)));

    // The second run inserts 0..5 again, so the first run's rows must go
    // first: the fixture's numbers are a primary key.
    testing::run_job::<Runner, Counting>(&mut gadget, 100);
    assert_eq!(current_status().phase, Phase::Done);
    assert!(current_status().started_at_ms >= before.started_at_ms);
}

// =========================================================
// Status
// =========================================================

#[test]
fn a_job_that_never_ran_has_no_status() {
    // The fixture's `start` resumes the job, which reads the row too.
    let _gadget = runner();

    assert!(status::<Counting>().is_none());
    assert_eq!(Fakes::current().failed_sql_queries(), 0);
}

#[test]
fn the_status_follows_the_job_from_running_to_done() {
    let mut gadget = runner();
    send(&mut gadget, Msg::Start(Cursor::counting_to(20)));

    let running = current_status();
    assert_eq!(running.phase, Phase::Running);
    assert_eq!(running.progress.done, PER_CHUNK);
    assert_eq!(running.progress.total, Some(20));
    assert_eq!(running.progress.detail.as_deref(), Some("9 numbers"));
    assert_eq!(running.attempts, 0);
    assert!(running.started_at_ms > 0);
    assert!(running.updated_at_ms >= running.started_at_ms);

    testing::run_job::<Runner, Counting>(&mut gadget, 10);
    let done = current_status();
    assert_eq!(done.phase, Phase::Done);
    assert_eq!(done.progress.done, 20, "a finished job counts all its work");
    assert_eq!(done.progress.total, Some(20));
}

#[test]
fn the_status_of_a_cancelled_job_shows_the_clean_up_while_it_runs() {
    let mut gadget = runner();
    send(&mut gadget, Msg::Start(Cursor::counting_to(30)));
    send(&mut gadget, Msg::Cancel);

    testing::run_job::<Runner, Counting>(&mut gadget, 1);

    assert_eq!(
        current_status().phase,
        Phase::CleaningUp(EndReason::Cancelled)
    );
}

#[test]
fn the_status_table_exists_once_however_often_jobs_run() {
    let mut gadget = runner();
    send(&mut gadget, Msg::Start(Cursor::counting_to(30)));
    testing::run_job::<Runner, Counting>(&mut gadget, 10);
    send(&mut gadget, Msg::Start(Cursor::counting_to(5)));
    testing::run_job::<Runner, Counting>(&mut gadget, 10);
    testing::restart(&mut gadget).expect("restarts");

    assert_eq!(
        count("SELECT count(*) FROM sqlite_schema WHERE name = '_torchsnap_jobs'"),
        1
    );
    assert_eq!(
        count("SELECT count(*) FROM _torchsnap_jobs"),
        1,
        "one row per key"
    );
}

#[test]
fn a_gadget_that_never_starts_a_job_gets_no_table() {
    let _gadget = runner();

    assert_eq!(
        count("SELECT count(*) FROM sqlite_schema WHERE name = '_torchsnap_jobs'"),
        0
    );
}

// =========================================================
// Views
// =========================================================

#[test]
fn each_chunk_notifies_the_views_the_author_names() {
    let mut gadget = runner();
    NOTIFY.with(|notify| notify.set(true));

    send(&mut gadget, Msg::Start(Cursor::counting_to(20)));
    let chunks = 1 + testing::run_job::<Runner, Counting>(&mut gadget, 10);

    let notified = Fakes::current().notified();
    assert_eq!(
        notified.len(),
        chunks,
        "one notify for each chunk, the last included"
    );
    for (session, envelope) in &notified {
        assert_eq!(*session, None, "every session of the view hears it");
        let envelope: serde_json::Value = serde_json::from_str(envelope).expect("JSON");
        assert_eq!(envelope["view"], "board");
        assert_eq!(envelope["message"], "Refresh");
    }
}

#[test]
fn a_job_without_views_notifies_nobody() {
    let mut gadget = runner();

    send(&mut gadget, Msg::Start(Cursor::counting_to(20)));
    testing::run_job::<Runner, Counting>(&mut gadget, 10);

    assert!(Fakes::current().notified().is_empty());
}

#[test]
fn the_end_of_a_cancelled_job_notifies_too() {
    let mut gadget = runner();
    NOTIFY.with(|notify| notify.set(true));
    send(&mut gadget, Msg::Start(Cursor::counting_to(30)));
    send(&mut gadget, Msg::Cancel);

    let chunks = 1 + testing::run_job::<Runner, Counting>(&mut gadget, 10);

    assert_eq!(Fakes::current().notified().len(), chunks);
}

// =========================================================
// Resume
// =========================================================

#[test]
fn a_restart_resumes_from_the_last_committed_chunk() {
    let mut gadget = runner();
    send(&mut gadget, Msg::Start(Cursor::counting_to(30)));
    testing::run_job::<Runner, Counting>(&mut gadget, 1);
    assert_eq!(numbers() as u64, 2 * PER_CHUNK);

    testing::restart(&mut gadget).expect("restarts");
    testing::run_job::<Runner, Counting>(&mut gadget, 100);

    assert_eq!(numbers(), 30, "no row is missing or doubled");
    assert_eq!(current_status().phase, Phase::Done);
    assert_eq!(ended(&mut gadget), [JobOutcome::Done]);
}

#[test]
fn a_resumed_chunk_that_commits_resets_the_attempts() {
    let mut gadget = runner();
    seed("running", "", 1, &cursor_json(5, 30));
    seed_numbers(5);
    RETRIES.with(|retries| retries.set(3));

    testing::restart(&mut gadget).expect("restarts");

    assert_eq!(
        current_status().attempts,
        0,
        "the resume wrote 2, the chunk reset it"
    );
}

#[test]
fn a_row_that_was_interrupted_more_often_than_the_policy_allows_is_cleaned_up() {
    let mut gadget = runner();
    seed_numbers(5);
    seed("running", "", 1, &cursor_json(5, 30));
    RETRIES.with(|retries| retries.set(0));

    testing::restart(&mut gadget).expect("restarts");
    testing::run_job::<Runner, Counting>(&mut gadget, 100);

    assert_eq!(numbers(), 0);
    assert_eq!(cleanups(), ["Interrupted { attempts: 2 } at 5"]);
    assert_eq!(
        current_status().phase,
        Phase::Ended(EndReason::Interrupted { attempts: 2 })
    );
    assert_eq!(
        ended(&mut gadget),
        [JobOutcome::Ended(EndReason::Interrupted { attempts: 2 })]
    );
}

#[test]
fn a_first_interruption_is_retried_when_the_policy_allows_one() {
    let mut gadget = runner();
    seed_numbers(5);
    seed("running", "", 0, &cursor_json(5, 30));

    testing::restart(&mut gadget).expect("restarts");
    testing::run_job::<Runner, Counting>(&mut gadget, 100);

    assert_eq!(numbers(), 30);
    assert_eq!(current_status().phase, Phase::Done);
}

#[test]
fn a_policy_without_retries_gives_up_at_the_first_interruption() {
    let mut gadget = runner();
    seed_numbers(5);
    seed("running", "", 0, &cursor_json(5, 30));
    RETRIES.with(|retries| retries.set(0));

    testing::restart(&mut gadget).expect("restarts");
    testing::run_job::<Runner, Counting>(&mut gadget, 100);

    assert_eq!(
        current_status().phase,
        Phase::Ended(EndReason::Interrupted { attempts: 1 })
    );
}

#[test]
fn a_policy_with_more_retries_resumes_until_they_are_used() {
    let mut gadget = runner();
    seed_numbers(5);
    seed("running", "", 2, &cursor_json(5, 30));
    RETRIES.with(|retries| retries.set(3));

    testing::restart(&mut gadget).expect("restarts");
    testing::run_job::<Runner, Counting>(&mut gadget, 100);

    assert_eq!(current_status().phase, Phase::Done);
}

#[test]
fn a_restart_during_the_clean_up_continues_it_with_its_reason() {
    let mut gadget = runner();
    seed_numbers(12);
    seed("cleaning", "\"Cancelled\"", 0, &cursor_json(12, 30));

    testing::restart(&mut gadget).expect("restarts");
    testing::run_job::<Runner, Counting>(&mut gadget, 100);

    assert_eq!(numbers(), 0);
    assert_eq!(cleanups(), ["Cancelled at 12"]);
    assert_eq!(current_status().phase, Phase::Ended(EndReason::Cancelled));
}

#[test]
fn a_clean_up_that_was_interrupted_too_often_ends_without_another_try() {
    let mut gadget = runner();
    seed_numbers(12);
    seed("cleaning", "\"Cancelled\"", 1, &cursor_json(12, 30));

    testing::restart(&mut gadget).expect("restarts");

    assert_eq!(numbers(), 12, "the clean-up did not run again");
    assert_eq!(current_status().phase, Phase::Ended(EndReason::Cancelled));
    assert!(testing::pending().is_empty());
}

#[test]
fn rows_that_ended_are_left_alone_by_a_restart() {
    for (phase, end) in [("done", ""), ("ended", "\"Cancelled\"")] {
        let mut gadget = runner();
        seed_numbers(5);
        seed(phase, end, 0, &cursor_json(5, 30));
        let before = current_status();

        testing::restart(&mut gadget).expect("restarts");

        assert_eq!(current_status(), before, "{phase}");
        assert_eq!(numbers(), 5, "{phase}");
        assert!(testing::pending().is_empty(), "{phase}");
    }
}

#[test]
fn a_checkpoint_that_no_longer_decodes_ends_the_job_failed() {
    let mut gadget = runner();
    seed("running", "", 0, "{\"an old shape\": true}");

    testing::restart(&mut gadget).expect("restarts");

    let Phase::Ended(EndReason::Failed(text)) = current_status().phase else {
        panic!("the job ends failed");
    };
    assert!(text.contains("checkpoint"), "{text}");
    assert!(testing::pending().is_empty());
}

#[test]
fn a_row_with_an_unknown_phase_is_not_resumed() {
    let mut gadget = runner();
    seed("hovering", "", 0, &cursor_json(5, 30));

    testing::restart(&mut gadget).expect("restarts");

    assert!(testing::pending().is_empty());
    assert!(status::<Counting>().is_none(), "the row is not a status");
}

#[test]
fn a_step_that_takes_the_instance_down_is_retried_once_and_then_cleaned_up() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let mut gadget = runner();
    let cursor = Cursor {
        crash_at: Some(12),
        ..Cursor::counting_to(30)
    };
    send(&mut gadget, Msg::Start(cursor));

    // The second chunk panics inside its transaction.
    let crashed = catch_unwind(AssertUnwindSafe(|| {
        testing::run_job::<Runner, Counting>(&mut gadget, 1);
    }));
    assert!(crashed.is_err());
    assert_eq!(
        numbers() as u64,
        PER_CHUNK,
        "the open chunk was rolled back"
    );

    // First restart: the retry crashes at the same checkpoint again.
    let retried = catch_unwind(AssertUnwindSafe(|| {
        testing::restart(&mut gadget).expect("restarts");
    }));
    assert!(retried.is_err());

    // Second restart at the same checkpoint: the job is given up.
    testing::restart(&mut gadget).expect("restarts");
    testing::run_job::<Runner, Counting>(&mut gadget, 100);

    assert_eq!(numbers(), 0);
    assert_eq!(
        current_status().phase,
        Phase::Ended(EndReason::Interrupted { attempts: 2 })
    );
}

// =========================================================
// The transaction a step gets
// =========================================================

struct Probe;

impl Job for Probe {
    const KEY: &'static str = "probe";
    type Checkpoint = ();

    fn step(_: &mut (), tx: &Transaction<'_>, _: &Budget) -> Result<Step, JobError> {
        let rows: Vec<Vec<sql_storage::SqlValue>> = (0..5_i64).map(|n| vec![n.into()]).collect();
        let written = tx.execute_batch("INSERT INTO numbers (n) VALUES (?1)", &rows)?;
        let seen = tx.query("SELECT count(*) FROM numbers", &[])?;
        tx.execute(
            "INSERT INTO cleanups (reason) VALUES (?1)",
            &[format!("wrote {written}, saw {:?}", seen[0].0[0]).into()],
        )?;
        Ok(Step::Done)
    }
}

struct Prober;

impl Gadget for Prober {
    type Msg = ();

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<()>), String> {
        let db = sql_storage::connection();
        for statement in [
            "CREATE TABLE numbers (n INTEGER PRIMARY KEY)",
            "CREATE TABLE cleanups (reason TEXT NOT NULL)",
        ] {
            db.execute(statement, &[])
                .map_err(|error| error.to_string())?;
        }
        Ok((Prober, start::<Probe, ()>((), JobOptions::new())))
    }
}

without_views!(Prober);

#[test]
fn a_step_runs_batches_and_queries_in_its_transaction() {
    let _gadget = testing::start::<Prober>().expect("starts");

    assert_eq!(numbers(), 5);
    assert_eq!(cleanups(), ["wrote 5, saw Integer(5)"]);
    assert_eq!(
        status::<Probe>().expect("a status").phase,
        Phase::Done,
        "a job without progress or total still ends done"
    );
}

#[test]
fn a_job_error_comes_from_the_errors_a_step_meets() {
    let from_sql = JobError::from(sql_storage::SqlError::Busy(
        "execute: database is locked".into(),
    ));
    let from_batch = JobError::from(sql_storage::BatchError {
        row: Some(3),
        error: sql_storage::SqlError::Full("execute: database or disk is full".into()),
    });
    let from_json = JobError::from(serde_json::from_str::<u8>("x").expect_err("x is no number"));

    assert_eq!(from_sql.to_string(), "execute: database is locked");
    assert_eq!(
        from_batch.to_string(),
        "run row 3 of the batch: execute: database or disk is full"
    );
    assert!(!from_json.to_string().is_empty());
    assert_eq!(JobError::from("plain").to_string(), "plain");
    assert_eq!(JobError::from(String::from("owned")).to_string(), "owned");
}

// =========================================================
// The options
// =========================================================

#[test]
fn the_options_default_to_a_slice_of_100_ms_and_a_pause_of_50_ms() {
    let options = JobOptions::<()>::new();

    assert_eq!(options.slice, Duration::from_millis(100));
    assert_eq!(options.pause, Duration::from_millis(50));
}

#[test]
fn the_resume_policy_names_its_retries() {
    assert_eq!(Resume::retry_once().max_retries(), 1);
    assert_eq!(Resume::retries(4).max_retries(), 4);
}
