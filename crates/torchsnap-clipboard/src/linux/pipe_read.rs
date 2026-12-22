// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading the pipes of one clipboard change within a read's limits. The
//! writer is another app, so a read never blocks without a deadline: the
//! pipes are polled before each read.

use crate::linux::limits::{ReadBudget, ReadFailure, ReadLimits};
use rustix::event::{PollFd, PollFlags, Timespec};
use std::io::{ErrorKind, Read};
use std::os::fd::AsFd;
use std::time::{Duration, Instant};

const CHUNK_BYTES: usize = 64 * 1024;

/// One pipe of [`read_all`] and how far its read got.
struct PipeRead<P> {
    pipe: P,
    budget: ReadBudget,
    data: Vec<u8>,
    /// Set once the pipe ended, failed or ran out of its budget.
    outcome: Option<Result<Vec<u8>, ReadFailure>>,
}

/// Everything the writer writes into each pipe until it closes it, in
/// the order of `pipes`. Each pipe has its own budget of `limits`.
///
/// The pipes are read at the same time. A source may serve the pipes of
/// a change in any order and blocks on a pipe whose buffer is full, so
/// reading one pipe after the other can wait on a pipe the source has
/// not reached while it waits on us: Firefox's Copy Image did that.
pub(crate) fn read_all<P: Read + AsFd>(
    pipes: Vec<P>,
    limits: &ReadLimits,
) -> Vec<Result<Vec<u8>, ReadFailure>> {
    let started = Instant::now();
    let mut reads: Vec<PipeRead<P>> = pipes
        .into_iter()
        .map(|pipe| PipeRead {
            pipe,
            budget: ReadBudget::start(limits, started),
            data: Vec::new(),
            outcome: None,
        })
        .collect();
    let mut chunk = vec![0; CHUNK_BYTES];
    loop {
        // The poll waits until the earliest deadline of the open pipes; a
        // pipe whose budget ran out has its outcome.
        let now = Instant::now();
        let mut wait: Option<Duration> = None;
        for read in reads.iter_mut().filter(|read| read.outcome.is_none()) {
            match read.budget.next_wait(now) {
                Ok(left) => wait = Some(wait.map_or(left, |shortest| shortest.min(left))),
                Err(failure) => read.outcome = Some(Err(failure)),
            }
        }
        let Some(wait) = wait else {
            break;
        };
        let open: Vec<usize> = (0..reads.len())
            .filter(|&index| reads[index].outcome.is_none())
            .collect();

        let timeout =
            Timespec::try_from(wait).expect("a read waits for seconds, which a timespec holds");
        let polled = {
            let mut descriptors: Vec<PollFd<'_>> = open
                .iter()
                .map(|&index| PollFd::new(&reads[index].pipe, PollFlags::IN))
                .collect();
            rustix::event::poll(&mut descriptors, Some(&timeout)).map(|_| {
                // A hang-up counts as readable: the read sees the end.
                let wanted = PollFlags::IN | PollFlags::HUP | PollFlags::ERR;
                descriptors
                    .iter()
                    .map(|descriptor| descriptor.revents().intersects(wanted))
                    .collect::<Vec<bool>>()
            })
        };
        let readable = match polled {
            Ok(readable) => readable,
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => {
                for &index in &open {
                    reads[index].outcome = Some(Err(ReadFailure::Pipe(error.into())));
                }
                break;
            }
        };

        for (&index, _) in open.iter().zip(readable).filter(|(_, readable)| *readable) {
            let read = &mut reads[index];
            match read.pipe.read(&mut chunk) {
                Ok(0) => read.outcome = Some(Ok(std::mem::take(&mut read.data))),
                Ok(count) => match read.budget.on_chunk(count, Instant::now()) {
                    Ok(()) => read.data.extend_from_slice(&chunk[..count]),
                    Err(failure) => read.outcome = Some(Err(failure)),
                },
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => read.outcome = Some(Err(ReadFailure::Pipe(error))),
            }
        }
    }
    reads
        .into_iter()
        .map(|read| {
            read.outcome
                .expect("the loop ends once every pipe has its outcome")
        })
        .collect()
}

#[cfg(test)]
#[path = "pipe_read_tests.rs"]
mod tests;
