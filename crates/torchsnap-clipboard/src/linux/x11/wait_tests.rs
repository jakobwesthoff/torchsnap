// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn soon() -> Option<Instant> {
    Some(Instant::now() + Duration::from_millis(20))
}

#[test]
fn a_byte_on_either_descriptor_is_seen() {
    let (first_read, mut first_write) = UnixStream::pair().expect("the test makes a socket pair");
    let (second_read, mut second_write) = UnixStream::pair().expect("the test makes a socket pair");

    first_write.write_all(&[1]).expect("the pair takes a byte");
    assert_eq!(
        poll_readable(first_read.as_fd(), second_read.as_fd(), None).expect("the poll succeeds"),
        Readable {
            first: true,
            second: false
        }
    );

    let (first_read, _first_write) = UnixStream::pair().expect("the test makes a socket pair");
    second_write.write_all(&[1]).expect("the pair takes a byte");
    assert_eq!(
        poll_readable(first_read.as_fd(), second_read.as_fd(), None).expect("the poll succeeds"),
        Readable {
            first: false,
            second: true
        }
    );
}

/// The watch thread's stop: a byte nobody reads keeps every later poll
/// readable.
#[test]
fn an_unread_byte_stays_readable_for_every_later_poll() {
    let (wake, waker) = wake_pair().expect("the test makes a wake");
    let (other, _other_write) = UnixStream::pair().expect("the test makes a socket pair");
    waker.wake();
    for _ in 0..3 {
        assert!(
            poll_readable(other.as_fd(), wake.socket.as_fd(), soon())
                .expect("the poll succeeds")
                .second
        );
    }
}

#[test]
fn nothing_written_times_out_at_the_deadline() {
    let (first, _first_write) = UnixStream::pair().expect("the test makes a socket pair");
    let (second, _second_write) = UnixStream::pair().expect("the test makes a socket pair");
    let deadline = Instant::now() + Duration::from_millis(30);
    assert_eq!(
        poll_readable(first.as_fd(), second.as_fd(), Some(deadline)).expect("the poll succeeds"),
        Readable::default()
    );
    assert!(Instant::now() >= deadline);
}

#[test]
fn a_wake_during_a_wait_ends_it() {
    let (wake, waker) = wake_pair().expect("the test makes a wake");
    let started = Instant::now();
    let waking = std::thread::spawn(move || waker.wake());
    assert!(
        wake.woken_within(Duration::from_secs(10))
            .expect("the poll succeeds")
    );
    assert!(started.elapsed() < Duration::from_secs(10));
    waking.join().expect("the wake returns");
}

#[test]
fn a_wake_that_nobody_rings_reports_no_wake() {
    let (wake, _waker) = wake_pair().expect("the test makes a wake");
    assert!(
        !wake
            .woken_within(Duration::from_millis(20))
            .expect("the poll succeeds")
    );
}

/// The owner thread's doorbell: after a drain the wake is quiet until the
/// next ring.
#[test]
fn a_drained_wake_is_quiet_until_the_next_ring() {
    let (wake, waker) = wake_pair().expect("the test makes a wake");
    waker.wake();
    waker.wake();
    wake.drain().expect("the drain reads the rings");
    assert!(
        !wake
            .woken_within(Duration::from_millis(20))
            .expect("the poll succeeds")
    );
    waker.wake();
    assert!(
        wake.woken_within(Duration::from_secs(10))
            .expect("the poll succeeds")
    );
}
