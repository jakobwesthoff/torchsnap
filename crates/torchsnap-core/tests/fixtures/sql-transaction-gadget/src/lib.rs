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
// `handle-message("begin")` starts and ends a transaction of its own
// and returns the error of the `BEGIN`, so a test sees whether the
// connection was still inside the old one. `handle-message("count")`
// counts the rows in `items`.
// =========================================================

wit_bindgen::generate!({
    path: "../../../../../gadgets/gadget-sdk/wit",
    world: "gadget",
    generate_all,
});

use exports::torchsnap::gadget::gadget_events::{
    GadgetEvent, GadgetInfo, GadgetUpdate, Guest as GadgetEventsGuest, StatRow,
};
use exports::torchsnap::gadget::lifecycle::Guest as LifecycleGuest;
use exports::torchsnap::gadget::messaging::Guest as MessagingGuest;
use exports::torchsnap::gadget::search::{Guest as SearchGuest, SearchResponse};
use exports::torchsnap::gadget::setting_events::Guest as SettingEventsGuest;
use exports::torchsnap::gadget::shortcuts::Guest as ShortcutsGuest;
use exports::torchsnap::gadget::tasks::Guest as TasksGuest;
use torchsnap::gadget::ui_types::Effect;
use torchsnap::host::sql_storage::{SqlHandle, SqlValue, connection};

struct SqlTransactionPlugin;

export!(SqlTransactionPlugin);

/// `BEGIN` and one insert into `items`, with no `COMMIT` after it.
fn leave_transaction_open(db: &SqlHandle, name: &str) -> Result<(), String> {
    db.execute("BEGIN", &[])?;
    db.execute(
        "INSERT INTO items (name) VALUES (?)",
        &[SqlValue::Text(name.to_owned())],
    )?;
    Ok(())
}

impl LifecycleGuest for SqlTransactionPlugin {
    fn enable() -> Result<(), String> {
        let db = connection();
        // The flag is taken before the transaction starts, so it is gone
        // whatever happens to the transaction, and the next enable runs.
        let taken = db.execute("DELETE FROM control WHERE flag = 'fail-enable'", &[])?;
        if taken > 0 {
            leave_transaction_open(&db, "from a failed enable")?;
            return Err("asked to fail with a transaction open".to_owned());
        }
        Ok(())
    }

    fn disable() {}
}

impl SettingEventsGuest for SqlTransactionPlugin {
    fn on_setting_changed(_key: String, _value: String) {}
}

impl ShortcutsGuest for SqlTransactionPlugin {
    fn shortcut_pressed(id: String) -> Result<Vec<Effect>, String> {
        Err(format!("declares no shortcuts: {id}"))
    }
}

impl SearchGuest for SqlTransactionPlugin {
    fn search(_query: String, _matched_prefix: Option<String>) -> SearchResponse {
        SearchResponse {
            results: None,
            inline: None,
            props: Vec::new(),
        }
    }

    fn execute(command: String) -> Result<Vec<Effect>, String> {
        let db = connection();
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
}

/// A test's probe. The host's tests send `<method>\n<payload>` as an
/// action and read `Ok` as one `show-message` effect and `Err` as the
/// update's error.
fn probe(method: String, payload: String) -> Result<String, String> {
    let db = connection();
    match method.as_str() {
        // The payload is a query of the test's own, so a test can make
        // the gadget run any statement within a call.
        "run" => Ok(db.query(&payload, &[])?.len().to_string()),
        "begin" => {
            db.execute("BEGIN", &[])?;
            db.execute("ROLLBACK", &[])?;
            Ok("began".to_owned())
        }
        "count" => match db.query("SELECT count(*) FROM items", &[])?.as_slice() {
            [row] => match row.as_slice() {
                [SqlValue::Integer(count)] => Ok(count.to_string()),
                other => Err(format!("unexpected row {other:?}")),
            },
            other => Err(format!("unexpected rows {other:?}")),
        },
        other => Err(format!("unknown method: {other}")),
    }
}

impl MessagingGuest for SqlTransactionPlugin {
    fn handle_message(method: String, payload: String) -> Result<String, String> {
        probe(method, payload)
    }
}

impl TasksGuest for SqlTransactionPlugin {
    fn run_task(task_id: String) -> Result<(), String> {
        Err(format!("declares no tasks: {task_id}"))
    }
}

impl GadgetEventsGuest for SqlTransactionPlugin {
    fn describe() -> GadgetInfo {
        GadgetInfo {
            prefixes: Vec::new(),
            props: Vec::new(),
        }
    }

    // An action runs the same code as `execute`, so a test can reach the
    // fixture through the lane as well as through the direct call.
    fn update(events: Vec<GadgetEvent>) -> Result<GadgetUpdate, String> {
        let mut effects = Vec::new();
        for event in events {
            if let GadgetEvent::Action(command) = event {
                match command.split_once('\n') {
                    Some((method, payload)) => effects.push(Effect::ShowMessage(probe(
                        method.to_owned(),
                        payload.to_owned(),
                    )?)),
                    None => effects.extend(<Self as SearchGuest>::execute(command)?),
                }
            }
        }
        Ok(GadgetUpdate {
            effects,
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
            props: Vec::new(),
        })
    }

    fn stats(_item: String) -> Result<Vec<StatRow>, String> {
        Err("declares no stats".to_owned())
    }
}
