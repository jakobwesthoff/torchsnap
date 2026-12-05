// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Gate`: a door that a blocking fake waits at until the test opens it.
//!
//! A fake port that stands for a decoder which never returns calls
//! [`Gate::pass`]. The test learns that a call arrived from the receiver
//! of [`Gate::new`] and lets the calls go with [`Gate::open`].

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// The longest a call waits when the test never opens the gate, so a
/// forgotten gate ends the test binary instead of hanging it.
pub const GATE_LIMIT: Duration = Duration::from_secs(30);

pub struct Gate {
    open: Mutex<bool>,
    changed: Condvar,
    entered: Mutex<Sender<()>>,
}

impl Gate {
    /// A closed gate and the [`Arrivals`] that count the calls that reached
    /// it.
    pub fn new() -> (Arc<Self>, Arrivals) {
        let (entered, arrivals) = channel();
        let gate = Arc::new(Self {
            open: Mutex::new(false),
            changed: Condvar::new(),
            entered: Mutex::new(entered),
        });
        (gate, Arrivals(arrivals))
    }

    /// Reports the call and blocks until the gate is open or
    /// [`GATE_LIMIT`] passed.
    pub fn pass(&self) {
        torchsnap_core::best_effort::discard(
            self.entered
                .lock()
                .expect("entered is never held across a panic")
                .send(()),
            "the test may be over",
        );
        let deadline = Instant::now() + GATE_LIMIT;
        let mut open = self.open.lock().expect("open is never held across a panic");
        while !*open {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return;
            };
            open = self
                .changed
                .wait_timeout(open, left)
                .expect("open is never held across a panic")
                .0;
        }
    }

    /// Lets every call through, now and later.
    pub fn open(&self) {
        *self.open.lock().expect("open is never held across a panic") = true;
        self.changed.notify_all();
    }
}

/// The calls that reached a [`Gate`].
pub struct Arrivals(Receiver<()>);

impl Arrivals {
    /// Blocks the test thread until `count` more calls reached the gate.
    /// Panics after [`GATE_LIMIT`] so a call that never comes ends the test
    /// instead of hanging it.
    #[expect(
        clippy::disallowed_methods,
        reason = "the test thread waits for pool threads, which no GPUI executor drives"
    )]
    pub fn wait(&self, count: usize) {
        for _ in 0..count {
            self.0
                .recv_timeout(GATE_LIMIT)
                .expect("a call reaches the gate");
        }
    }
}
