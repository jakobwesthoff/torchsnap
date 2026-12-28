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

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::jobs::{self, Budget, Job, JobError, JobOptions, Progress, Step};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::{SqlValue, Transaction};

/// How many numbers the job writes.
const TOTAL: i64 = 60_000;

#[derive(Serialize, Deserialize)]
struct Cursor {
    next: i64,
}

struct Fill;

impl Job for Fill {
    const KEY: &'static str = "fill";
    type Checkpoint = Cursor;

    fn step(cursor: &mut Cursor, tx: &Transaction<'_>, budget: &Budget) -> Result<Step, JobError> {
        while !budget.spent() && cursor.next < TOTAL {
            tx.execute(
                "INSERT INTO numbers (n) VALUES (?1)",
                &[SqlValue::from(cursor.next)],
            )?;
            cursor.next += 1;
        }
        if cursor.next >= TOTAL {
            return Ok(Step::Done);
        }
        Ok(Step::More(Progress {
            done: cursor.next as u64,
            total: Some(TOTAL as u64),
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
                "start" => jobs::start::<Fill, ()>(Cursor { next: 0 }, JobOptions::new()),
                "cancel" => jobs::cancel::<Fill, ()>(),
                _ => Cmd::none(),
            },
            _ => Cmd::none(),
        }
    }
}

torchsnap_gadget_sdk::define_gadget!(JobGadget);
