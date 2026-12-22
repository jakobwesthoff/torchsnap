// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const LIMITS: ReadLimits = ReadLimits {
    idle: Duration::from_secs(5),
    total: Duration::from_secs(12),
    max_bytes: 100,
};

fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

#[test]
fn a_read_within_the_limits_passes() {
    let start = Instant::now();
    let mut budget = ReadBudget::start(&LIMITS, start);
    assert_eq!(
        budget.next_wait(start).expect("nothing waited yet"),
        seconds(5)
    );
    budget
        .on_chunk(60, start + seconds(1))
        .expect("60 bytes fit into 100");
    budget
        .on_chunk(40, start + seconds(2))
        .expect("100 bytes fit into 100");
}

#[test]
fn each_chunk_restarts_the_idle_wait() {
    let start = Instant::now();
    let mut budget = ReadBudget::start(&LIMITS, start);
    budget
        .on_chunk(1, start + seconds(4))
        .expect("one byte fits");
    assert_eq!(
        budget
            .next_wait(start + seconds(6))
            .expect("the chunk at 4 s restarted the idle wait"),
        seconds(3)
    );
}

#[test]
fn no_chunk_within_the_idle_wait_times_out() {
    let start = Instant::now();
    let budget = ReadBudget::start(&LIMITS, start);
    assert!(matches!(
        budget.next_wait(start + seconds(5)),
        Err(ReadFailure::TimedOut)
    ));
}

#[test]
fn steady_chunks_still_end_at_the_total_limit() {
    let start = Instant::now();
    let mut budget = ReadBudget::start(&LIMITS, start);
    for second in 1..=10 {
        budget
            .on_chunk(1, start + seconds(second))
            .expect("ten bytes fit");
    }
    assert_eq!(
        budget
            .next_wait(start + seconds(10))
            .expect("two seconds of the total are left"),
        seconds(2)
    );
    assert!(matches!(
        budget.next_wait(start + seconds(12)),
        Err(ReadFailure::TimedOut)
    ));
}

#[test]
fn one_byte_past_the_limit_is_too_large() {
    let start = Instant::now();
    let mut budget = ReadBudget::start(&LIMITS, start);
    budget.on_chunk(100, start).expect("the limit itself fits");
    assert!(matches!(
        budget.on_chunk(1, start),
        Err(ReadFailure::TooLarge { limit: 100 })
    ));
}

#[test]
fn the_bytes_left_shrink_with_each_chunk() {
    let start = Instant::now();
    let mut budget = ReadBudget::start(&LIMITS, start);
    assert_eq!(budget.remaining_bytes(), 100);
    budget.on_chunk(60, start).expect("60 bytes fit into 100");
    assert_eq!(budget.remaining_bytes(), 40);
    budget.on_chunk(40, start).expect("100 bytes fit into 100");
    assert_eq!(budget.remaining_bytes(), 0);
}

#[test]
fn limits_capped_by_a_near_deadline_end_there() {
    let now = Instant::now();
    let capped = LIMITS.capped_at(now + seconds(2), now);
    assert_eq!(capped.idle, seconds(2));
    assert_eq!(capped.total, seconds(2));
    assert_eq!(capped.max_bytes, 100);
}

#[test]
fn limits_capped_by_a_far_deadline_stay() {
    let now = Instant::now();
    let capped = LIMITS.capped_at(now + seconds(60), now);
    assert_eq!(capped.idle, seconds(5));
    assert_eq!(capped.total, seconds(12));
}

#[test]
fn limits_capped_by_a_passed_deadline_time_out_at_once() {
    let now = Instant::now();
    let capped = LIMITS.capped_at(now, now + seconds(1));
    let budget = ReadBudget::start(&capped, now + seconds(1));
    assert!(matches!(
        budget.next_wait(now + seconds(1)),
        Err(ReadFailure::TimedOut)
    ));
}
