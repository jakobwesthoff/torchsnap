// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Template Gadget
//
// Starting point for new Torchsnap WASM gadgets. Showcases
// the full gadget authoring surface so you can copy this
// directory, rename the gadget ID in `manifest.toml` and
// `Cargo.toml`, and build from here.
//
// What this file demonstrates:
//
// - One `Gadget` impl on the type that holds the gadget's
//   state, wired with `define_gadget!`. `start` builds the value,
//   the SDK keeps it while the gadget is enabled and hands it to
//   every call, `stop` takes it back
// - Always-on entries via `catalog()`, which the SDK publishes to
//   the host whenever the list changes
// - Prefix-triggered results via `query()`
// - Actions in fixed slots, each carrying a message of the
//   gadget's own `Command` type, run via `update()`; the
//   returned `Cmd` says what the launcher does next
// - Structured logging with metadata
// - Reading gadget settings via the `settings::get` host
//   import and parsing the JSON-encoded values
// - Reacting to user setting changes via
//   `GadgetEvent::SettingChanged`
// - A settings page declared in `manifest.toml`
//   (`[[settings-page.section]]`, ADR 15) whose statistics
//   block the gadget answers in `Gadget::stats`, by the `id`
//   value of the manifest's `stats` item
// - A view on that settings page: a `view` item in the manifest
//   names the view `tools`, and `ToolsView` below draws two
//   buttons there. Its buttons reach the view as `ToolsMsg`
//   messages, as in a launcher view, and `to_gadget` hands one on
//   to `update`
// - Per-gadget SQLite storage via the `sql_storage::connection` host
//   import and a `[storage.sql]` block in `manifest.toml`
//   listing migration files. The host creates the database
//   and applies migrations before `start` runs
// - Periodic background work as a timer in `Gadget::subscriptions`
//   (`Sub::every`), whose message reaches `update()`, among them a
//   retention timer that trims the gadget's own log table
// - Tests on the host target with the SDK's `testing` feature:
//   see the `tests` module at the bottom; `just test-gadget
//   com-example-template` runs them
//
// - Work that takes time as a task: `Cmd::task` runs a future,
//   delivers its output to `update()` as a message and the
//   message asks the launcher to query again with
//   `Cmd::rerun_query()`. `query()` itself never waits. The
//   settle task below shows the pattern with `time::sleep`
// =========================================================

use std::time::Duration;

use torchsnap_gadget_sdk::prelude::*;

/// The gadget's state. Its data lives in the SQL table, except for the
/// query the settle task last finished for.
struct TemplateGadget {
    /// The query the user stopped typing at, as the settle task reported
    /// it. `query` shows the settled row while the query on screen is
    /// this one.
    settled: Option<String>,
}

define_gadget!(TemplateGadget, views: [ToolsView]);

// =========================================================
// The gadget
// =========================================================

impl Gadget for TemplateGadget {
    type Msg = Command;
    const PREFIXES: &'static [&'static str] = &["tpl:"];

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        // A setting is what the user chose, or else the default in
        // `manifest.toml`'s `[settings]`. Read one where the gadget
        // uses it: the read is one line, and a copy kept in a field
        // could go stale.
        let greeting: String = settings::get_or_else("greeting", || "(unset)".into());
        let verbose: bool = settings::get_or("verbose", false);

        // Append a row recording this start. The host
        // initializes the database before `start` runs, so
        // sql_storage::connection() is always ready.
        {
            let db = sql_storage::connection();
            if let Err(e) = db.execute("INSERT INTO enable_log DEFAULT VALUES", &[]) {
                warn!(reason = e.to_string(); "Could not record the time of the start: {e}");
            }
        }

        // Typed fields sit next to the message in the console.
        info!(greeting = greeting, verbose = verbose; "Read the settings");
        let gadget = TemplateGadget { settled: None };
        Ok((gadget, Cmd::none()))
    }

    fn stop(self) {
        // Torchsnap records the stop itself. Release what the gadget holds here.
    }

    /// The whole list of what the gadget listens to, asked for after
    /// every call. The heartbeat fires every 5 minutes while the gadget
    /// is on, with or without a view open. Both timers sit on slots of the
    /// wall clock that the host computes from the gadget id and the key,
    /// so they do not tick together with the timers of other gadgets.
    fn subscriptions(&self) -> Vec<Sub<Command>> {
        vec![
            Sub::every("heartbeat", HEARTBEAT_INTERVAL, Command::Heartbeat),
            // Retention work of a gadget's own table: it also runs once
            // soon after the start, so a log that grew while the gadget was
            // off is trimmed without waiting a whole interval.
            Sub::every("trim-log", LOG_TRIM_INTERVAL, Command::TrimLog).soon_after_start(),
        ]
    }

    fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
        match event {
            // An action the user ran on one of the gadget's rows.
            // `Cmd::dismiss()` hides the launcher; a failed action
            // answers with `Cmd::fail(text)`, a sentence that says what
            // did not work and why. The launcher shows it behind the
            // entry's title.
            GadgetEvent::Msg(Command::Demo) => {
                info!("Ran the demo entry");
                Cmd::dismiss()
            }
            // The "Add a row" button of the settings page's view.
            GadgetEvent::Msg(Command::AddRow) => {
                let db = sql_storage::connection();
                match db.execute("INSERT INTO enable_log DEFAULT VALUES", &[]) {
                    Ok(_) => Cmd::none(),
                    Err(e) => Cmd::fail(format!("Could not add a row: {e}")),
                }
            }

            // The message of the settle task `query` started. The
            // model keeps the answer and the launcher queries again, so
            // the row appears without another keystroke.
            GadgetEvent::Msg(Command::Settled(query)) => {
                self.settled = Some(query);
                Cmd::rerun_query()
            }

            // For a gadget that has to act on a change, as ZeroTier
            // does when its token changes. The host coalesces rapid
            // writes to one key, such as those of a dragged slider,
            // before this fires, so the gadget needs no debounce. A
            // gadget that only reads its settings ignores the event.
            // The template logs it.
            GadgetEvent::SettingChanged { key, value } => {
                info!(key = key, value = value.to_string(); "Got the change of the setting `{key}`");
                Cmd::none()
            }

            // The message of the `heartbeat` timer in `subscriptions`.
            // A timer is best-effort background work: it cannot ask
            // the launcher for anything, and a failure belongs in the
            // console, which does not disable the gadget. The row and
            // the log line let gadget authors see the timer firing in
            // devtools.
            GadgetEvent::Msg(Command::Heartbeat) => {
                let db = sql_storage::connection();
                match db.execute("INSERT INTO enable_log DEFAULT VALUES", &[]) {
                    Ok(_) => info!("Recorded a heartbeat"),
                    Err(e) => error!(reason = e.to_string(); "Could not record a heartbeat: {e}"),
                }
                Cmd::none()
            }

            // Without this, the heartbeat would grow `enable_log` by 288
            // rows a day for as long as the gadget is installed.
            GadgetEvent::Msg(Command::TrimLog) => {
                if let Err(e) = trim_log() {
                    error!(reason = e.to_string(); "Could not trim the log table: {e}");
                }
                Cmd::none()
            }

            // An `action` item of the settings page runs here, with the
            // item's `id` from `manifest.toml`. Return
            // `Cmd::none()` when it worked, or `Cmd::fail(text)`
            // when it failed: the page shows the text as the item's
            // error. This manifest declares no `action` item, so every
            // id is unknown.
            GadgetEvent::SettingsAction(action) => {
                warn!(action = action.as_str(); "Ignored a settings action the template does not declare: {action}");
                Cmd::fail(format!(
                    "Could not run the action: the gadget declares no action {action}"
                ))
            }

            _ => Cmd::none(),
        }
    }

    // Answers the `stats` item of the settings page by its `id` in
    // `manifest.toml`; any other item is the default's error.
    fn stats(&self, request: &StatsRequest) -> Result<StatsReply, String> {
        let item = request.item.as_str();
        match item {
            "stats" => Ok(StatsReply::new().row("Rows in enable_log", logged_rows()?.to_string())),
            other => StatsReply::unknown_item(other),
        }
    }

    fn query(&mut self, request: &QueryRequest) -> (QueryResponse<Command>, Cmd<Command>) {
        let query = request.query.as_str();
        let matched_prefix = request.matched_prefix.as_deref();
        if query.is_empty() {
            return (QueryResponse::nothing(), Cmd::none());
        }

        // Behind the "tpl:" prefix the gadget has the launcher to
        // itself: whatever it returns is the whole result list.
        if matched_prefix.is_some() {
            let mut rows = vec![echo_entry(query)];
            if self.settled.as_deref() == Some(query) {
                rows.push(settled_entry(query));
                return (QueryResponse::results(rows), Cmd::none());
            }
            // Every query under the same task key replaces the timer
            // that still runs, so only the query the user stopped at
            // reaches `update`.
            return (QueryResponse::results(rows), settle(query));
        }

        (QueryResponse::nothing(), Cmd::none())
    }

    fn catalog(&self) -> Vec<ui::Item<Command>> {
        vec![
            ui::item("template-demo", "Template Demo")
                .subtitle("Template WASM gadget demo")
                .icon(Icon::Hero("puzzle-piece".into()))
                .keywords(["template", "demo"])
                .primary("Open", Command::Demo),
        ]
    }
}

// =========================================================
// The settings page
//
// The `stats` item of the settings page in `manifest.toml` names
// the id `stats`. The host asks for it when the page
// opens and when the user refreshes the block, and `stats` above
// answers with one row per figure, each value as the text the
// page shows. An `action` item would reach `update` as
// `GadgetEvent::SettingsAction`.
// =========================================================

/// Deletes all but the newest `LOG_ROWS_KEPT` rows of `enable_log`.
fn trim_log() -> Result<(), String> {
    let db = sql_storage::connection();
    // The inner SELECT finds the newest row to delete. A log that is still
    // short has none: the comparison is then with NULL and deletes nothing.
    db.execute(
        "DELETE FROM enable_log WHERE id <= \
         (SELECT id FROM enable_log ORDER BY id DESC LIMIT 1 OFFSET ?)",
        &[sql_storage::SqlValue::Integer(
            i64::try_from(LOG_ROWS_KEPT).expect("a small count fits an i64"),
        )],
    )
    .map_err(|e| format!("delete the oldest rows: {e}"))?;
    Ok(())
}

/// How many rows `enable_log` holds: `start` and the heartbeat task each
/// append one.
fn logged_rows() -> Result<i64, String> {
    let db = sql_storage::connection();
    let row = db
        .query_one("SELECT COUNT(*) FROM enable_log", &[])
        .map_err(|e| format!("count the rows: {e}"))?;
    Ok(row.and_then(|r| r.integer(0)).unwrap_or(0))
}

// =========================================================
// Search and actions
//
// Every action carries a command: a value of `Command` that
// says what running the action does. The SDK encodes it when
// entries leave the gadget and hands the decoded value back to
// `update()` when the user runs the action. The slot an action
// sits in (`primary`, `secondary`, `copy`, `reveal`, `delete`,
// `open_settings`) decides how the user runs it: Enter,
// Cmd+Enter, Cmd+C, and so on.
// =========================================================

/// How often the heartbeat timer fires.
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// How often `enable_log` is trimmed, and how many of its newest rows
/// stay. At 288 heartbeats a day, 100 rows are about eight hours of them.
const LOG_TRIM_INTERVAL: Duration = Duration::from_secs(30 * 60);
const LOG_ROWS_KEPT: usize = 100;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
enum Command {
    /// The demo catalog entry's primary action.
    Demo,
    /// A row for `enable_log`, from the settings page's view.
    AddRow,
    /// The settle task finished for this query.
    Settled(String),
    /// The heartbeat timer fired.
    Heartbeat,
    /// The log trim timer fired.
    TrimLog,
}

/// The row the `tpl:` prefix shows for `query`.
fn echo_entry(query: &str) -> Scored<Command> {
    ui::item("template-echo", query)
        .subtitle("Typed after the tpl: prefix")
        .icon(Icon::Hero("puzzle-piece".into()))
        .primary("Run demo", Command::Demo)
        .scored(1000)
}

// =========================================================
// A view on the settings page
//
// A `view` item of the settings page shows the tree of a view
// of the gadget, here `tools`. The view runs as it would in the
// launcher: `open` builds the model, `update` takes the messages
// of its buttons and `view` draws them. On the settings page the
// view has no query and no selection to follow, only the buttons
// the user presses, and the host honours `Cmd::fail` from it
// (an error under the item) and the effects for the whole
// gadget. A list, a grid, a scrolling area and a modal overlay
// do not fit a page, and the host refuses a tree that holds one.
// =========================================================

/// The buttons of the template's settings page.
struct ToolsView {
    greeted: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
enum ToolsMsg {
    AddRow,
    Greet,
}

impl View for ToolsView {
    const NAME: &'static str = "tools";
    const TITLE: Option<&'static str> = Some("Tools");

    type Context = TemplateGadget;
    type Msg = ToolsMsg;

    fn open(
        _gadget: &TemplateGadget,
        _request: OpenRequest,
    ) -> Result<(Self, Cmd<ToolsMsg>), String> {
        Ok((ToolsView { greeted: false }, Cmd::none()))
    }

    fn update(&mut self, _gadget: &TemplateGadget, event: Event<ToolsMsg>) -> Cmd<ToolsMsg> {
        match event {
            // `to_gadget` runs `TemplateGadget::update` with the
            // message before the view draws again, so the statistics
            // the page reloads count the new row.
            Event::Msg(ToolsMsg::AddRow) => Self::to_gadget(Command::AddRow),
            Event::Msg(ToolsMsg::Greet) => {
                self.greeted = true;
                Cmd::none()
            }
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Primitive<ToolsMsg> {
        let button = |key: &str, label: &str, message: ToolsMsg| {
            ui::button(ui::Button::new(
                key,
                ui::Line::sanitized(label),
                ui::Actions::new().primary(label, message),
            ))
        };
        let greet = if self.greeted { "Greet again" } else { "Greet" };
        let mut children = vec![
            button("add-row", "Add a row", ToolsMsg::AddRow),
            button("greet", greet, ToolsMsg::Greet),
        ];
        if self.greeted {
            children.push(ui::Primitive::from(ui::primitives::TextProps {
                text: ui::Block::sanitized("Hello from the view"),
                ..ui::primitives::TextProps::default()
            }));
        }
        ui::Primitive::from(ui::primitives::DivProps {
            children,
            ..ui::primitives::DivProps::default()
        })
    }
}

// =========================================================
// Settle task
//
// Behind `tpl:` a second row appears once the user has stopped
// typing for `SETTLE_DELAY`. `query` answers at once and starts a
// task that sleeps and then reports the query it slept for. Starting
// a task under the key of a running one drops the running one, which
// cancels its timer, so each keystroke restarts the wait. A request
// to the network (`http::fetch`, `website_metadata::lookup`)
// is awaited the same way, and needs its permission in
// `manifest.toml`; `time::sleep` needs none.
// =========================================================

/// How long the query has to stay the same before its row shows.
const SETTLE_DELAY: Duration = Duration::from_millis(300);

/// The task that waits for `SETTLE_DELAY` and reports `query`.
fn settle(query: &str) -> Cmd<Command> {
    let query = query.to_owned();
    Cmd::task("settle", async move {
        if let Err(refusal) = time::sleep(SETTLE_DELAY).await {
            warn!(reason = refusal.to_string(); "Could not run the settle timer: {refusal}");
        }
        Command::Settled(query)
    })
}

/// The row for a query the user stopped typing at.
fn settled_entry(query: &str) -> Scored<Command> {
    ui::item("template-settled", format!("Settled on \"{query}\""))
        .subtitle("Shown once typing paused")
        .icon(Icon::Hero("clock".into()))
        .primary("Run demo", Command::Demo)
        .scored(900)
}

#[cfg(test)]
mod tests;
