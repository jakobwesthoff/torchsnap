// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading a pipe within a read's limits. The writer is another app, so
//! a read never blocks without a deadline: the pipe is polled before each
//! read.

use crate::linux::limits::{ReadBudget, ReadFailure, ReadLimits};
use rustix::event::{PollFd, PollFlags, Timespec};
use std::io::{ErrorKind, Read};
use std::os::fd::AsFd;
use std::time::Instant;

const CHUNK_BYTES: usize = 64 * 1024;

/// Everything the writer writes until it closes the pipe.
pub(crate) fn read(
    mut pipe: impl Read + AsFd,
    limits: &ReadLimits,
) -> Result<Vec<u8>, ReadFailure> {
    let mut budget = ReadBudget::start(limits, Instant::now());
    let mut data = Vec::new();
    let mut chunk = vec![0; CHUNK_BYTES];
    loop {
        let wait = budget.next_wait(Instant::now())?;
        let timeout =
            Timespec::try_from(wait).expect("a read waits for seconds, which a timespec holds");
        let ready = {
            let mut descriptors = [PollFd::new(&pipe, PollFlags::IN)];
            rustix::event::poll(&mut descriptors, Some(&timeout))
        };
        match ready {
            // Nothing within the wait: `next_wait` decides whether the
            // read timed out.
            Ok(0) => continue,
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(ReadFailure::Pipe(error.into())),
        }
        match pipe.read(&mut chunk) {
            Ok(0) => return Ok(data),
            Ok(count) => {
                budget.on_chunk(count, Instant::now())?;
                data.extend_from_slice(&chunk[..count]);
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(ReadFailure::Pipe(error)),
        }
    }
}

#[cfg(test)]
#[path = "pipe_read_tests.rs"]
mod tests;
