// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Every wait of the X11 code: for an event of the connection, for a
//! byte on the wake socket, or for a deadline. `clippy.toml` bans
//! `thread::sleep` and the blocking channel receives, so a thread that
//! waits polls two descriptors instead.

use rustix::event::{PollFd, PollFlags, Timespec};
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::errors::ConnectionError;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

/// What ended a [`wait`].
pub(crate) enum Woken {
    Event(Event),
    Wake,
    TimedOut,
}

/// The end of a socket pair a thread waits on. The other end, a
/// [`Waker`], writes one byte to wake it.
///
/// Nothing reads the watch thread's wake, so once its stop byte is
/// written every later wait returns [`Woken::Wake`]: a stop that arrives
/// while a capture or a read runs is seen there too. The owner thread's
/// wake is a doorbell for its command queue, drained on each ring.
pub(crate) struct Wake {
    socket: UnixStream,
}

/// Writes the byte that wakes a [`Wake`]. Rust ignores `SIGPIPE`, so a
/// write to a wake whose thread has ended only fails.
pub(crate) struct Waker {
    socket: UnixStream,
}

pub(crate) fn wake_pair() -> io::Result<(Wake, Waker)> {
    let (waiting, waking) = UnixStream::pair()?;
    Ok((Wake { socket: waiting }, Waker { socket: waking }))
}

impl Waker {
    pub(crate) fn wake(&self) {
        if let Err(error) = (&self.socket).write_all(&[1]) {
            log::debug!(reason:% = error; "Could not wake a clipboard thread, which ended already: {error}");
        }
    }
}

impl Wake {
    /// Reads every byte written so far, so the next wait blocks until
    /// the next ring.
    pub(crate) fn drain(&self) -> io::Result<()> {
        self.socket.set_nonblocking(true)?;
        let mut rings = [0; 64];
        loop {
            match (&self.socket).read(&mut rings) {
                // The waker is gone; it queued `Stop` before it went.
                Ok(0) => return Ok(()),
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }

    /// Whether the wake was written to within `timeout`.
    pub(crate) fn woken_within(&self, timeout: Duration) -> io::Result<bool> {
        let deadline = Instant::now() + timeout;
        let fd = self.socket.as_fd();
        loop {
            // One descriptor, passed as both.
            let readable = poll_readable(fd, fd, Some(deadline))?;
            if readable.second {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
        }
    }
}

/// Which of the two descriptors of [`poll_readable`] can be read.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Readable {
    pub(crate) first: bool,
    pub(crate) second: bool,
}

/// Polls two descriptors until one is readable or `deadline` passes. A
/// hang-up counts as readable: the read that follows sees it. An
/// interrupted poll returns with neither readable; the caller asks again.
pub(crate) fn poll_readable(
    first: BorrowedFd<'_>,
    second: BorrowedFd<'_>,
    deadline: Option<Instant>,
) -> io::Result<Readable> {
    let timeout = deadline.map(|deadline| {
        let left = deadline.saturating_duration_since(Instant::now());
        Timespec::try_from(left).expect("a wait lasts seconds, which a timespec holds")
    });
    let wanted = PollFlags::IN | PollFlags::HUP | PollFlags::ERR;
    let mut descriptors = [
        PollFd::from_borrowed_fd(first, PollFlags::IN),
        PollFd::from_borrowed_fd(second, PollFlags::IN),
    ];
    match rustix::event::poll(&mut descriptors, timeout.as_ref()) {
        Ok(_) => Ok(Readable {
            first: descriptors[0].revents().intersects(wanted),
            second: descriptors[1].revents().intersects(wanted),
        }),
        Err(rustix::io::Errno::INTR) => Ok(Readable::default()),
        Err(error) => Err(error.into()),
    }
}

/// Returns the next event of `connection`, a wake, or `TimedOut` at
/// `deadline`. x11rb keeps events it read along with replies in a buffer
/// the descriptor knows nothing of, so the buffer is drained before the
/// descriptor is polled; polling first would miss a buffered event.
pub(crate) fn wait(
    connection: &RustConnection,
    wake: &Wake,
    deadline: Option<Instant>,
) -> Result<Woken, ConnectionError> {
    loop {
        connection.flush()?;
        if let Some(event) = connection.poll_for_event()? {
            return Ok(Woken::Event(event));
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Ok(Woken::TimedOut);
        }
        let readable = poll_readable(connection.stream().as_fd(), wake.socket.as_fd(), deadline)?;
        if readable.second {
            return Ok(Woken::Wake);
        }
    }
}

#[cfg(test)]
#[path = "wait_tests.rs"]
mod tests;
