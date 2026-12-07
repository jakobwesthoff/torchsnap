// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Drive a job chunk by chunk in a gadget's test.

use super::{TestGadget, elapse, pending, state};
use crate::Gadget;
use crate::jobs::{self, Job, Phase};
use std::time::Duration;

/// Run the job `J` for up to `max_chunks` more chunks and return how many
/// ran. The job's first chunk runs in the call that starts it, so it is not
/// counted. Each chunk is one pause of the job: the test's clock moves to
/// the gadget's earliest pending sleep, which lets that sleep run out, and
/// the next chunk runs. The run ends early when the job has ended or when
/// the gadget waits for nothing.
///
/// The messages the job sends when it ends reach the gadget's `update`, and
/// their effects are dropped. A test that asserts on them lets the last
/// pause run out with `elapse` instead.
pub fn run_job<G: Gadget, J: Job>(gadget: &mut TestGadget<G>, max_chunks: usize) -> usize {
    let mut chunks = 0;
    while chunks < max_chunks {
        // A job whose first chunk failed has no row yet: the chunk rolled the
        // table back, and the clean-up chunk writes the row.
        let over = jobs::status::<J>()
            .is_some_and(|status| matches!(status.phase, Phase::Done | Phase::Ended(_)));
        let Some(wait) = (!over).then(next_sleep).flatten() else {
            break;
        };
        let _ = elapse(gadget, wait);
        chunks += 1;
    }
    chunks
}

/// The time until the gadget's earliest pending sleep runs out.
fn next_sleep() -> Option<Duration> {
    let now = state::with(|s| s.requests.clock_ms);
    pending()
        .into_iter()
        .filter(|request| request.kind == super::RequestKind::Sleep)
        .filter_map(|request| state::with(|s| s.requests.due.get(&request.id).copied()))
        .min()
        .map(|due| Duration::from_millis(due.saturating_sub(now)))
}
