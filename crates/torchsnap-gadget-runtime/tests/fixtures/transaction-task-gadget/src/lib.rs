// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Transaction task test gadget
//
// A settings action starts a task under the key `held` that begins a
// transaction, writes a row and sleeps an hour before it commits. The
// tests end the task from outside: they cancel it, replace it, or let the
// instance end, and then look at the database from a connection of their
// own.
// =========================================================

use std::time::Duration;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::{BeginMode, SqlValue, connection};

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Msg {
    Done(String),
}

struct TransactionTaskGadget;

const HOUR: Duration = Duration::from_secs(3600);

const INSERT_ROW: &str = "INSERT INTO items (name) VALUES (?)";

/// Holds a transaction of the SDK across a sleep and commits it after.
async fn hold_transaction() -> Msg {
    let db = connection();
    let transaction = match db.begin(BeginMode::Immediate) {
        Ok(transaction) => transaction,
        Err(error) => return Msg::Done(format!("begin failed: {error}")),
    };
    if let Err(error) = transaction.execute(INSERT_ROW, &[SqlValue::from("held")]) {
        return Msg::Done(format!("insert failed: {error}"));
    }
    let _ = time::sleep(HOUR).await;
    match transaction.commit() {
        Ok(()) => Msg::Done("committed".into()),
        Err(error) => Msg::Done(format!("commit failed: {error}")),
    }
}

/// The same with a `BEGIN` statement, which the host cannot tie to the
/// task: only the end of the instance rolls that back.
async fn hold_begin_statement() -> Msg {
    let db = connection();
    if let Err(error) = db.execute("BEGIN IMMEDIATE", &[]) {
        return Msg::Done(format!("begin failed: {error}"));
    }
    if let Err(error) = db.execute(INSERT_ROW, &[SqlValue::from("held")]) {
        return Msg::Done(format!("insert failed: {error}"));
    }
    let _ = time::sleep(HOUR).await;
    Msg::Done("slept".into())
}

impl Gadget for TransactionTaskGadget {
    type Msg = Msg;

    const PREFIXES: &'static [&'static str] = &["tt:"];

    fn start(_context: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Self, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::SettingsAction(item) => match item.as_str() {
                "hold" => Cmd::task("held", hold_transaction()),
                "hold-begin-statement" => Cmd::task("held", hold_begin_statement()),
                "cancel" => Cmd::cancel("held"),
                "replace" => Cmd::task("held", async { Msg::Done("replaced".into()) }),
                _ => Cmd::none(),
            },
            _ => Cmd::none(),
        }
    }
}

torchsnap_gadget_sdk::define_gadget!(TransactionTaskGadget);
