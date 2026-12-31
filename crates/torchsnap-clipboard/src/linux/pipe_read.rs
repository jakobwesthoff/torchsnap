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
enum PipeRead<P> {
    Open {
        pipe: P,
        budget: ReadBudget,
        data: Vec<u8>,
    },
    /// The pipe ended, failed or ran out of its budget. It is closed with
    /// that, so a writer blocked on its full buffer gets `EPIPE` and goes
    /// on to the next pipe: a source that serves its pipes one after
    /// another would wait on it, and the later pipes would time out.
    Ended(Result<Vec<u8>, ReadFailure>),
}

impl<P: Read> PipeRead<P> {
    fn is_open(&self) -> bool {
        matches!(self, PipeRead::Open { .. })
    }

    /// The bytes this pipe holds for its caller.
    fn held_bytes(&self) -> usize {
        match self {
            PipeRead::Open { data, .. } | PipeRead::Ended(Ok(data)) => data.len(),
            PipeRead::Ended(Err(_)) => 0,
        }
    }

    /// Reads what the writer has written so far into an open pipe. True
    /// when a chunk arrived.
    fn read_some(&mut self, chunk: &mut [u8], now: &dyn Fn() -> Instant) -> bool {
        let PipeRead::Open { pipe, budget, data } = self else {
            return false;
        };
        let mut arrived = false;
        let ended = match pipe.read(chunk) {
            Ok(0) => Some(Ok(std::mem::take(data))),
            Ok(count) => match budget.on_chunk(count, now()) {
                Ok(()) => {
                    data.extend_from_slice(&chunk[..count]);
                    arrived = true;
                    None
                }
                Err(failure) => Some(Err(failure)),
            },
            Err(error) if error.kind() == ErrorKind::Interrupted => None,
            Err(error) => Some(Err(ReadFailure::Pipe(error))),
        };
        if let Some(outcome) = ended {
            *self = PipeRead::Ended(outcome);
        }
        arrived
    }
}

/// Gives up pipes from the end of the order until the others hold at most
/// `limit` bytes together. A pipe that gives up is closed, if it is still
/// open, and its bytes are freed.
fn keep_within<P: Read>(reads: &mut [PipeRead<P>], limit: usize) {
    let mut held: usize = reads.iter().map(PipeRead::held_bytes).sum();
    for read in reads.iter_mut().rev() {
        if held <= limit {
            break;
        }
        let bytes = read.held_bytes();
        if bytes > 0 {
            held -= bytes;
            *read = PipeRead::Ended(Err(ReadFailure::TooLarge { limit }));
        }
    }
}

/// Everything the writer writes into each pipe until it closes it, in
/// the order of `pipes`. `limits.max_bytes` bounds what the pipes hold
/// together, and past it the last pipes in the order give way.
///
/// The pipes are read at the same time. A source may serve the pipes of
/// a change in any order and blocks on a pipe whose buffer is full, so
/// reading one pipe after the other can wait on a pipe the source has
/// not reached while it waits on us: Firefox's Copy Image did that. A
/// source may as well serve them one after another, so a chunk on any
/// pipe restarts the idle wait of all.
pub(crate) fn read_all<P: Read + AsFd>(
    pipes: Vec<P>,
    limits: &ReadLimits,
) -> Vec<Result<Vec<u8>, ReadFailure>> {
    read_all_timed(pipes, limits, &Instant::now)
}

/// [`read_all`] with the time its limits are measured in.
fn read_all_timed<P: Read + AsFd>(
    pipes: Vec<P>,
    limits: &ReadLimits,
    now: &dyn Fn() -> Instant,
) -> Vec<Result<Vec<u8>, ReadFailure>> {
    let started = now();
    let mut reads: Vec<PipeRead<P>> = pipes
        .into_iter()
        .map(|pipe| PipeRead::Open {
            pipe,
            budget: ReadBudget::start(limits, started),
            data: Vec::new(),
        })
        .collect();
    let mut chunk = vec![0; CHUNK_BYTES];
    loop {
        // The poll waits until the earliest deadline of the open pipes; a
        // pipe whose budget ran out ends.
        let polled_at = now();
        let mut wait: Option<Duration> = None;
        for read in &mut reads {
            let PipeRead::Open { budget, .. } = read else {
                continue;
            };
            match budget.next_wait(polled_at) {
                Ok(left) => wait = Some(wait.map_or(left, |shortest| shortest.min(left))),
                Err(failure) => *read = PipeRead::Ended(Err(failure)),
            }
        }
        let Some(wait) = wait else {
            break;
        };
        let open: Vec<usize> = (0..reads.len())
            .filter(|&index| reads[index].is_open())
            .collect();

        let timeout =
            Timespec::try_from(wait).expect("a read waits for seconds, which a timespec holds");
        let polled = {
            // One descriptor per open pipe, in the order of `open`.
            let mut descriptors: Vec<PollFd<'_>> = reads
                .iter()
                .filter_map(|read| match read {
                    PipeRead::Open { pipe, .. } => Some(PollFd::new(pipe, PollFlags::IN)),
                    PipeRead::Ended(_) => None,
                })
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
                    reads[index] = PipeRead::Ended(Err(ReadFailure::Pipe(error.into())));
                }
                break;
            }
        };

        let mut arrived = false;
        for (&index, _) in open.iter().zip(readable).filter(|(_, readable)| *readable) {
            arrived |= reads[index].read_some(&mut chunk, now);
        }
        if arrived {
            let arrived_at = now();
            for read in &mut reads {
                if let PipeRead::Open { budget, .. } = read {
                    budget.restart_idle(arrived_at);
                }
            }
            keep_within(&mut reads, limits.max_bytes);
        }
    }
    reads
        .into_iter()
        .map(|read| match read {
            PipeRead::Ended(outcome) => outcome,
            PipeRead::Open { .. } => {
                unreachable!("the loop ends once every pipe has its outcome")
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "pipe_read_tests.rs"]
mod tests;
