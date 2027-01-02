// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Calculator Gadget
//
// Evaluates math expressions using `evalexpr`. Three ways in, all
// answered from one gadget value:
//
// - Math typed without a prefix (`2+2`): `query` detects
//   math-looking queries via regex heuristics, evaluates them and
//   answers with an inline view above the results: the value over the
//   expression. Enter and Cmd+C copy the value; "Open in Calculator"
//   continues in the calculator view. A query that does not evaluate
//   answers nothing.
// - `=` routes to the calculator view (`CalcView`): the current result
//   as the first row of the history list, which the view matches
//   against the query as the user types.
// - A history row's secondary action opens the entry view
//   (`EntryView`) on top of the calculator view; Escape on an empty
//   field goes back.
//
// History is persisted to per-gadget SQLite through the
// `sql_storage` host service. Retention cleanup is the timer
// `retention-cleanup` of `Gadget::subscriptions`, which reaches
// `update` as `Command::CleanUp`. `wasm32-wasip2` has no threads
// to run it otherwise.
//
// Settings (`heuristic_enabled`, `history_enabled`,
// `retention_days`) are read from the host's store where they are
// used, with the defaults of `manifest.toml`.
// =========================================================

mod eval;
mod history;
mod view;

use crate::eval::{Calculation, evaluate, try_extract_math};
use crate::history::{
    cleanup_expired_history, clear_history, history_entry_count, save_to_history,
};
use crate::view::{CalcMsg, CalcView, EntryView, RESULT_KEY, copy_actions, result_content};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use torchsnap_gadget_sdk::prelude::*;

// =========================================================
// Constants
// =========================================================

/// The score of the inline view: a query that evaluates as math can
/// only mean the answer.
const INLINE_SCORE: u32 = 1_000;

// =========================================================
// The gadget
// =========================================================

/// The calculator holds no state: settings and history are read where
/// they are used. Both views get it as their context.
struct CalculatorGadget;

define_gadget!(CalculatorGadget, views: [CalcView, EntryView]);

/// What the actions of the inline view in `query` do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Command {
    /// Copy the result and record it in the history.
    Copy(Calculation),
    /// Continue in the calculator view with this expression.
    OpenCalculator(String),
    /// The retention timer fired: delete the history rows past their
    /// retention period.
    CleanUp,
}

/// How often the retention cleanup runs.
const RETENTION_CLEANUP_INTERVAL: Duration = Duration::from_secs(30 * 60);

impl Gadget for CalculatorGadget {
    type Msg = Command;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        Ok((CalculatorGadget, Cmd::none()))
    }

    fn subscriptions(&self) -> Vec<Sub<Command>> {
        vec![
            Sub::every(
                "retention-cleanup",
                RETENTION_CLEANUP_INTERVAL,
                Command::CleanUp,
            )
            // A first cleanup soon after the start, as the history may have
            // outlived its retention while the app was off.
            .soon_after_start(),
        ]
    }

    fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
        match event {
            GadgetEvent::Msg(Command::Copy(calculation)) => match copy_method(&calculation) {
                Ok(()) => Cmd::dismiss(),
                Err(failure) => Cmd::fail(format!("Could not copy the result: {failure}")),
            },
            // The host writes `=` and the expression into the field, as
            // if typed, and opens the calculator view on it.
            GadgetEvent::Msg(Command::OpenCalculator(expression)) => {
                Cmd::open_view(ViewRequest::new::<CalcView>().query(expression))
            }
            // A timer cannot ask the launcher for anything, so a failure
            // belongs in the console.
            GadgetEvent::Msg(Command::CleanUp) => {
                match cleanup_expired_history(retention_days()) {
                    // An open calculator view may still list the rows
                    // that went.
                    Ok(()) => notify::<CalcView>(&CalcMsg::HistoryChanged),
                    Err(failure) => {
                        error!(reason = failure.as_str(); "Could not clean up the history: {failure}")
                    }
                }
                Cmd::none()
            }
            // The settings page asked for confirmation before it sent this.
            // A failure is the message, which the page shows as the
            // action's error.
            GadgetEvent::SettingsAction(action) => match action.as_str() {
                "clear-history" => match clear_history() {
                    Ok(()) => {
                        notify::<CalcView>(&CalcMsg::HistoryChanged);
                        Cmd::none()
                    }
                    Err(failure) => Cmd::fail(format!("Could not clear the history: {failure}")),
                },
                other => {
                    warn!(
                        action = other; "Ignored a settings action the gadget does not declare: {other}"
                    );
                    Cmd::fail(format!(
                        "Could not run the action: the gadget declares no action {other}"
                    ))
                }
            },
            _ => Cmd::none(),
        }
    }

    fn stats(&self, request: &StatsRequest) -> Result<StatsReply, String> {
        let item = request.item.as_str();
        match item {
            "stats" => history_entry_count().map(settings_stats_reply),
            other => StatsReply::unknown_item(other),
        }
    }

    // The calculator keeps no catalog entries and has no query prefix:
    // `=` belongs to its view.
    fn query(&mut self, request: &QueryRequest) -> (QueryResponse<Command>, Cmd<Command>) {
        (heuristic_mode_search(&request.query), Cmd::none())
    }
}

// =========================================================
// Settings
// =========================================================

fn heuristic_enabled() -> bool {
    settings::get_or("heuristic_enabled", true)
}

fn history_enabled() -> bool {
    settings::get_or("history_enabled", true)
}

fn retention_days() -> u32 {
    settings::get_or("retention_days", 30)
}

/// Heuristic-mode query (no prefix). A math-looking query that
/// evaluates is answered with its value above the results; anything
/// else, a failed evaluation included, takes no part in the query.
fn heuristic_mode_search(query: &str) -> QueryResponse<Command> {
    if !heuristic_enabled() {
        return QueryResponse::nothing();
    }
    match try_extract_math(query).map(evaluate) {
        Some(Ok(calculation)) => {
            let actions = copy_actions(Command::Copy(calculation.clone())).secondary(
                "Open in Calculator",
                Command::OpenCalculator(calculation.expression.clone()),
            );
            QueryResponse::inline(
                ui::InlineTree::new(
                    RESULT_KEY,
                    calculation.result.as_str(),
                    result_content(&calculation),
                )
                .with_actions(actions)
                .scored(INLINE_SCORE),
            )
        }
        _ => QueryResponse::nothing(),
    }
}

// =========================================================
// Copying a result
// =========================================================

fn copy_method(calculation: &Calculation) -> Result<(), String> {
    clipboard::write(
        &[clipboard::ClipItem::text(&calculation.result)],
        clipboard::WriteMarks::default(),
    )
    .map_err(|e| e.to_string())?;

    // The copy has already happened, so a failing history write
    // is logged instead of reported: the action would otherwise
    // fail and keep the launcher open although the result is on
    // the clipboard.
    if history_enabled() {
        let db = sql_storage::connection();
        if let Err(e) = save_to_history(&db, calculation) {
            torchsnap_gadget_sdk::warn!(error = torchsnap_gadget_sdk::logging::display(&e); "Could not save the copied result to the history");
        }
    }
    Ok(())
}

/// The rows the host's settings page shows under Statistics.
fn settings_stats_reply(entry_count: i64) -> StatsReply {
    StatsReply::new().row("History entries", entry_count.to_string())
}

// The tests run the gadget on the SDK's fakes (`testing`), its SQL on
// an in-memory database.

#[cfg(test)]
mod tests;
