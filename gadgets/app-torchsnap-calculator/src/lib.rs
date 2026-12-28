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

use std::ops::Range;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use evalexpr::{Node, Operator, Value, build_operator_tree};
use regex::Regex;
use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::{Row, SqlHandle, SqlValue};
use torchsnap_gadget_sdk::ui::primitives::{
    ActionableProps, DivProps, IconProps, Layout, TabgroupProps, TextProps,
};
use torchsnap_gadget_sdk::ui::tokens::{Align, Axis, Color, IconSize, Step, TextSize, Weight};

// =========================================================
// Constants
// =========================================================

/// The score of the inline view: a query that evaluates as math can
/// only mean the answer.
const INLINE_SCORE: u32 = 1_000;

/// Math functions that evalexpr requires a `math::` prefix
/// for. The preprocessor below adds the prefix automatically
/// so users can write `sqrt(144)` instead of
/// `math::sqrt(144)`.
const MATH_PREFIX_FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "sinh", "cosh", "tanh", "asinh", "acosh",
    "atanh", "sqrt", "cbrt", "ln", "log", "log2", "log10", "exp", "exp2", "pow", "abs", "hypot",
];

/// Math functions that evalexpr knows without a prefix.
const PLAIN_FUNCTIONS: &[&str] = &["floor", "ceil", "round", "min", "max"];

// =========================================================
// A calculation
// =========================================================

/// What an expression evaluates to. The history table holds the kind as
/// text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum ResultKind {
    Number,
    Boolean,
}

impl ResultKind {
    fn stored(self) -> &'static str {
        match self {
            ResultKind::Number => "number",
            ResultKind::Boolean => "boolean",
        }
    }

    /// Only the two kinds exist, so anything but `boolean` is a number.
    fn from_stored(text: &str) -> Self {
        if text == "boolean" {
            ResultKind::Boolean
        } else {
            ResultKind::Number
        }
    }
}

/// An expression with its result, formatted for display.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Calculation {
    expression: String,
    result: String,
    kind: ResultKind,
}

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

/// A cleanup that deletes at least this many rows is followed by a
/// `VACUUM`. SQLite keeps the pages of deleted rows in the file for reuse, so
/// a few rows a day cost nothing, but a long off period can delete a
/// month of history at once and leave a file that stays large.
const VACUUM_AFTER_DELETED_ROWS: u64 = 500;

impl Gadget for CalculatorGadget {
    type Msg = Command;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        info!("Calculator enabled");
        Ok((CalculatorGadget, Cmd::none()))
    }

    fn stop(self) {
        info!("Calculator disabled");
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
                Err(failure) => Cmd::show_message(failure),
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
                    Err(failure) => error!("{failure}"),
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
                    Err(failure) => Cmd::show_message(failure),
                },
                other => {
                    warn!(
                        "The settings page ran an action the calculator does not declare: {other}"
                    );
                    Cmd::show_message(format!("unknown settings action: {other}"))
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

/// The key of the current result, in the inline view and in the views.
/// History rows are keyed by their ULID, so it never names one of them.
const RESULT_KEY: &str = "result";

/// Enter and Cmd+C copy a result, wherever it stands.
fn copy_actions<M: Clone>(copy: M) -> Actions<M> {
    Actions::new()
        .primary("Copy to Clipboard", copy.clone())
        .copy(copy)
}

/// The result large over the expression, the answer of
/// the inline view and of the entry view. A comparison's `true` or
/// `false` stands in the accent colour, so it does not read as a number.
fn result_content<M>(calculation: &Calculation) -> ui::Primitive<M> {
    let value_colour = match calculation.kind {
        ResultKind::Boolean => Color::Accent(Step::of(11)),
        ResultKind::Number => Color::Text,
    };
    ui::column(ui::Column {
        gap: 4.0,
        ..ui::Column::new(vec![
            text(
                &calculation.result,
                TextSize::ThreeXl,
                Weight::Semibold,
                value_colour,
            ),
            text(
                &calculation.expression,
                TextSize::Sm,
                Weight::Regular,
                Color::TextSecondary,
            ),
        ])
    })
}

/// A text the kit has no component for: the answer's lines, the hint and
/// the error.
fn text<M>(content: &str, size: TextSize, weight: Weight, color: Color) -> ui::Primitive<M> {
    ui::Primitive::from(TextProps {
        text: ui::Block::sanitized(content),
        size,
        weight,
        color,
        ..TextProps::default()
    })
}

// =========================================================
// The calculator view, behind `=`
// =========================================================

/// The messages of both views. A history row's actions mean nothing
/// outside a view, so they are apart from the gadget's `Command`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum CalcMsg {
    Copy(Calculation),
    /// Open one history entry on top of this view.
    ShowEntry(String),
    Remove(String),
    /// Sent with `notify` when the history table changed under a view.
    HistoryChanged,
}

/// Copies and records like the inline in `query`; Enter in a view is the
/// user's, so the launcher closes.
fn copy_from_view(calculation: &Calculation) -> Cmd<CalcMsg> {
    match copy_method(calculation) {
        Ok(()) => Cmd::dismiss(),
        Err(failure) => Cmd::show_message(failure),
    }
}

struct CalcView {
    query: String,
    /// `None` while the query is empty.
    outcome: Option<Result<Calculation, String>>,
    /// Shared with the list's row source, which builds the rows of the
    /// excerpt from it.
    history: Arc<[ShownRow]>,
    /// The history was on at the last reload; the empty list says why it
    /// is empty.
    history_enabled: bool,
}

impl CalcView {
    /// The SQL query is local and synchronous: it blocks only this
    /// gadget's lane, never the launcher.
    fn reload_history(&mut self) -> Cmd<CalcMsg> {
        self.history_enabled = history_enabled();
        if !self.history_enabled {
            self.history = Arc::default();
            return Cmd::none();
        }
        match read_history(&sql_storage::connection(), HISTORY_PAGE) {
            Ok(rows) => {
                self.history = rows.into_iter().map(ShownRow::of).collect();
                Cmd::none()
            }
            Err(failure) => Cmd::show_message(failure),
        }
    }

    fn take_query(&mut self, query: String) {
        self.outcome = (!query.trim().is_empty()).then(|| evaluate(&query));
        self.query = query;
    }
}

impl View for CalcView {
    const NAME: &'static str = "calc";
    const TITLE: Option<&'static str> = Some("Calculator");
    /// The host reads this through `ui.describe` after `start`, and from
    /// then on routes every query starting with `=` here.
    const PREFIX: Option<&'static str> = Some("=");

    type Context = CalculatorGadget;
    type Msg = CalcMsg;

    /// The host opens the view when `=` is typed, when "Open in
    /// Calculator" asks for it, and again when the user comes back from
    /// the entry view, with the query the field held then.
    fn open(_: &CalculatorGadget, request: OpenRequest) -> Result<(Self, Cmd<CalcMsg>), String> {
        let mut view = CalcView {
            query: String::new(),
            outcome: None,
            history: Arc::default(),
            history_enabled: true,
        };
        view.take_query(request.query);
        let cmd = view.reload_history();
        Ok((view, cmd))
    }

    fn update(&mut self, _: &CalculatorGadget, event: Event<CalcMsg>) -> Cmd<CalcMsg> {
        match event {
            // The history is matched against the query as `view` builds
            // the list, so only the result is computed here.
            Event::Query(query) => {
                self.take_query(query);
                Cmd::none()
            }
            Event::Msg(CalcMsg::Copy(calculation)) => copy_from_view(&calculation),
            // The host remembers this view, its query and the selected
            // row, and opens the entry view on top.
            Event::Msg(CalcMsg::ShowEntry(id)) => {
                Cmd::open_view(ViewRequest::new::<EntryView>().argument(id))
            }
            Event::Msg(CalcMsg::HistoryChanged) => self.reload_history(),
            Event::SettingChanged { key, .. } if key == "history_enabled" => self.reload_history(),
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Primitive<CalcMsg> {
        let mut parts = Vec::with_capacity(2);
        // The current result is the first row of the list, so it is
        // selected first and the search field's Return copies it. The
        // hint and an error stand above the list as text, not as stops.
        let mut result_row = None;
        match &self.outcome {
            None => parts.push(hint()),
            Some(Ok(calculation)) => result_row = Some(result_entry(calculation)),
            Some(Err(message)) => parts.push(error_notice(message, &self.query)),
        }

        // The best match first; a blank query keeps the newest first. The
        // matcher reads the whole history; the list's source builds and
        // lights the rows of the matches the excerpt sends.
        let matcher = Arc::new(ui::Matcher::new(&self.query));
        let found: Arc<[ui::Hit]> = matcher
            .rank(&self.history, |shown| {
                matcher.score(&[&shown.expression, &shown.result])
            })
            .into();
        let no_matches = found.is_empty() && !self.history.is_empty();
        let lead = usize::from(result_row.is_some());
        let total = lead + found.len();

        parts.push(if total > 0 {
            let history = Arc::clone(&self.history);
            let rows = ui::RowSource::new(total, move |range: Range<usize>| {
                range
                    .map(|index| match (&result_row, index) {
                        (Some(result), 0) => result.clone(),
                        _ => history_entry(&history[found[index - lead].index], &matcher),
                    })
                    .collect()
            });
            ui::list(ui::List::new("history", "History", rows))
        } else if no_matches {
            ui::empty_state(empty_state("No matches found", None))
        } else {
            ui::empty_state(history_empty(self.history_enabled))
        });
        // The column takes the view's height, so the list at its end takes
        // the room the parts above it leave.
        ui::column(ui::Column {
            fill: true,
            ..ui::Column::new(parts)
        })
    }

    fn subscriptions(&self) -> Vec<Sub<CalcMsg>> {
        vec![Sub::setting("history_enabled")]
    }
}

/// What the view shows behind a bare `=`.
fn hint() -> ui::Primitive<CalcMsg> {
    ui::column(ui::Column {
        padding: ui::Edges::symmetric(16.0, 12.0),
        ..ui::Column::new(vec![text(
            "Type a math expression, such as 2 + 3 * 4 or sqrt(144)",
            TextSize::Sm,
            Weight::Regular,
            Color::TextSecondary,
        )])
    })
}

/// Why `expression` has no value: the evaluator's message over the
/// expression, beside the danger icon.
fn error_notice(message: &str, expression: &str) -> ui::Primitive<CalcMsg> {
    let icon = ui::Primitive::from(IconProps {
        icon: Icon::HeroIcon("exclamation-circle".into()),
        size: IconSize::Md,
        color: Color::Danger(Step::of(9)),
        color_in: Default::default(),
        label: None,
    });
    let texts = ui::column(ui::Column {
        gap: 2.0,
        ..ui::Column::new(vec![
            text(message, TextSize::Base, Weight::Regular, Color::Text),
            text(
                expression,
                TextSize::Sm,
                Weight::Regular,
                Color::TextSecondary,
            ),
        ])
    });
    ui::Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align: Align::Start,
            gap: ui::Space::Points(10.0),
            padding: ui::Edges::symmetric(16.0, 12.0).map(ui::Space::Points),
            ..Layout::default()
        },
        children: vec![icon, texts],
        ..DivProps::default()
    })
}

/// The current result above the history: the value over the expression.
fn result_entry(calculation: &Calculation) -> ui::Primitive<CalcMsg> {
    ui::list_entry(ui::ListEntry {
        icon: Some(Icon::HeroIcon("calculator".into())),
        subtitle: Some(ui::Subtitle::Text(calculation.expression.as_str().into())),
        actions: copy_actions(CalcMsg::Copy(calculation.clone())),
        ..ui::ListEntry::new(RESULT_KEY, calculation.result.as_str())
    })
}

/// A history row as the list shows it: the lines the entry draws, which
/// the matcher scores and lights.
struct ShownRow {
    row: HistoryRow,
    expression: ui::Line,
    result: ui::Line,
}

impl ShownRow {
    fn of(row: HistoryRow) -> Self {
        ShownRow {
            expression: ui::Line::sanitized(&row.calculation.expression),
            result: ui::Line::sanitized(&row.calculation.result),
            row,
        }
    }
}

/// Enter and Cmd+C copy a history row; Cmd+Enter opens its entry view.
/// The expression and the result each light the query where it matches
/// them on their own.
fn history_entry(shown: &ShownRow, matcher: &ui::Matcher) -> ui::Primitive<CalcMsg> {
    let row = &shown.row;
    ui::list_entry(ui::ListEntry {
        icon: Some(Icon::HeroIcon("clock".into())),
        subtitle: Some(ui::Subtitle::Text(shown.result.clone())),
        accessories: vec![ui::Accessory::Time {
            unix_seconds: row.computed_at_unix_seconds,
        }],
        actions: copy_actions(CalcMsg::Copy(row.calculation.clone()))
            .secondary("Show Details", CalcMsg::ShowEntry(row.id.clone())),
        title_highlights: matcher.highlights(shown.expression.as_str()),
        subtitle_highlights: matcher.highlights(shown.result.as_str()),
        // Moving onto a row puts its expression in the search field, where
        // it can be edited and calculated again.
        query_preview: Some(shown.expression.clone()),
        ..ui::ListEntry::new(row.id.as_str(), shown.expression.clone())
    })
}

/// An empty state without an icon or an action: text in the list's
/// place.
fn empty_state(title: &str, description: Option<&str>) -> ui::EmptyState<CalcMsg> {
    ui::EmptyState {
        description: description.map(Into::into),
        ..ui::EmptyState::new(title)
    }
}

/// What the empty history list says: where copied results go, or, with
/// the history switched off, why none show and where to turn it on.
fn history_empty(history_enabled: bool) -> ui::EmptyState<CalcMsg> {
    if history_enabled {
        empty_state("No calculations yet", Some("Copied results show up here"))
    } else {
        empty_state(
            "History is off",
            Some("Turn it on in the calculator's settings to keep copied results."),
        )
    }
}

// =========================================================
// The entry view, on top of the calculator view
// =========================================================

/// One past calculation. Escape on an empty field goes back to the
/// calculator view, which the host opens again with its query and
/// selects this entry's row.
struct EntryView {
    /// `None` when the row was deleted between the list and this view.
    entry: Option<HistoryRow>,
}

impl View for EntryView {
    const NAME: &'static str = "entry";

    type Context = CalculatorGadget;
    type Msg = CalcMsg;

    fn open(_: &CalculatorGadget, request: OpenRequest) -> Result<(Self, Cmd<CalcMsg>), String> {
        let id = request.argument.ok_or("no history entry named")?;
        let entry = load_history_row(&sql_storage::connection(), &id)?;
        Ok((EntryView { entry }, Cmd::none()))
    }

    // The field filters nothing here, so `Event::Query` does nothing.
    fn update(&mut self, _: &CalculatorGadget, event: Event<CalcMsg>) -> Cmd<CalcMsg> {
        match event {
            Event::Msg(CalcMsg::Copy(calculation)) => copy_from_view(&calculation),
            // Back to the calculator view, which reads the history again
            // when the host opens it once more. One entry can be copied
            // again, so removing it asks for no confirmation.
            Event::Msg(CalcMsg::Remove(id)) => {
                match delete_history_row(&sql_storage::connection(), &id) {
                    Ok(()) => Cmd::close_view(),
                    Err(failure) => Cmd::show_message(failure),
                }
            }
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Primitive<CalcMsg> {
        let Some(row) = &self.entry else {
            return ui::empty_state(empty_state(
                "This calculation is no longer in the history",
                None,
            ));
        };
        let calculation = &row.calculation;
        let kind = match calculation.kind {
            ResultKind::Boolean => "Boolean",
            ResultKind::Number => "Number",
        };
        // The result in the card the inline view above the results is
        // drawn in. A lone actionable never takes the search field's
        // Return, the tabgroup around it does, so Enter copies.
        let result = ui::Primitive::from(ActionableProps {
            key: RESULT_KEY.into(),
            label: calculation.result.as_str().into(),
            actions: copy_actions(CalcMsg::Copy(calculation.clone())).delete(Action::labeled(
                "Remove from History",
                CalcMsg::Remove(row.id.clone()),
            )),
            disabled: false,
            query_preview: None,
            child: ui::card(result_content(calculation)),
        });
        let stop = ui::Primitive::from(TabgroupProps {
            key: "entry".into(),
            active: true,
            initial: None,
            child: result,
        });
        let fact = |label: &str, value: ui::FactValue| ui::Fact {
            label: label.into(),
            value,
        };
        let facts = ui::facts(ui::Facts::new(vec![
            fact(
                "Expression",
                ui::FactValue::Text(calculation.expression.as_str().into()),
            ),
            fact("Type", ui::FactValue::Text(kind.into())),
            fact(
                "Calculated",
                ui::FactValue::Time {
                    unix_seconds: row.computed_at_unix_seconds,
                },
            ),
        ]));
        ui::column(ui::Column {
            gap: 12.0,
            ..ui::Column::new(vec![
                stop,
                ui::column(ui::Column {
                    padding: ui::Edges::symmetric(16.0, 0.0),
                    ..ui::Column::new(vec![facts])
                }),
            ])
        })
    }
}

// =========================================================
// Copying a result
// =========================================================

fn copy_method(calculation: &Calculation) -> Result<(), String> {
    clipboard::write_text(&calculation.result).map_err(|e| format!("copy to clipboard: {e}"))?;

    // The copy has already happened, so a failing history write
    // is logged instead of reported: the action would otherwise
    // fail and keep the launcher open although the result is on
    // the clipboard.
    if history_enabled() {
        let db = sql_storage::connection();
        if let Err(e) = save_to_history(&db, calculation) {
            torchsnap_gadget_sdk::warn!(error = torchsnap_gadget_sdk::logging::display(&e); "saving copied result to history failed");
        }
    }
    Ok(())
}

fn history_entry_count() -> Result<i64, String> {
    let db = sql_storage::connection();
    let row = db
        .query_one("SELECT COUNT(*) FROM calc_history", &[])
        .map_err(|e| format!("count: {e}"))?;
    Ok(row.and_then(|row| row.integer(0)).unwrap_or(0))
}

/// The rows the host's settings page shows under Statistics.
fn settings_stats_reply(entry_count: i64) -> StatsReply {
    StatsReply::new().row("History entries", entry_count.to_string())
}

fn clear_history() -> Result<(), String> {
    let db = sql_storage::connection();
    db.execute("DELETE FROM calc_history", &[])
        .map_err(|e| format!("delete: {e}"))?;
    Ok(())
}

// =========================================================
// Retention cleanup
// =========================================================

/// Delete history rows older than the configured retention
/// period. Runs on every tick of the `retention-cleanup` timer.
fn cleanup_expired_history(retention_days: u32) -> Result<(), String> {
    let days = retention_days.max(1);
    let db = sql_storage::connection();
    let deleted = db
        .execute(
            "DELETE FROM calc_history \
             WHERE computed_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?)",
            &[SqlValue::Text(format!("-{days} days"))],
        )
        .map_err(|e| format!("delete expired: {e}"))?;
    if deleted >= VACUUM_AFTER_DELETED_ROWS {
        db.vacuum().map_err(|e| format!("vacuum: {e}"))?;
    }
    Ok(())
}

// =========================================================
// Expression evaluator
// =========================================================

/// Evaluate a math expression. Returns the [`Calculation`] on
/// success or `Err(message)` with a human-readable error
/// from the parser or evaluator.
///
/// Integer literals are promoted to floats via AST rewriting
/// before evaluation so `1 / 2` returns `0.5` instead of
/// `0` (evalexpr's default integer division). Boolean
/// results from comparison operators are preserved because
/// only `Const { Value::Int }` nodes are rewritten — the
/// comparison operators themselves are untouched.
fn evaluate(expr: &str) -> Result<Calculation, String> {
    let preprocessed = preprocess_math_functions(expr);
    let mut tree = build_operator_tree(&preprocessed).map_err(|e| e.to_string())?;
    promote_ints_to_floats(&mut tree);

    // Each query gets a fresh context — no state persists
    // between queries, but intra-expression variables work
    // (e.g., `a = 5; a + 1`).
    let mut context = evalexpr::HashMapContext::new();
    let value = tree
        .eval_with_context_mut(&mut context)
        .map_err(|e| e.to_string())?;

    let (result, kind) = match value {
        Value::Float(f) => (format_float(f), ResultKind::Number),
        Value::Int(i) => (i.to_string(), ResultKind::Number),
        Value::Boolean(b) => (b.to_string(), ResultKind::Boolean),
        // String, Tuple and Empty are unsupported for display.
        _ => return Err("unsupported result type".to_string()),
    };
    Ok(Calculation {
        expression: expr.to_owned(),
        result,
        kind,
    })
}

/// Preprocess an expression to add `math::` prefix to known
/// math function names. The list is hard-coded because
/// evalexpr doesn't expose its math function set
/// programmatically.
fn preprocess_math_functions(expr: &str) -> String {
    static MATH_FN_RE: LazyLock<Regex> = LazyLock::new(|| {
        let pattern = MATH_PREFIX_FUNCTIONS.join("|");
        Regex::new(&format!(r"(?i)\b({pattern})\s*\(")).expect("math function preprocess regex")
    });

    MATH_FN_RE
        .replace_all(expr, |caps: &regex::Captures| {
            let name = caps[1].to_lowercase();
            let full_match = &caps[0];
            // Preserve the opening paren and any whitespace.
            let paren_part = &full_match[caps[1].len()..];
            format!("math::{name}{paren_part}")
        })
        .into_owned()
}

/// Walk the parsed AST and replace all integer constants
/// with float equivalents. This forces float arithmetic
/// throughout the expression, preventing integer division
/// truncation.
fn promote_ints_to_floats(node: &mut Node) {
    for op in node.iter_operators_mut() {
        if let Operator::Const {
            value: Value::Int(i),
        } = op
        {
            *op = Operator::Const {
                value: Value::Float(*i as f64),
            };
        }
    }
}

/// Format a float for display:
/// - Integer values (no fractional part) → no decimal point
/// - Scientific notation for very large (>10^15) or very
///   small (<10^-6) magnitudes
/// - Otherwise → up to 10 significant digits, trailing
///   zeros stripped
fn format_float(f: f64) -> String {
    if !f.is_finite() {
        return if f.is_nan() {
            "NaN".to_string()
        } else if f.is_sign_positive() {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
    }

    let abs = f.abs();

    // Scientific notation for extremes.
    if abs != 0.0 && !(1e-6..=1e15).contains(&abs) {
        let scientific = format!("{f:.6e}");
        let (mantissa, exponent) = scientific
            .split_once('e')
            .expect("the `e` format writes an exponent");
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        return format!("{mantissa}e{exponent}");
    }

    // Integer display when there's no fractional part.
    if f.fract() == 0.0 && abs < 1e15 {
        return format!("{f:.0}");
    }

    // General decimal: up to 10 significant digits, strip
    // trailing zeros.
    let s = format!("{f:.10}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

// =========================================================
// Heuristic math detection
// =========================================================

/// Check whether a query string looks like a math expression
/// that should trigger the calculator in heuristic mode.
/// Returns the original query (the full string) if any of
/// the heuristics fire; `None` otherwise.
fn try_extract_math(query: &str) -> Option<&str> {
    // Two numeric operands with an arithmetic operator
    // between them. Excludes comparison chars to avoid
    // overlap with COMPARISON_OP below.
    static BINARY_OP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\d\s*[+*/^]\s*\d").expect("binary op regex"));

    // Subtraction/negative: digit, optional space, minus,
    // optional space, digit. Separate from BINARY_OP because
    // `-` is also unary.
    static SUBTRACTION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\d\s*-\s*\d").expect("subtraction regex"));

    // Comparison operators between numeric operands.
    static COMPARISON_OP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\d\s*(>=|<=|==|!=|[><])\s*\d").expect("comparison op regex"));

    // Known math function followed by opening paren.
    static MATH_FN: LazyLock<Regex> = LazyLock::new(|| {
        let names = [MATH_PREFIX_FUNCTIONS, PLAIN_FUNCTIONS].concat().join("|");
        Regex::new(&format!(r"(?i)\b({names})\s*\(")).expect("math function regex")
    });

    // Parenthesized expression containing an operator.
    static PAREN_EXPR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\([^)]*[+\-*/^><=!][^)]*\)").expect("paren expression regex")
    });

    if BINARY_OP.is_match(query)
        || SUBTRACTION.is_match(query)
        || COMPARISON_OP.is_match(query)
        || MATH_FN.is_match(query)
        || PAREN_EXPR.is_match(query)
    {
        Some(query)
    } else {
        None
    }
}

// =========================================================
// History storage
// =========================================================

/// Save a calculation to history with deduplication.
///
/// If the same expression already exists (by content hash),
/// its timestamp and result are bumped. Otherwise a new row
/// is inserted with a fresh ULID.
fn save_to_history(db: &SqlHandle, calculation: &Calculation) -> Result<(), String> {
    let expression = &calculation.expression;
    let content_hash = blake3::hash(expression.as_bytes()).to_hex().to_string();

    // Check for an existing entry with the same expression.
    let existing = db
        .query(
            "SELECT id FROM calc_history WHERE content_hash = ?",
            &[SqlValue::Text(content_hash.clone())],
        )
        .map_err(|e| format!("dedup query: {e}"))?;

    if existing.is_empty() {
        let id = ulid::Ulid::generate().to_string().to_lowercase();
        db.execute(
            "INSERT INTO calc_history (id, expression, result, result_type, content_hash) \
             VALUES (?, ?, ?, ?, ?)",
            &[
                SqlValue::Text(id),
                SqlValue::Text(expression.to_string()),
                SqlValue::Text(calculation.result.clone()),
                SqlValue::Text(calculation.kind.stored().to_owned()),
                SqlValue::Text(content_hash),
            ],
        )
        .map_err(|e| format!("insert: {e}"))?;
    } else {
        db.execute(
            "UPDATE calc_history \
             SET result = ?, result_type = ?, \
                 computed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
             WHERE content_hash = ?",
            &[
                SqlValue::Text(calculation.result.clone()),
                SqlValue::Text(calculation.kind.stored().to_owned()),
                SqlValue::Text(content_hash),
            ],
        )
        .map_err(|e| format!("update: {e}"))?;
    }

    Ok(())
}

// =========================================================
// History storage
// =========================================================

/// One row of the history.
#[derive(Debug, Clone, PartialEq)]
struct HistoryRow {
    id: String,
    calculation: Calculation,
    computed_at_unix_seconds: i64,
}

impl HistoryRow {
    /// Columns in the order of [`HISTORY_COLUMNS`].
    fn from_row(row: &Row) -> Option<Self> {
        Some(HistoryRow {
            id: row.text(0)?.to_owned(),
            calculation: Calculation {
                expression: row.text(1)?.to_owned(),
                result: row.text(2)?.to_owned(),
                kind: ResultKind::from_stored(row.text(3).unwrap_or_default()),
            },
            computed_at_unix_seconds: row.integer(4).unwrap_or_default(),
        })
    }
}

/// What a history row is read as, the stored kind included.
const HISTORY_COLUMNS: &str =
    "id, expression, result, result_type, CAST(strftime('%s', computed_at) AS INTEGER)";

/// How many history rows one SQL query reads. The host refuses a result
/// of more than 16 MiB, which these rows pass at about 85,000 of them, so
/// the history is read in pages far below that.
const HISTORY_PAGE: usize = 2_000;

/// The whole history, newest first: what the calculator view lists and
/// matches against its query. It is read `page_size` rows at a time, so
/// no single result grows with the history.
///
/// Rows copied in the same instant are ordered by id, so each row comes
/// once across the pages even though the pages are cut by an offset.
fn read_history(db: &SqlHandle, page_size: usize) -> Result<Vec<HistoryRow>, String> {
    let page_size = page_size.max(1);
    let limit = i64::try_from(page_size).map_err(|e| format!("size a history page: {e}"))?;
    let mut history = Vec::new();
    // Rows the database returned, which can be more than `history` holds
    // as a row it cannot read as a history row is left out.
    let mut seen = 0_i64;
    loop {
        let rows = db
            .query(
                &format!(
                    "SELECT {HISTORY_COLUMNS} FROM calc_history \
                     ORDER BY computed_at DESC, id DESC LIMIT ? OFFSET ?"
                ),
                &[SqlValue::Integer(limit), SqlValue::Integer(seen)],
            )
            .map_err(|e| format!("read the history: {e}"))?;
        history.extend(rows.iter().filter_map(HistoryRow::from_row));
        if rows.len() < page_size {
            return Ok(history);
        }
        seen += limit;
    }
}

/// One history row by its id; `None` when it is gone.
fn load_history_row(db: &SqlHandle, id: &str) -> Result<Option<HistoryRow>, String> {
    let row = db
        .query_one(
            &format!("SELECT {HISTORY_COLUMNS} FROM calc_history WHERE id = ?"),
            &[SqlValue::Text(id.to_owned())],
        )
        .map_err(|e| format!("read a history entry: {e}"))?;
    Ok(row.as_ref().and_then(HistoryRow::from_row))
}

fn delete_history_row(db: &SqlHandle, id: &str) -> Result<(), String> {
    db.execute(
        "DELETE FROM calc_history WHERE id = ?",
        &[SqlValue::Text(id.to_owned())],
    )
    .map_err(|e| format!("remove a history entry: {e}"))?;
    Ok(())
}

// The tests run the gadget on the SDK's fakes (`testing`), its SQL on
// an in-memory database.

#[cfg(test)]
mod tests;
