// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, UNIX_EPOCH};

use super::*;

const THIRTY_MINUTES: Duration = Duration::from_secs(30 * 60);

fn at_ms(milliseconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(milliseconds)
}

fn ms_of(time: SystemTime) -> u128 {
    time.duration_since(UNIX_EPOCH)
        .expect("the test times lie after 1970")
        .as_millis()
}

/// The offset of a slot within its interval, in milliseconds.
fn offset_ms(interval: Duration, identity: &str) -> u128 {
    ms_of(next_run_of(interval, identity, UNIX_EPOCH)) % interval.as_millis()
}

#[test]
fn the_same_identity_gets_the_same_offset_on_every_call() {
    let first = next_run_of(THIRTY_MINUTES, "calculator/retention-cleanup", at_ms(5));
    let second = next_run_of(THIRTY_MINUTES, "calculator/retention-cleanup", at_ms(5));

    assert_eq!(first, second);
}

#[test]
fn the_offset_of_an_identity_is_pinned_across_versions_and_platforms() {
    // The hash is FNV-1a 64 with a splitmix64 finish, written out in this
    // crate. A change of these numbers moves every gadget's slot.
    assert_eq!(
        offset_ms(THIRTY_MINUTES, "calculator\0retention-cleanup"),
        PINNED_OFFSET_MS
    );
}

const PINNED_OFFSET_MS: u128 = 1_363_322;

#[test]
fn different_identities_spread_over_the_interval() {
    let mut offsets: Vec<u128> = (0..200)
        .map(|n| offset_ms(THIRTY_MINUTES, &format!("gadget-{n}\0retention")))
        .collect();
    offsets.sort_unstable();
    offsets.dedup();

    assert!(
        offsets.len() > 190,
        "{} distinct offsets of 200",
        offsets.len()
    );
    let tenth = THIRTY_MINUTES.as_millis() / 10;
    for decile in 0..10u128 {
        let inside = offsets
            .iter()
            .filter(|offset| **offset / tenth == decile)
            .count();
        assert!(inside >= 5, "decile {decile} holds {inside} of 200 offsets");
    }
}

#[test]
fn the_offset_stays_inside_the_interval() {
    for n in 0..500 {
        let interval = Duration::from_millis(1 + n * 7);
        let offset = offset_ms(interval, &format!("id-{n}"));
        assert!(offset < interval.as_millis(), "{offset} in {interval:?}");
    }
}

#[test]
fn the_next_slot_is_strictly_after_now_and_within_one_interval() {
    let offset = offset_ms(THIRTY_MINUTES, "a\0b");
    for now in [0u64, 1, 999_999, 1_800_000, 123_456_789_012] {
        let next = ms_of(next_run_of(THIRTY_MINUTES, "a\0b", at_ms(now)));
        assert!(next > u128::from(now), "{next} after {now}");
        assert!(next <= u128::from(now) + THIRTY_MINUTES.as_millis());
        assert_eq!(next % THIRTY_MINUTES.as_millis(), offset);
    }
}

#[test]
fn a_time_on_a_slot_gets_the_following_one() {
    let slot = next_run_of(THIRTY_MINUTES, "a\0b", at_ms(0));

    let after = next_run_of(THIRTY_MINUTES, "a\0b", slot);

    assert_eq!(after, slot + THIRTY_MINUTES);
}

#[test]
fn a_jump_forward_over_many_slots_lands_on_the_next_slot_after_the_jump() {
    let before = at_ms(10_000_000);
    let one_run = next_run_of(THIRTY_MINUTES, "a\0b", before);

    let after_sleep = before + Duration::from_secs(8 * 60 * 60);
    let next = next_run_of(THIRTY_MINUTES, "a\0b", after_sleep);

    assert!(one_run < after_sleep);
    assert!(next > after_sleep && next <= after_sleep + THIRTY_MINUTES);
}

#[test]
fn a_time_before_the_epoch_counts_as_the_epoch() {
    let before_epoch = UNIX_EPOCH - Duration::from_secs(5);

    assert_eq!(
        next_run_of(THIRTY_MINUTES, "a\0b", before_epoch),
        next_run_of(THIRTY_MINUTES, "a\0b", UNIX_EPOCH)
    );
}

#[test]
fn an_interval_of_zero_is_read_as_one_millisecond() {
    let next = next_run_of(Duration::ZERO, "a\0b", at_ms(40));

    assert_eq!(ms_of(next), 41);
}

#[test]
fn the_first_run_after_start_lies_between_one_and_ten_minutes() {
    for n in 0..200 {
        let start = at_ms(1_000_000);
        let first = first_run_after_start_of(THIRTY_MINUTES, &format!("g{n}\0t"), start);
        let wait = first
            .duration_since(start)
            .expect("the run lies after the start");
        assert!(wait >= Duration::from_secs(60), "{wait:?}");
        assert!(wait < Duration::from_secs(600), "{wait:?}");
    }
}

#[test]
fn the_first_runs_after_start_spread_over_the_window() {
    let start = at_ms(0);
    let mut waits: Vec<u128> = (0..200)
        .map(|n| {
            ms_of(first_run_after_start_of(
                THIRTY_MINUTES,
                &format!("g{n}\0t"),
                start,
            ))
        })
        .collect();
    waits.sort_unstable();
    waits.dedup();

    assert!(waits.len() > 190);
}

#[test]
fn the_first_run_after_start_does_not_depend_on_the_slot_offset() {
    let start = at_ms(0);

    let first = ms_of(first_run_after_start_of(THIRTY_MINUTES, "a\0b", start));

    assert_ne!(
        first % THIRTY_MINUTES.as_millis(),
        offset_ms(THIRTY_MINUTES, "a\0b")
    );
}

#[test]
fn the_window_is_clamped_to_an_interval_shorter_than_ten_minutes() {
    let interval = Duration::from_secs(5 * 60);
    for n in 0..100 {
        let wait = first_run_after_start_of(interval, &format!("g{n}\0t"), at_ms(0))
            .duration_since(UNIX_EPOCH)
            .expect("after the epoch");
        assert!(
            wait >= Duration::from_secs(60) && wait <= interval,
            "{wait:?}"
        );
    }
}

#[test]
fn an_interval_shorter_than_a_minute_runs_its_first_run_after_one_interval() {
    let interval = Duration::from_secs(20);

    let first = first_run_after_start_of(interval, "g\0t", at_ms(0));

    assert_eq!(first, UNIX_EPOCH + interval);
}

// =========================================================
// The service
// =========================================================

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn counting_job() -> (
    Arc<AtomicUsize>,
    impl Fn() -> AfterRun + Send + Sync + 'static,
) {
    let runs = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&runs);
    (runs, move || {
        counted.fetch_add(1, Ordering::SeqCst);
        AfterRun::Again
    })
}

fn spread() -> Placement {
    Placement::Spread {
        soon_after_start: false,
    }
}

fn service(time: &Arc<ManualTime>) -> RecurringWork {
    RecurringWork::new(Arc::clone(time) as Arc<dyn Timers>)
}

/// The time from `time`'s wall clock to the next slot of `identity`.
fn wait_to_slot(time: &ManualTime, identity: &str) -> Duration {
    next_run_of(THIRTY_MINUTES, identity, time.wall_now())
        .duration_since(time.wall_now())
        .expect("a slot lies ahead")
}

#[test]
fn a_spread_job_runs_at_its_slot_and_then_once_an_interval() {
    let time = ManualTime::at_epoch_plus(1_000_000);
    let (runs, job) = counting_job();
    let wait = wait_to_slot(&time, "\0cleanup");
    let _run = service(&time).register("cleanup", THIRTY_MINUTES, spread(), job);

    time.advance(wait - Duration::from_millis(1));
    assert_eq!(runs.load(Ordering::SeqCst), 0, "not before the slot");
    time.advance(Duration::from_millis(1));
    assert_eq!(runs.load(Ordering::SeqCst), 1, "at the slot");
    time.advance(THIRTY_MINUTES);
    assert_eq!(runs.load(Ordering::SeqCst), 2, "one interval later");
}

#[test]
fn a_spread_job_waits_in_hops_so_that_a_sleep_is_noticed() {
    let time = ManualTime::at_epoch_plus(1_000_000);
    let (_runs, job) = counting_job();
    let _run = service(&time).register("cleanup", THIRTY_MINUTES, spread(), job);

    assert!(
        time.delays()
            .iter()
            .all(|hop| *hop <= Duration::from_secs(60))
    );
}

#[test]
fn a_spread_job_after_a_sleep_over_many_slots_runs_once_at_the_next_slot() {
    let time = ManualTime::at_epoch_plus(1_000_000);
    let (runs, job) = counting_job();
    let _run = service(&time).register("cleanup", THIRTY_MINUTES, spread(), job);

    time.sleep_through(Duration::from_secs(8 * 60 * 60));
    time.advance(Duration::from_secs(60));

    assert_eq!(
        runs.load(Ordering::SeqCst),
        1,
        "the missed slots do not add up"
    );
    time.advance(Duration::from_secs(60));
    assert_eq!(runs.load(Ordering::SeqCst), 1, "and no burst follows");
    let next = wait_to_slot(&time, "\0cleanup");
    time.advance(next);
    assert_eq!(
        runs.load(Ordering::SeqCst),
        2,
        "the next slot after the wake"
    );
}

#[test]
fn a_wall_clock_set_back_by_more_than_an_interval_does_not_stall_the_job() {
    let time = ManualTime::at_epoch_plus(10_000_000);
    let (runs, job) = counting_job();
    let _run = service(&time).register("cleanup", THIRTY_MINUTES, spread(), job);

    time.set_wall(UNIX_EPOCH + Duration::from_secs(10_000_000 - 6 * 60 * 60));
    time.advance(Duration::from_secs(60));
    let next = wait_to_slot(&time, "\0cleanup");
    time.advance(next);

    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[test]
fn an_exact_job_runs_one_interval_after_it_was_registered() {
    let time = ManualTime::at_epoch_plus(1_000_000);
    let (runs, job) = counting_job();
    let _run = service(&time).register("clock", Duration::from_secs(1), Placement::Exactly, job);

    time.advance(Duration::from_millis(999));
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    time.advance(Duration::from_millis(1));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    time.advance(Duration::from_secs(3));
    assert_eq!(runs.load(Ordering::SeqCst), 4);
}

#[test]
fn an_exact_job_ignores_a_jump_of_the_wall_clock() {
    let time = ManualTime::at_epoch_plus(1_000_000);
    let (runs, job) = counting_job();
    let _run = service(&time).register("clock", Duration::from_secs(1), Placement::Exactly, job);

    time.set_wall(UNIX_EPOCH + Duration::from_secs(5));
    time.advance(Duration::from_secs(2));

    assert_eq!(runs.load(Ordering::SeqCst), 2);
}

#[test]
fn a_job_soon_after_start_runs_in_the_window_and_then_on_its_slots() {
    let time = ManualTime::at_epoch_plus(1_000_000);
    let (runs, job) = counting_job();
    let placement = Placement::Spread {
        soon_after_start: true,
    };
    let _run = service(&time).register("cleanup", THIRTY_MINUTES, placement, job);

    time.advance(Duration::from_secs(59));
    assert_eq!(
        runs.load(Ordering::SeqCst),
        0,
        "not within the first minute"
    );
    time.advance(Duration::from_secs(10 * 60 - 59));
    assert!(runs.load(Ordering::SeqCst) >= 1, "within ten minutes");
    let before_slots = runs.load(Ordering::SeqCst);
    time.advance(THIRTY_MINUTES);
    assert!(
        runs.load(Ordering::SeqCst) > before_slots,
        "the slots follow"
    );
}

#[test]
fn two_owners_with_the_same_name_run_at_different_slots() {
    let time = ManualTime::at_epoch_plus(0);
    let work = service(&time);

    let first = next_run_of(
        THIRTY_MINUTES,
        &format!("{}\0{}", "calculator", "cleanup"),
        time.wall_now(),
    );
    let second = next_run_of(
        THIRTY_MINUTES,
        &format!("{}\0{}", "template", "cleanup"),
        time.wall_now(),
    );
    assert_ne!(first, second, "the identities differ");

    let (runs_first, job_first) = counting_job();
    let (runs_second, job_second) = counting_job();
    let _a = work
        .owned_by("calculator")
        .register("cleanup", THIRTY_MINUTES, spread(), job_first);
    let _b = work
        .owned_by("template")
        .register("cleanup", THIRTY_MINUTES, spread(), job_second);
    let (early, late) = if first < second {
        (&runs_first, &runs_second)
    } else {
        (&runs_second, &runs_first)
    };
    let early_wait = first
        .min(second)
        .duration_since(time.wall_now())
        .expect("ahead");

    time.advance(early_wait);

    assert_eq!(early.load(Ordering::SeqCst), 1);
    assert_eq!(late.load(Ordering::SeqCst), 0);
}

#[test]
fn dropping_the_handle_ends_the_work_and_cancels_the_armed_fire() {
    let time = ManualTime::at_epoch_plus(1_000_000);
    let (runs, job) = counting_job();
    let run = service(&time).register("cleanup", THIRTY_MINUTES, spread(), job);

    drop(run);
    time.advance(THIRTY_MINUTES * 3);

    assert_eq!(runs.load(Ordering::SeqCst), 0);
    assert_eq!(time.armed_live(), 0);
    assert_eq!(time.cancelled(), vec![true]);
}

#[test]
fn a_fire_that_was_scheduled_before_the_drop_does_nothing_and_arms_nothing() {
    let time = ManualTime::at_epoch_plus(1_000_000);
    let (runs, job) = counting_job();
    let run = service(&time).register("clock", Duration::from_secs(1), Placement::Exactly, job);
    drop(run);

    time.fire_all();

    assert_eq!(runs.load(Ordering::SeqCst), 0);
    assert_eq!(time.armed(), 0);
}

#[test]
fn a_job_that_says_stop_ends_the_work() {
    let time = ManualTime::at_epoch_plus(1_000_000);
    let runs = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&runs);
    let _run = service(&time).register(
        "clock",
        Duration::from_secs(1),
        Placement::Exactly,
        move || {
            counted.fetch_add(1, Ordering::SeqCst);
            AfterRun::Stop
        },
    );

    time.advance(Duration::from_secs(5));

    assert_eq!(runs.load(Ordering::SeqCst), 1);
    assert_eq!(time.armed(), 0, "nothing is armed after the stop");
}

#[test]
fn a_host_job_runs_soon_after_start_without_asking_for_a_result() {
    let time = ManualTime::at_epoch_plus(1_000_000);
    let runs = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&runs);
    let _run = service(&time).register_host_job("retention", THIRTY_MINUTES, move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });

    time.advance(Duration::from_secs(10 * 60));

    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[test]
fn a_handle_stored_after_a_stop_is_cancelled_at_once() {
    // A stop that lands between the arming and the storing of the handle
    // finds no handle to cancel, so the store has to do it.
    let time = ManualTime::at_epoch_plus(1_000_000);
    let run = Arc::new(Run {
        timers: Arc::clone(&time) as Arc<dyn Timers>,
        identity: "\0clock".to_owned(),
        interval: Duration::from_secs(1),
        job: Box::new(|| AfterRun::Again),
        stopped: AtomicBool::new(true),
        armed: Mutex::new(None),
    });
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancelled);

    run.hold(TimerCancel::new(move || flag.store(true, Ordering::SeqCst)));

    assert!(cancelled.load(Ordering::SeqCst));
    assert!(run.armed.lock().expect("never poisoned").is_none());
}

#[test]
fn a_host_job_goes_through_the_blocking_seam_and_a_gadget_timer_does_not() {
    let time = ManualTime::at_epoch_plus(1_000_000);
    let (runs, job) = counting_job();
    let host_runs = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&host_runs);
    let work = service(&time);
    let _timer = work.register("tick", Duration::from_secs(1), Placement::Exactly, job);
    let _host = work.register_host_job("cleanup", THIRTY_MINUTES, move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });

    time.advance(Duration::from_secs(10 * 60));

    let ran = host_runs.load(Ordering::SeqCst);
    assert!(ran >= 1, "the host job ran");
    assert_eq!(
        time.blocking_runs(),
        ran,
        "each run went through run_blocking"
    );
    assert_eq!(runs.load(Ordering::SeqCst), 600, "the timer ran inline");
}

#[test]
fn a_blocking_host_job_does_not_hold_back_the_next_slot() {
    // The timers hand the job to a pool and return at once, so the next slot
    // is armed by the timer thread while the job may still run.
    struct DeferringTimers(Arc<ManualTime>, Mutex<Vec<Box<dyn FnOnce() + Send>>>);
    impl Timers for DeferringTimers {
        fn after(&self, delay: Duration, job: Box<dyn FnOnce() + Send>) -> TimerCancel {
            self.0.after(delay, job)
        }
        fn wall_now(&self) -> SystemTime {
            self.0.wall_now()
        }
        fn run_blocking(&self, job: Box<dyn FnOnce() + Send>) {
            self.1.lock().expect("never poisoned").push(job);
        }
    }
    let time = ManualTime::at_epoch_plus(1_000_000);
    let timers = Arc::new(DeferringTimers(Arc::clone(&time), Mutex::new(Vec::new())));
    let runs = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&runs);
    let _host = RecurringWork::new(Arc::clone(&timers) as Arc<dyn Timers>).register_host_job(
        "cleanup",
        THIRTY_MINUTES,
        move || {
            counted.fetch_add(1, Ordering::SeqCst);
        },
    );

    time.advance(THIRTY_MINUTES * 2);
    assert_eq!(runs.load(Ordering::SeqCst), 0, "no job ran yet");
    let waiting = std::mem::take(&mut *timers.1.lock().expect("never poisoned"));
    assert!(
        waiting.len() >= 2,
        "a slot came while the first job still waited"
    );
    for job in waiting {
        job();
    }
    assert!(
        runs.load(Ordering::SeqCst) >= 2,
        "overlapping runs both ran"
    );
}
