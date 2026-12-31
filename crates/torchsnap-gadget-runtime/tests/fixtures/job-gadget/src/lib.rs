// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Job test gadget
//
// A settings action starts the job `fill`, which inserts numbers into
// `numbers` in the chunks of the SDK's job helper. The host tests call the
// gadget's lane meanwhile and time the calls.
// =========================================================

use std::cell::Cell;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::jobs::{self, Budget, Job, JobError, JobOptions, Progress, Step};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::{SqlValue, Transaction};

/// A job no test waits for the end of: it runs until it is cancelled or cut.
/// The total rests on a measurement of 60,000 rows in about 0.9 s, which is
/// about 7,000 rows in a chunk of 100 ms. A test looks at a few chunks, so a
/// machine many times as fast does not reach the end either. The total is
/// finite, so a job that ignores its slice still ends.
const ENDLESS: Cursor = Cursor {
    next: 0,
    total: 5_000_000,
    per_chunk: i64::MAX,
};

/// A job of a few chunks, each small enough for the slice.
const SHORT: Cursor = Cursor {
    next: 0,
    total: 400,
    per_chunk: 200,
};

/// The sizes are part of the checkpoint, so a resumed job has them too.
#[derive(Serialize, Deserialize)]
struct Cursor {
    next: i64,
    total: i64,
    per_chunk: i64,
}

thread_local! {
    /// Whether the job hangs in its second chunk. The flag ends with the
    /// instance, so the job a new instance resumes runs through.
    static HANGS: Cell<bool> = const { Cell::new(false) };
}

struct Fill;

impl Job for Fill {
    const KEY: &'static str = "fill";
    type Checkpoint = Cursor;

    fn step(cursor: &mut Cursor, tx: &Transaction<'_>, budget: &Budget) -> Result<Step, JobError> {
        let first = cursor.next;
        let end = cursor.total.min(first.saturating_add(cursor.per_chunk));
        while !budget.spent() && cursor.next < end {
            tx.execute(
                "INSERT INTO numbers (n) VALUES (?1)",
                &[SqlValue::from(cursor.next)],
            )?;
            cursor.next += 1;
        }
        // After the inserts, so the open transaction holds rows a cut has to
        // roll back.
        if first > 0 && HANGS.get() {
            loop {
                std::hint::spin_loop();
            }
        }
        if cursor.next >= cursor.total {
            return Ok(Step::Done);
        }
        Ok(Step::More(Progress {
            done: cursor.next as u64,
            total: Some(cursor.total as u64),
            detail: None,
        }))
    }

    fn clean_up(
        _cursor: &mut Cursor,
        tx: &Transaction<'_>,
        _budget: &Budget,
        _why: &jobs::EndReason,
    ) -> Result<Step, JobError> {
        tx.execute("DELETE FROM numbers", &[])?;
        Ok(Step::Done)
    }
}

struct JobGadget;

impl Gadget for JobGadget {
    type Msg = ();

    fn start(_context: StartContext) -> Result<(Self, Cmd<()>), String> {
        Ok((
            Self,
            jobs::resume::<Fill, ()>(jobs::Resume::retry_once(), JobOptions::new()),
        ))
    }

    fn update(&mut self, event: GadgetEvent<()>) -> Cmd<()> {
        match event {
            GadgetEvent::SettingsAction(item) => match item.as_str() {
                "start" => jobs::start::<Fill, ()>(ENDLESS, JobOptions::new()),
                "start-paused" => jobs::start::<Fill, ()>(
                    SHORT,
                    JobOptions::new().pause(Duration::from_secs(60 * 60)),
                ),
                "start-hanging" => {
                    HANGS.set(true);
                    jobs::start::<Fill, ()>(SHORT, JobOptions::new())
                }
                "cancel" => jobs::cancel::<Fill, ()>(),
                _ => Cmd::none(),
            },
            _ => Cmd::none(),
        }
    }
}

torchsnap_gadget_sdk::define_gadget!(JobGadget);
