// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// SQL Transaction Test Gadget
//
// Variant of `minimal-gadget` that brackets an insert with its own
// `BEGIN` and never reaches the `COMMIT`, the way a gadget does whose
// call is stopped between two statements. Which call leaves the
// transaction open is the test's choice:
//
// - `execute("open")` returns normally with the transaction open;
// - `execute("open-and-trap")` panics with it open, which traps;
// - `enable()` fails with it open when `control` holds `fail-enable`,
//   and takes the row, so the enable after it runs.
//
// The probe `begin` starts and ends a transaction of its own and
// returns the error of the `BEGIN`, so a test sees whether the
// connection was still inside the old one. The probe `count` counts the
// rows in `items`.
// =========================================================

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
    generate_all,
});

use exports::torchsnap::gadget::gadget_events::{GadgetEvent, GadgetUpdate, Guest as GadgetEventsGuest, StatsRequest, UpdateRequest};
use torchsnap::gadget::tree::Tree;
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::query::{Guest as QueryGuest, QueryInfo, QueryRequest, QueryResponse};
use torchsnap::gadget::ui_types::Effect;
use torchsnap::host::sql_storage::{SqlError, SqlHandle, SqlValue, connection};

/// The error as the text a probe reports.
fn text(error: SqlError) -> String {
    format!("{error:?}")
}

struct SqlTransactionPlugin;

export!(SqlTransactionPlugin);

/// `BEGIN` and one insert into `items`, with no `COMMIT` after it.
fn leave_transaction_open(db: &SqlHandle, name: &str) -> Result<(), String> {
    db.execute("BEGIN", &[]).map_err(text)?;
    db.execute(
        "INSERT INTO items (name) VALUES (?)",
        &[SqlValue::Text(name.to_owned())],
    )
    .map_err(text)?;
    Ok(())
}

impl LifecycleGuest for SqlTransactionPlugin {
    fn enable() -> Result<(), String> {
        let db = connection().map_err(text)?;
        // The flag is taken before the transaction starts, so it is gone
        // whatever happens to the transaction, and the next enable runs.
        let taken = db
            .execute("DELETE FROM control WHERE flag = 'fail-enable'", &[])
            .map_err(text)?;
        if taken > 0 {
            leave_transaction_open(&db, "from a failed enable")?;
            return Err("asked to fail with a transaction open".to_owned());
        }
        Ok(())
    }

    fn disable() {}
}

impl QueryGuest for SqlTransactionPlugin {
    fn describe() -> QueryInfo {
        QueryInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    fn answer(request: QueryRequest) -> QueryResponse {
        QueryResponse {
            results: None,
            inline: None,
            wake_gadget: false,
            props: Vec::new(),
        }
    }
}

/// A test's probe. The host's tests send `<method>\n<payload>` as an
/// action and read `Ok` as one `show-message` effect and `Err` as the
/// update's error.
fn probe(method: String, payload: String) -> Result<String, String> {
    let db = connection().map_err(text)?;
    match method.as_str() {
        // The payload is a query of the test's own, so a test can make
        // the gadget run any statement within a call.
        "run" => Ok(db.query(&payload, &[]).map_err(text)?.len().to_string()),
        "begin" => {
            db.execute("BEGIN", &[]).map_err(text)?;
            db.execute("ROLLBACK", &[]).map_err(text)?;
            Ok("began".to_owned())
        }
        "count" => match db
            .query("SELECT count(*) FROM items", &[])
            .map_err(text)?
            .as_slice()
        {
            [row] => match row.as_slice() {
                [SqlValue::Integer(count)] => Ok(count.to_string()),
                other => Err(format!("unexpected row {other:?}")),
            },
            other => Err(format!("unexpected rows {other:?}")),
        },
        other => Err(format!("unknown method: {other}")),
    }
}

fn execute(command: String) -> Result<Vec<Effect>, String> {
    let db = connection().map_err(text)?;
    match command.as_str() {
        "open" => leave_transaction_open(&db, "from a call that returned")?,
        "open-and-trap" => {
            leave_transaction_open(&db, "from a call that trapped")?;
            panic!("sql-transaction-gadget: execute() traps with a transaction open");
        }
        other => return Err(format!("unknown command: {other}")),
    }
    Ok(Vec::new())
}

impl GadgetEventsGuest for SqlTransactionPlugin {
    // An action runs the same code as `execute`, so a test can reach the
    // fixture through the lane as well as through the direct call.
    fn update(request: UpdateRequest) -> Result<GadgetUpdate, String> {
        let events = request.events;
        let mut effects = Vec::new();
        for event in events {
            if let GadgetEvent::Action(command) = event {
                match command.split_once('\n') {
                    Some((method, payload)) => effects.push(Effect::ShowMessage(probe(
                        method.to_owned(),
                        payload.to_owned(),
                    )?)),
                    None => effects.extend(execute(command)?),
                }
            }
        }
        Ok(GadgetUpdate {
            effects: vec![effects],
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
            props: Vec::new(),
        })
    }

    fn stats(_request: StatsRequest) -> Result<Tree, String> {
        Err("declares no stats".to_owned())
    }
}

// The fixture has no views.
impl exports::torchsnap::gadget::ui::Guest for SqlTransactionPlugin {
    fn describe() -> Vec<torchsnap::gadget::ui_types::ViewInfo> {
        Vec::new()
    }

    fn open(
        _session: u64,
        _request: torchsnap::gadget::ui_types::OpenRequest,
    ) -> Result<torchsnap::gadget::ui_types::ViewUpdate, String> {
        Err("the fixture has no views".to_owned())
    }

    fn update(
        _session: u64,
        _events: Vec<torchsnap::gadget::ui_types::Event>,
        _state: torchsnap::gadget::ui_types::HostState,
    ) -> Result<torchsnap::gadget::ui_types::ViewUpdate, String> {
        Err("the fixture has no views".to_owned())
    }

    fn close(_session: u64, _info: torchsnap::gadget::ui_types::CloseInfo) {}
}
