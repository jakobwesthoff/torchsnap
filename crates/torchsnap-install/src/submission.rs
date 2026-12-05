// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Entry points that feed the install queue: the settings picker and
//! drop zone, files the OS opens, and the command line.
//!
//! None of them opens a window. Showing the review is up to the
//! caller, which learns about new requests from `InstallQueue::subscribe`
//! (see `QueueArrival`) and from the `Submission` these functions return.

use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;

use super::intake::InstallOrigin;
use super::queue::{InstallQueue, InstallRequestId, Submitted};

/// Stage the archives of `ids` on worker threads. Each worker updates
/// its request and publishes the change itself.
pub fn process_in_background(queue: &Arc<InstallQueue>, ids: Vec<InstallRequestId>) {
    for id in ids {
        let queue = Arc::clone(queue);
        std::thread::spawn(move || queue.process(&id));
    }
}

/// What a submission from outside the settings window produced.
#[derive(Debug, Default)]
pub struct Submission {
    /// Requests queued now; they still need `process_in_background`.
    pub queued: Vec<InstallRequestId>,
    /// Archives held until the queue starts.
    pub buffered: usize,
}

impl Submission {
    /// True when nothing was an archive, so there is nothing to review.
    pub fn is_empty(&self) -> bool {
        self.queued.is_empty() && self.buffered == 0
    }

    fn record(&mut self, submitted: Submitted) {
        match submitted {
            Submitted::Queued(id) => self.queued.push(id),
            Submitted::Buffered => self.buffered += 1,
            Submitted::Ignored => {}
        }
    }
}

/// Queue every `.torchsnap` archive among `inputs`, the one intake all
/// entry points share. An input is a path or a `file://` URL; relative
/// paths resolve against `cwd`, and anything else is ignored by the
/// queue with a log line. `origin` is what the review shows as the
/// source of the request. The launcher's `OpenIntake` hands the
/// URLs of opened files and the arguments of a second launch to this.
pub fn submit_inputs<I>(
    queue: &InstallQueue,
    inputs: I,
    cwd: &Path,
    origin: InstallOrigin,
) -> Submission
where
    I: IntoIterator,
    I::Item: AsRef<OsStr>,
{
    let mut submission = Submission::default();
    for input in inputs {
        submission.record(queue.submit(input.as_ref(), cwd, origin));
    }
    submission
}

/// Queue the archives named on a command line. `args` starts with the
/// program name; arguments starting with `-` are flags, not files.
/// Relative paths resolve against `cwd`, the directory the command was
/// run in. On Linux and Windows this is how a file association hands
/// over the opened file.
pub fn submit_command_line(
    queue: &InstallQueue,
    args: impl IntoIterator<Item = std::ffi::OsString>,
    cwd: &Path,
) -> Submission {
    let files = args
        .into_iter()
        .skip(1)
        .filter(|arg| !arg.as_encoded_bytes().starts_with(b"-"));
    submit_inputs(queue, files, cwd, InstallOrigin::CommandLine)
}

/// Queue archives picked or dropped in the settings window and start
/// staging them. Paths from the settings window are absolute, so no
/// working directory applies.
pub fn submit_picked(queue: &Arc<InstallQueue>, paths: &[String], origin: InstallOrigin) {
    let submission = submit_inputs(queue, paths, Path::new("/"), origin);
    process_in_background(queue, submission.queued);
}

#[cfg(test)]
#[path = "submission_tests.rs"]
mod tests;
