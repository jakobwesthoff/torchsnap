// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::runtime::clock::FakeClock;
use torchsnap_gadget_services::images::transform::Transformed;
use torchsnap_gadget_ui::images::{ImageError, ImageSize};

const WAIT_TIMEOUT: Duration = Duration::from_secs(10);

struct Harness {
    table: RequestTable,
    clock: Arc<FakeClock>,
    ids: Arc<AtomicU64>,
    completions: mpsc::Receiver<Completion>,
}

fn table_over(
    ids: &Arc<AtomicU64>,
    clock: &Arc<FakeClock>,
) -> (RequestTable, mpsc::Receiver<Completion>) {
    let (sender, completions) = mpsc::channel();
    let sender = Mutex::new(sender);
    let table = RequestTable::new(Arc::clone(ids), clock.clone(), move |completion| {
        sender
            .lock()
            .expect("the sender lock is never poisoned")
            .send(completion)
            .expect("the test listens");
    });
    (table, completions)
}

fn harness() -> Harness {
    let ids = Arc::new(AtomicU64::new(0));
    let clock = FakeClock::new();
    let (table, completions) = table_over(&ids, &clock);
    Harness {
        table,
        clock,
        ids,
        completions,
    }
}

/// Reports that the work ended, finished or dropped.
struct EndGuard(mpsc::Sender<()>);

impl Drop for EndGuard {
    fn drop(&mut self) {
        torchsnap_base::best_effort::discard(
            self.0.send(()),
            "the test may have stopped listening",
        );
    }
}

/// The test's hold on a fake worker.
struct Probe {
    started: mpsc::Receiver<()>,
    ended: mpsc::Receiver<()>,
    release: Option<oneshot::Sender<Outcome>>,
}

impl Probe {
    fn wait_started(&self) {
        self.started
            .recv_timeout(WAIT_TIMEOUT)
            .expect("the work should have started");
    }

    fn has_started(&self) -> bool {
        self.started.try_recv().is_ok()
    }

    fn wait_ended(&self) {
        self.ended
            .recv_timeout(WAIT_TIMEOUT)
            .expect("the work should have ended");
    }

    fn finish_with(&mut self, outcome: Outcome) {
        self.release
            .take()
            .expect("released once")
            .send(outcome)
            .expect("the work still waits");
    }
}

/// A worker that starts, reports it, and waits for the test to let it
/// finish with a given outcome.
fn gated(kind: Kind, stop: Stop) -> (Work, Probe) {
    let (started_tx, started) = mpsc::channel();
    let (ended_tx, ended) = mpsc::channel();
    let (release, released) = oneshot::channel();
    let future = async move {
        let _end = EndGuard(ended_tx);
        started_tx.send(()).expect("the test listens");
        released.await.expect("the test lets the work finish")
    };
    (
        Work::new(kind, future, stop),
        Probe {
            started,
            ended,
            release: Some(release),
        },
    )
}

/// [`gated`] that also tells `started` its own number when it starts.
fn gated_reporting(
    kind: Kind,
    stop: Stop,
    started: &mpsc::Sender<usize>,
    number: usize,
) -> (Work, Probe) {
    let (mut work, probe) = gated(kind, stop);
    let inner = work.future;
    let started = started.clone();
    work.future = Box::new(move |id| {
        let inner = inner(id);
        Box::pin(async move {
            started.send(number).expect("the test listens");
            inner.await
        })
    });
    (work, probe)
}

/// A command worker that ends when it is told to, as the real one
/// does, and reports the end.
fn killable_command() -> (Work, Probe) {
    let (started_tx, started) = mpsc::channel();
    let (ended_tx, ended) = mpsc::channel();
    let (release, released) = oneshot::channel::<Outcome>();
    let (kill, killed) = oneshot::channel();
    let future = async move {
        let _end = EndGuard(ended_tx);
        started_tx.send(()).expect("the test listens");
        tokio::select! {
            outcome = released => outcome.expect("the test lets the work finish"),
            _ = killed => Outcome::Command(Err(CommandError::SpawnFailed("killed".into()))),
        }
    };
    (
        Work::new(Kind::Command, future, Stop::Kill(kill)),
        Probe {
            started,
            ended,
            release: Some(release),
        },
    )
}

fn immediate(kind: Kind, outcome: Outcome) -> Work {
    Work::new(kind, async move { outcome }, Stop::Drop)
}

fn pending_lookup() -> Outcome {
    Outcome::Metadata(Ok(LookupResult::Pending))
}

fn body_of(bytes: usize) -> Outcome {
    Outcome::Http(Ok(HttpResponse {
        status: 200,
        headers: vec![],
        body: vec![0; bytes],
    }))
}

fn stamp_at(clock: &FakeClock, value: u64) -> Stamp {
    Stamp {
        value,
        user_event_at: clock.now(),
    }
}

fn next(completions: &mpsc::Receiver<Completion>) -> Completion {
    completions
        .recv_timeout(WAIT_TIMEOUT)
        .expect("a completion should arrive")
}

/// Whether the table has nothing more to report: a request that
/// finishes after all earlier ones has been reported, so the earlier
/// ones that were going to report have done so.
fn nothing_else_reported(harness: &Harness) -> bool {
    let id = harness
        .table
        .start(
            immediate(Kind::Sleep, Outcome::Slept),
            None,
            RequestOwner::Gadget,
        )
        .expect("the marker starts");
    let marker = next(&harness.completions);
    assert_eq!(marker.id, id);
    harness.table.end_call();
    harness.completions.try_recv().is_err()
}

// ─── ids ─────────────────────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn ids_start_at_one() {
    let h = harness();

    let first = h.table.start(
        immediate(Kind::Sleep, Outcome::Slept),
        None,
        RequestOwner::Gadget,
    );
    let second = h.table.start(
        immediate(Kind::Sleep, Outcome::Slept),
        None,
        RequestOwner::Gadget,
    );

    assert_eq!((first, second), (Ok(1), Ok(2)));
}

#[tokio::test(flavor = "multi_thread")]
async fn work_built_from_its_id_gets_the_id_the_table_mints() {
    let h = harness();
    let (told, heard) = mpsc::channel();
    let work = Work::with_id(
        Kind::Sleep,
        move |id| {
            told.send(id).expect("the test listens");
            async { Outcome::Slept }
        },
        Stop::Drop,
    );

    h.table
        .start(
            immediate(Kind::Sleep, Outcome::Slept),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");
    let minted = h
        .table
        .start(work, None, RequestOwner::Gadget)
        .expect("starts");

    assert_eq!(minted, 2);
    assert_eq!(heard.recv_timeout(WAIT_TIMEOUT), Ok(minted));
}

#[tokio::test(flavor = "multi_thread")]
async fn work_the_table_refuses_is_never_built() {
    let h = harness();
    h.table.cancel_all();
    let (told, heard) = mpsc::channel();
    let work = Work::with_id(
        Kind::Sleep,
        move |id| {
            told.send(id).expect("the test listens");
            async { Outcome::Slept }
        },
        Stop::Drop,
    );

    let refused = h.table.start(work, None, RequestOwner::Gadget);

    assert_eq!(refused, Err(StartRefusal::TurningOff));
    assert!(heard.try_recv().is_err(), "the table built refused work");
}

#[tokio::test(flavor = "multi_thread")]
async fn ids_are_never_minted_twice_across_tables_of_one_slot() {
    let h = harness();
    let first = h
        .table
        .start(
            immediate(Kind::Sleep, Outcome::Slept),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");
    h.table.cancel_all();

    let (later, _completions) = table_over(&h.ids, &h.clock);
    let second = later
        .start(
            immediate(Kind::Sleep, Outcome::Slept),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");

    assert!(second > first, "{first} then {second}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_table_does_not_answer_an_id_another_table_minted() {
    let h = harness();
    let (other, other_completions) = table_over(&h.ids, &h.clock);
    let foreign = other
        .start(
            immediate(Kind::Metadata, pending_lookup()),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");
    next(&other_completions);

    assert!(h.table.take(foreign, Kind::Metadata).is_none());
    h.table.cancel(foreign);
    assert!(!h.table.deliver(foreign));
    assert!(
        other.take(foreign, Kind::Metadata).is_some(),
        "the foreign cancel must not touch the owner's entry"
    );
}

// ─── take ────────────────────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn take_before_the_work_ends_answers_none_and_after_it_answers_once() {
    let h = harness();
    let (work, mut probe) = gated(Kind::Metadata, Stop::Drop);
    let id = h
        .table
        .start(work, None, RequestOwner::Gadget)
        .expect("starts");
    probe.wait_started();

    assert!(h.table.take(id, Kind::Metadata).is_none());
    probe.finish_with(pending_lookup());
    assert_eq!(next(&h.completions).id, id);

    assert!(matches!(
        h.table.take(id, Kind::Metadata),
        Some(Outcome::Metadata(Ok(LookupResult::Pending)))
    ));
    assert!(h.table.take(id, Kind::Metadata).is_none(), "taken once");
}

#[tokio::test(flavor = "multi_thread")]
async fn take_with_the_wrong_kind_answers_none_and_keeps_the_outcome() {
    let h = harness();
    let id = h
        .table
        .start(
            immediate(Kind::Metadata, pending_lookup()),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");
    next(&h.completions);

    assert!(h.table.take(id, Kind::Http).is_none());
    assert!(h.table.take(id, Kind::Command).is_none());
    assert!(h.table.take(id, Kind::Metadata).is_some());
}

// ─── caps ────────────────────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn at_most_four_network_requests_run_at_once_and_the_rest_wait() {
    let h = harness();
    let mut probes = Vec::new();
    // The first four are started one by one: the tasks run on several
    // threads, so six started at once would not take the permits in the
    // order they were started.
    for _ in 0..4 {
        let (work, probe) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        probe.wait_started();
        probes.push(probe);
    }
    // Counted, not waited for: a fifth permit would show only as a
    // request that starts, and a request that has not started yet looks
    // the same as one that never will.
    assert_eq!(h.table.free_permits(), 0, "four requests hold all permits");
    // The two waiting tasks ask for a permit in whichever order the
    // threads run them, so which of them gets the freed permit is not
    // fixed. Both report to one channel.
    let (first_to_run, order) = mpsc::channel();
    for n in 4..6 {
        let (work, probe) = gated_reporting(Kind::Http, Stop::Drop, &first_to_run, n);
        h.table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        probes.push(probe);
    }
    assert!(
        !probes[4].has_started() && !probes[5].has_started(),
        "a fifth request ran while four held the permits"
    );

    probes[0].finish_with(body_of(1));

    let next_in_line = order
        .recv_timeout(WAIT_TIMEOUT)
        .expect("a waiting request starts");
    assert_eq!(
        h.table.free_permits(),
        0,
        "one freed permit started two requests"
    );
    probes[next_in_line].wait_started();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_thirty_seventh_network_request_is_refused() {
    let h = harness();
    let mut probes = Vec::new();
    for n in 1..=36 {
        let (work, probe) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(work, None, RequestOwner::Gadget)
            .unwrap_or_else(|e| panic!("request {n} is refused: {e}"));
        probes.push(probe);
    }

    let (work, _probe) = gated(Kind::Command, Stop::Drop);
    let refused = h.table.start(work, None, RequestOwner::Gadget);

    assert_eq!(
        refused.expect_err("4 running and 32 waiting are the limit"),
        StartRefusal::TooManyRequests
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_seventeenth_sleep_is_refused_and_sleeps_do_not_use_network_slots() {
    let h = harness();
    let mut probes = Vec::new();
    for _ in 0..36 {
        let (work, probe) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        probes.push(probe);
    }
    for n in 1..=16 {
        let (work, probe) = gated(Kind::Sleep, Stop::Drop);
        h.table
            .start(work, None, RequestOwner::Gadget)
            .unwrap_or_else(|e| panic!("sleep {n} is refused: {e}"));
        probes.push(probe);
    }

    let (work, _probe) = gated(Kind::Sleep, Stop::Drop);
    let refused = h.table.start(work, None, RequestOwner::Gadget);

    assert_eq!(
        refused.expect_err("16 sleeps are the limit"),
        StartRefusal::TooManySleeps
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_taken_outcome_frees_its_slot_and_an_untaken_one_stays_counted() {
    let h = harness();
    let mut ids = Vec::new();
    for _ in 0..36 {
        ids.push(
            h.table
                .start(
                    immediate(Kind::Metadata, pending_lookup()),
                    None,
                    RequestOwner::Gadget,
                )
                .expect("starts"),
        );
    }
    for _ in 0..36 {
        next(&h.completions);
    }

    assert!(
        h.table
            .start(
                immediate(Kind::Metadata, pending_lookup()),
                None,
                RequestOwner::Gadget
            )
            .is_err(),
        "finished but untaken outcomes keep their slots"
    );
    h.table.take(ids[0], Kind::Metadata).expect("taken");

    assert!(
        h.table
            .start(
                immediate(Kind::Metadata, pending_lookup()),
                None,
                RequestOwner::Gadget
            )
            .is_ok(),
        "taking frees the slot"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_outcome_delivered_to_a_call_and_not_taken_is_dropped_when_the_call_ends() {
    let h = harness();
    let id = h
        .table
        .start(
            immediate(Kind::Metadata, pending_lookup()),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");
    next(&h.completions);

    assert!(h.table.deliver(id));
    h.table.end_call();

    assert!(h.table.take(id, Kind::Metadata).is_none());
    assert!(!h.table.deliver(id), "the entry is gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_outcome_not_delivered_survives_the_end_of_a_call() {
    let h = harness();
    let id = h
        .table
        .start(
            immediate(Kind::Metadata, pending_lookup()),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");
    next(&h.completions);

    h.table.end_call();

    assert!(h.table.take(id, Kind::Metadata).is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn outcomes_beyond_the_held_byte_cap_become_errors() {
    let h = harness();
    let first = h
        .table
        .start(
            immediate(Kind::Http, body_of(20 * 1024 * 1024)),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");
    next(&h.completions);
    let second = h
        .table
        .start(
            immediate(Kind::Http, body_of(20 * 1024 * 1024)),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");
    next(&h.completions);

    assert!(matches!(
        h.table.take(first, Kind::Http),
        Some(Outcome::Http(Ok(_)))
    ));
    match h.table.take(second, Kind::Http) {
        Some(Outcome::Http(Err(HttpError::Other(message)))) => {
            assert!(message.contains("32 MiB"), "{message}");
        }
        other => panic!("expected the over-cap error, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn taking_a_big_outcome_makes_room_for_the_next() {
    let h = harness();
    let first = h
        .table
        .start(
            immediate(Kind::Http, body_of(20 * 1024 * 1024)),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");
    next(&h.completions);
    h.table.take(first, Kind::Http).expect("taken");

    let second = h
        .table
        .start(
            immediate(Kind::Http, body_of(20 * 1024 * 1024)),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");
    next(&h.completions);

    assert!(matches!(
        h.table.take(second, Kind::Http),
        Some(Outcome::Http(Ok(_)))
    ));
}

fn command_output(stdout: usize, stderr: usize) -> Outcome {
    Outcome::Command(Ok(CommandResult {
        exit_code: Some(0),
        signal: None,
        stdout: vec![0; stdout],
        stderr: vec![0; stderr],
        output_incomplete: false,
    }))
}

fn too_large_command(stdout: usize, stderr: usize) -> Outcome {
    Outcome::Command(Err(CommandError::OutputTooLarge((
        vec![0; stdout],
        vec![0; stderr],
    ))))
}

/// Starts `work` for the gadget and waits until its outcome is held.
fn hold(h: &Harness, work: Work) -> RequestId {
    let id = h
        .table
        .start(work, None, RequestOwner::Gadget)
        .expect("starts");
    next(&h.completions);
    id
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_result_costs_its_stdout_and_stderr_against_the_held_byte_cap() {
    let h = harness();
    // 12 MiB on each pipe is 24 MiB held. Counting one pipe only would
    // leave room for the 12 MiB body below.
    let command = hold(
        &h,
        immediate(Kind::Command, command_output(12 << 20, 12 << 20)),
    );
    let body = hold(&h, immediate(Kind::Http, body_of(12 << 20)));

    assert!(matches!(
        h.table.take(command, Kind::Command),
        Some(Outcome::Command(Ok(_)))
    ));
    assert!(matches!(
        h.table.take(body, Kind::Http),
        Some(Outcome::Http(Err(HttpError::Other(_))))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_captured_output_of_a_too_large_command_costs_against_the_held_byte_cap() {
    let h = harness();
    let command = hold(
        &h,
        immediate(Kind::Command, too_large_command(12 << 20, 12 << 20)),
    );
    let body = hold(&h, immediate(Kind::Http, body_of(12 << 20)));

    assert!(matches!(
        h.table.take(command, Kind::Command),
        Some(Outcome::Command(Err(CommandError::OutputTooLarge(_))))
    ));
    assert!(matches!(
        h.table.take(body, Kind::Http),
        Some(Outcome::Http(Err(HttpError::Other(_))))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_outcome_beyond_the_held_byte_cap_becomes_a_spawn_failure_and_costs_nothing() {
    let h = harness();
    let first = hold(&h, immediate(Kind::Http, body_of(30 << 20)));
    let command = hold(&h, immediate(Kind::Command, command_output(4 << 20, 0)));
    // The replacement holds no bytes, so a small body still fits.
    let small = hold(&h, immediate(Kind::Http, body_of(1 << 20)));

    match h.table.take(command, Kind::Command) {
        Some(Outcome::Command(Err(CommandError::SpawnFailed(message)))) => {
            assert!(message.contains("32 MiB"), "{message}");
        }
        other => panic!("expected the over-cap error, got {other:?}"),
    }
    assert!(matches!(
        h.table.take(small, Kind::Http),
        Some(Outcome::Http(Ok(_)))
    ));
    assert!(matches!(
        h.table.take(first, Kind::Http),
        Some(Outcome::Http(Ok(_)))
    ));
}

// ─── cancel ──────────────────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn cancel_drops_a_running_request_and_no_completion_follows() {
    let h = harness();
    let (work, probe) = gated(Kind::Http, Stop::Drop);
    let id = h
        .table
        .start(work, None, RequestOwner::Gadget)
        .expect("starts");
    probe.wait_started();

    h.table.cancel(id);

    probe.wait_ended();
    assert!(h.table.take(id, Kind::Http).is_none());
    assert!(nothing_else_reported(&h));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_of_a_finished_request_makes_its_completion_undeliverable() {
    let h = harness();
    let id = h
        .table
        .start(
            immediate(Kind::Metadata, pending_lookup()),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");
    assert_eq!(next(&h.completions).id, id);

    h.table.cancel(id);

    assert!(!h.table.deliver(id), "the lane drops the completion");
    assert!(h.table.take(id, Kind::Metadata).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_tells_a_running_command_to_end_and_lets_it_clean_up() {
    let h = harness();
    let (work, probe) = killable_command();
    let id = h
        .table
        .start(work, None, RequestOwner::Gadget)
        .expect("starts");
    probe.wait_started();

    h.table.cancel(id);

    probe.wait_ended();
    assert!(h.table.take(id, Kind::Command).is_none());
    assert!(nothing_else_reported(&h));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_cancelled_while_it_waits_for_a_slot_never_runs() {
    let h = harness();
    let mut running = Vec::new();
    for _ in 0..4 {
        let (work, probe) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        probe.wait_started();
        running.push(probe);
    }
    let (work, queued) = killable_command();
    let id = h
        .table
        .start(work, None, RequestOwner::Gadget)
        .expect("starts");

    h.table.cancel(id);
    running[0].finish_with(body_of(1));
    next(&h.completions);

    // The future is dropped before its first poll, so the guard it
    // would have created never exists and the channel just closes.
    assert_eq!(
        queued.ended.recv_timeout(WAIT_TIMEOUT),
        Err(mpsc::RecvTimeoutError::Disconnected),
        "the queued command should have been dropped unstarted"
    );
    assert!(!queued.has_started(), "a cancelled command must not run");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lookup_cancelled_while_it_waits_for_a_slot_ends_at_once_and_never_runs() {
    let h = harness();
    let mut running = Vec::new();
    for _ in 0..4 {
        let (work, probe) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        probe.wait_started();
        running.push(probe);
    }
    let (work, queued) = gated(Kind::Metadata, Stop::RunsOn);
    let id = h
        .table
        .start(work, None, RequestOwner::Gadget)
        .expect("starts");
    assert_eq!(h.table.open_requests(), 5);

    h.table.cancel(id);

    assert_eq!(
        h.table.open_requests(),
        4,
        "a lookup that never began leaves no tombstone"
    );
    running[0].finish_with(body_of(1));
    next(&h.completions);
    assert_eq!(
        queued.ended.recv_timeout(WAIT_TIMEOUT),
        Err(mpsc::RecvTimeoutError::Disconnected),
        "the queued lookup should have been dropped unstarted"
    );
    assert!(!queued.has_started(), "a cancelled lookup must not run");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_all_ends_the_lookups_that_wait_for_a_slot() {
    let h = harness();
    let mut running = Vec::new();
    for _ in 0..4 {
        let (work, probe) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        probe.wait_started();
        running.push(probe);
    }
    let (work, queued) = gated(Kind::Metadata, Stop::RunsOn);
    h.table
        .start(work, None, RequestOwner::Gadget)
        .expect("starts");

    h.table.cancel_all();

    assert_eq!(h.table.open_requests(), 0);
    assert!(!queued.has_started());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_lookup_keeps_its_slot_and_permit_until_the_work_returns() {
    let h = harness();
    let mut lookups = Vec::new();
    for _ in 0..4 {
        let (work, probe) = gated(Kind::Metadata, Stop::RunsOn);
        let id = h
            .table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        probe.wait_started();
        lookups.push((id, probe));
    }
    let (queued_work, queued) = gated(Kind::Http, Stop::Drop);
    h.table
        .start(queued_work, None, RequestOwner::Gadget)
        .expect("starts");

    for (id, _) in &lookups {
        h.table.cancel(*id);
    }
    assert!(
        !queued.has_started(),
        "the cancelled lookups still hold their permits"
    );
    for (id, _) in &lookups {
        assert!(h.table.take(*id, Kind::Metadata).is_none());
    }
    lookups[0].1.finish_with(pending_lookup());

    queued.wait_started();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_outcome_of_a_cancelled_lookup_is_thrown_away_without_a_completion() {
    let h = harness();
    let (work, mut probe) = gated(Kind::Metadata, Stop::RunsOn);
    let id = h
        .table
        .start(work, None, RequestOwner::Gadget)
        .expect("starts");
    probe.wait_started();
    h.table.cancel(id);

    probe.finish_with(pending_lookup());
    probe.wait_ended();

    assert!(h.table.take(id, Kind::Metadata).is_none());
    assert!(nothing_else_reported(&h));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_all_ends_everything_and_refuses_new_requests() {
    let h = harness();
    let (work, probe) = gated(Kind::Http, Stop::Drop);
    h.table
        .start(work, None, RequestOwner::Gadget)
        .expect("starts");
    probe.wait_started();
    let done = h
        .table
        .start(
            immediate(Kind::Metadata, pending_lookup()),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");
    next(&h.completions);

    h.table.cancel_all();

    probe.wait_ended();
    assert!(h.table.take(done, Kind::Metadata).is_none());
    assert!(
        h.table
            .start(
                immediate(Kind::Sleep, Outcome::Slept),
                None,
                RequestOwner::Gadget
            )
            .is_err()
    );
}

// ─── stamps ──────────────────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn a_completion_carries_the_stamp_the_request_started_with() {
    let h = harness();
    let stamp = stamp_at(&h.clock, 7);
    let id = h
        .table
        .start(
            immediate(Kind::Http, body_of(1)),
            Some(stamp),
            RequestOwner::Gadget,
        )
        .expect("starts");

    let completion = next(&h.completions);

    assert_eq!(
        completion,
        Completion {
            id,
            owner: RequestOwner::Gadget,
            stamp: Some(stamp)
        }
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_completion_after_the_stamp_expired_carries_none() {
    let h = harness();
    let stamp = stamp_at(&h.clock, 7);
    let (work, mut probe) = gated(Kind::Http, Stop::Drop);
    h.table
        .start(work, Some(stamp), RequestOwner::Gadget)
        .expect("starts");
    probe.wait_started();

    h.clock.advance(Stamp::TTL + Duration::from_millis(1));
    probe.finish_with(body_of(1));

    assert_eq!(next(&h.completions).stamp, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_completion_at_the_end_of_the_ten_seconds_still_carries_the_stamp() {
    let h = harness();
    let stamp = stamp_at(&h.clock, 7);
    let (work, mut probe) = gated(Kind::Http, Stop::Drop);
    h.table
        .start(work, Some(stamp), RequestOwner::Gadget)
        .expect("starts");
    probe.wait_started();

    h.clock.advance(Stamp::TTL);
    probe.finish_with(body_of(1));

    assert_eq!(next(&h.completions).stamp, Some(stamp));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sleeps_completion_never_carries_a_stamp() {
    let h = harness();
    let stamp = stamp_at(&h.clock, 7);

    h.table
        .start(
            immediate(Kind::Sleep, Outcome::Slept),
            Some(stamp),
            RequestOwner::Gadget,
        )
        .expect("starts");

    assert_eq!(next(&h.completions).stamp, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_started_without_a_stamp_completes_without_one() {
    let h = harness();

    h.table
        .start(
            immediate(Kind::Http, body_of(1)),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");

    assert_eq!(next(&h.completions).stamp, None);
}

// ─── owners ──────────────────────────────────────────

const SESSION_ONE: RequestOwner = RequestOwner::Session(SessionId(1));
const SESSION_TWO: RequestOwner = RequestOwner::Session(SessionId(2));

fn start_gated_sleeps(h: &Harness, owner: RequestOwner, count: usize) -> Vec<Probe> {
    (0..count)
        .map(|n| {
            let (work, probe) = gated(Kind::Sleep, Stop::Drop);
            h.table
                .start(work, None, owner)
                .unwrap_or_else(|e| panic!("sleep {n} of {owner:?} is refused: {e}"));
            probe
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_may_start_sleeps_while_the_gadget_scope_holds_sixteen() {
    let h = harness();
    let _gadget = start_gated_sleeps(&h, RequestOwner::Gadget, 16);

    let _session = start_gated_sleeps(&h, SESSION_ONE, 16);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_seventeenth_sleep_of_one_session_is_refused_and_another_session_still_starts() {
    let h = harness();
    let _first = start_gated_sleeps(&h, SESSION_ONE, 16);

    let (work, _probe) = gated(Kind::Sleep, Stop::Drop);
    let refused = h.table.start(work, None, SESSION_ONE);
    assert_eq!(
        refused.expect_err("16 sleeps are the limit of one session"),
        StartRefusal::TooManySleeps
    );

    let _second = start_gated_sleeps(&h, SESSION_TWO, 1);
    let _gadget = start_gated_sleeps(&h, RequestOwner::Gadget, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn network_requests_are_capped_across_owners() {
    let h = harness();
    let mut probes = Vec::new();
    for n in 0..36 {
        let owner = if n < 20 {
            RequestOwner::Gadget
        } else {
            SESSION_ONE
        };
        let (work, probe) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(work, None, owner)
            .unwrap_or_else(|e| panic!("request {n} is refused: {e}"));
        probes.push(probe);
    }

    for owner in [RequestOwner::Gadget, SESSION_ONE, SESSION_TWO] {
        let (work, _probe) = gated(Kind::Http, Stop::Drop);
        let refusal = h
            .table
            .start(work, None, owner)
            .expect_err("4 running and 32 waiting are the limit of the gadget");
        assert_eq!(refusal, StartRefusal::TooManyRequests, "{owner:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn close_owner_ends_only_that_sessions_requests() {
    let h = harness();
    // An outcome the session never took.
    let untaken = h
        .table
        .start(
            immediate(Kind::Metadata, pending_lookup()),
            None,
            SESSION_ONE,
        )
        .expect("starts");
    next(&h.completions);
    // Four running requests hold every permit.
    let mut running = Vec::new();
    for owner in [SESSION_ONE, SESSION_ONE, SESSION_TWO, RequestOwner::Gadget] {
        let (work, probe) = gated(Kind::Http, Stop::Drop);
        h.table.start(work, None, owner).expect("starts");
        probe.wait_started();
        running.push(probe);
    }
    // One of the session's waits for a permit, and a sleep runs.
    let (work, queued) = gated(Kind::Http, Stop::Drop);
    h.table.start(work, None, SESSION_ONE).expect("starts");
    let mut sleeps = start_gated_sleeps(&h, SESSION_ONE, 1);
    sleeps[0].wait_started();
    assert_eq!(h.table.open_requests(), 7);

    h.table.close_owner(SessionId(1));

    running[0].wait_ended();
    running[1].wait_ended();
    sleeps.remove(0).wait_ended();
    assert_eq!(
        h.table.open_requests(),
        2,
        "session two and the gadget keep their requests"
    );
    assert!(h.table.take(untaken, Kind::Metadata).is_none());
    // The freed permits go to a request nobody cancelled, never to the
    // cancelled one that waited.
    let (work, started_after) = gated(Kind::Http, Stop::Drop);
    h.table
        .start(work, None, RequestOwner::Gadget)
        .expect("starts");
    started_after.wait_started();
    assert!(!queued.has_started(), "a cancelled request never begins");
    for kept in &running[2..] {
        assert!(
            kept.ended.try_recv().is_err(),
            "a request of another owner goes on"
        );
    }
    assert!(nothing_else_reported(&h), "no completion follows a close");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_owners_running_lookup_stays_a_tombstone_until_it_returns() {
    let h = harness();
    let mut lookups = Vec::new();
    for _ in 0..4 {
        let (work, probe) = gated(Kind::Metadata, Stop::RunsOn);
        h.table.start(work, None, SESSION_ONE).expect("starts");
        probe.wait_started();
        lookups.push(probe);
    }
    let (queued_work, queued) = gated(Kind::Http, Stop::Drop);
    h.table
        .start(queued_work, None, RequestOwner::Gadget)
        .expect("starts");

    h.table.close_owner(SessionId(1));

    assert_eq!(
        h.table.open_requests(),
        5,
        "four tombstones and the waiting request"
    );
    assert!(
        !queued.has_started(),
        "the lookups still hold their permits"
    );
    lookups[0].finish_with(pending_lookup());
    queued.wait_started();
    assert!(
        nothing_else_reported(&h),
        "the outcome of a closed owner's lookup is thrown away"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_for_a_closed_owner_is_refused_until_it_is_forgotten() {
    let h = harness();
    h.table.close_owner(SessionId(1));

    let refused = h
        .table
        .start(immediate(Kind::Sleep, Outcome::Slept), None, SESSION_ONE);
    assert_eq!(refused, Err(StartRefusal::ViewClosed));
    assert_eq!(h.table.open_requests(), 0, "nothing was added");
    assert!(
        h.table
            .start(immediate(Kind::Sleep, Outcome::Slept), None, SESSION_TWO)
            .is_ok(),
        "another session is not affected"
    );
    assert_eq!(h.table.closed_owners(), 1);

    h.table.forget_owner(SessionId(1));
    assert_eq!(h.table.closed_owners(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_completion_names_its_owner() {
    let h = harness();
    let id = h
        .table
        .start(immediate(Kind::Http, body_of(1)), None, SESSION_TWO)
        .expect("starts");

    let completion = next(&h.completions);

    assert_eq!((completion.id, completion.owner), (id, SESSION_TWO));
}

// ─── what a call may do ──────────────────────────────

#[test]
fn requests_may_be_started_only_in_enable_update_search_and_the_calls_of_a_view() {
    let starting: Vec<GuestExport> = [
        GuestExport::Enable,
        GuestExport::Disable,
        GuestExport::Search,
        GuestExport::QueryDescribe,
        GuestExport::GadgetEventsUpdate,
        GuestExport::GadgetEventsStats,
        GuestExport::UiDescribe,
        GuestExport::UiOpen,
        GuestExport::UiUpdate,
        GuestExport::UiClose,
    ]
    .into_iter()
    .filter(|export| RequestAccess::of(*export).start)
    .collect();

    assert_eq!(
        starting,
        vec![
            GuestExport::Enable,
            GuestExport::Search,
            GuestExport::GadgetEventsUpdate,
            GuestExport::UiOpen,
            GuestExport::UiUpdate
        ]
    );
}

#[test]
fn stats_may_take_and_cancel_and_describe_disable_and_close_may_only_cancel() {
    assert_eq!(
        RequestAccess::of(GuestExport::GadgetEventsStats),
        RequestAccess {
            start: false,
            take: true,
            cancel: true
        }
    );
    for export in [
        GuestExport::QueryDescribe,
        GuestExport::Disable,
        GuestExport::UiDescribe,
        GuestExport::UiClose,
    ] {
        assert_eq!(
            RequestAccess::of(export),
            RequestAccess {
                start: false,
                take: false,
                cancel: true
            },
            "{export:?}"
        );
    }
}

#[test]
fn a_views_open_and_update_start_take_and_cancel() {
    for export in [GuestExport::UiOpen, GuestExport::UiUpdate] {
        assert_eq!(
            RequestAccess::of(export),
            RequestAccess {
                start: true,
                take: true,
                cancel: true
            },
            "{export:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn is_done_looks_without_marking_the_delivery() {
    let h = harness();
    let id = h
        .table
        .start(
            immediate(Kind::Metadata, pending_lookup()),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");
    next(&h.completions);

    assert!(h.table.is_done(id));
    h.table.end_call();

    assert!(h.table.is_done(id), "looking is no delivery");
    h.table.take(id, Kind::Metadata).expect("taken");
    assert!(!h.table.is_done(id));
}

// ─── picks ───────────────────────────────────────────

fn cancelled_pick() -> Outcome {
    Outcome::Pick(Ok(None))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pick_takes_no_network_permit_and_runs_while_the_network_is_full() {
    let h = harness();
    let mut probes = Vec::new();
    for _ in 0..MAX_RUNNING_NETWORK_REQUESTS {
        let (work, probe) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(work, None, RequestOwner::Gadget)
            .expect("starts");
        probes.push(probe);
    }
    for probe in &probes {
        probe.wait_started();
    }
    assert_eq!(h.table.free_permits(), 0, "the network is full");

    let (work, pick) = gated(Kind::Pick, Stop::Drop);
    h.table
        .start(work, None, RequestOwner::Gadget)
        .expect("a pick is no network request");

    pick.wait_started();
    assert_eq!(h.table.free_permits(), 0, "the pick took none");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_pick_does_not_count_against_the_network_limit() {
    let h = harness();
    let (work, _pick) = gated(Kind::Pick, Stop::Drop);
    h.table
        .start(work, None, RequestOwner::Gadget)
        .expect("starts");
    let mut probes = Vec::new();

    for n in 1..=MAX_RUNNING_NETWORK_REQUESTS + MAX_WAITING_NETWORK_REQUESTS {
        let (work, probe) = gated(Kind::Http, Stop::Drop);
        h.table
            .start(work, None, RequestOwner::Gadget)
            .unwrap_or_else(|e| panic!("request {n} is refused: {e}"));
        probes.push(probe);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_finished_pick_is_taken_once_and_only_as_a_pick() {
    let h = harness();
    let id = hold(&h, immediate(Kind::Pick, cancelled_pick()));

    assert!(
        h.table.take(id, Kind::Http).is_none(),
        "not an http request"
    );
    assert!(matches!(
        h.table.take(id, Kind::Pick),
        Some(Outcome::Pick(Ok(None)))
    ));
    assert!(h.table.take(id, Kind::Pick).is_none(), "taken once");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_finished_pick_holds_no_bytes_against_the_cap() {
    let h = harness();
    let first = hold(&h, immediate(Kind::Http, body_of(30 << 20)));

    let pick = hold(&h, immediate(Kind::Pick, cancelled_pick()));

    assert!(matches!(
        h.table.take(pick, Kind::Pick),
        Some(Outcome::Pick(Ok(None)))
    ));
    assert!(h.table.take(first, Kind::Http).is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pick_completion_carries_no_stamp_since_a_person_took_the_time() {
    let h = harness();
    let stamp = stamp_at(&h.clock, 7);
    let id = h
        .table
        .start(
            immediate(Kind::Pick, cancelled_pick()),
            Some(stamp),
            RequestOwner::Gadget,
        )
        .expect("starts");

    assert_eq!(
        next(&h.completions),
        Completion {
            id,
            owner: RequestOwner::Gadget,
            stamp: None
        }
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_a_waiting_pick_ends_its_work_and_frees_the_entry() {
    let h = harness();
    let (work, pick) = gated(Kind::Pick, Stop::Drop);
    let id = h
        .table
        .start(work, None, RequestOwner::Gadget)
        .expect("starts");
    pick.wait_started();

    h.table.cancel(id);

    pick.wait_ended();
    assert_eq!(h.table.open_requests(), 0);
}

// ─── transformations ─────────────────────────────────

fn picture_of(bytes: usize) -> Outcome {
    Outcome::Transform(Ok(Transformed {
        // Zeroed memory that nothing writes to costs no pages, however long.
        bytes: vec![0; bytes],
        size: ImageSize {
            width: 1,
            height: 1,
        },
    }))
}

/// Starts a transformation whose result is `outcome` and waits until the
/// table holds it.
fn transformed(h: &Harness, outcome: Outcome, owner: RequestOwner) -> RequestId {
    let id = h
        .table
        .start(immediate(Kind::Transform, outcome), None, owner)
        .expect("starts");
    next(&h.completions);
    id
}

#[tokio::test(flavor = "multi_thread")]
async fn a_gadget_has_at_most_eight_transformations_taken_ones_aside() {
    let h = harness();
    let first = transformed(&h, picture_of(1), RequestOwner::Gadget);
    for _ in 0..7 {
        transformed(&h, picture_of(1), SESSION_ONE);
    }

    let refused = h
        .table
        .start(immediate(Kind::Transform, picture_of(1)), None, SESSION_TWO);
    assert_eq!(
        refused.expect_err("8 is the limit"),
        StartRefusal::TooManyTransforms
    );

    h.table.take(first, Kind::Transform).expect("taken");
    transformed(&h, picture_of(1), SESSION_TWO);
}

#[tokio::test(flavor = "multi_thread")]
async fn untaken_pictures_have_a_bound_of_their_own() {
    const BOUND: usize = 512 * 1024 * 1024;
    let h = harness();
    let other = h
        .table
        .start(
            immediate(Kind::Http, body_of(20 * 1024 * 1024)),
            None,
            RequestOwner::Gadget,
        )
        .expect("starts");
    next(&h.completions);
    let fits = transformed(&h, picture_of(BOUND), RequestOwner::Gadget);
    let past = transformed(&h, picture_of(1), RequestOwner::Gadget);

    assert!(matches!(
        h.table.take(other, Kind::Http),
        Some(Outcome::Http(Ok(_)))
    ));
    assert!(matches!(
        h.table.take(fits, Kind::Transform),
        Some(Outcome::Transform(Ok(_)))
    ));
    match h.table.take(past, Kind::Transform) {
        Some(Outcome::Transform(Err(ImageError::Other(message)))) => {
            assert!(message.contains("512 MiB"), "{message}");
        }
        other => panic!("expected the over-cap error, got {other:?}"),
    }
    let next = transformed(&h, picture_of(BOUND), RequestOwner::Gadget);
    assert!(matches!(
        h.table.take(next, Kind::Transform),
        Some(Outcome::Transform(Ok(_)))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_completed_transformation_lends_its_stamp() {
    let h = harness();
    let stamp = stamp_at(&h.clock, 7);
    let id = h
        .table
        .start(
            immediate(Kind::Transform, picture_of(1)),
            Some(stamp),
            RequestOwner::Gadget,
        )
        .expect("starts");

    assert_eq!(
        next(&h.completions),
        Completion {
            id,
            owner: RequestOwner::Gadget,
            stamp: Some(stamp)
        }
    );
}
