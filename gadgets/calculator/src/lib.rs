// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Calculator Gadget (WASM port)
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
// `retention_days`) are read in `start` and kept current by
// `GadgetEvent::SettingChanged`.
// =========================================================

use std::ops::Range;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use evalexpr::{Node, Operator, Value, build_operator_tree};
use regex::Regex;
use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::{SqlHandle, SqlValue};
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
/// `math::sqrt(144)`. Functions like `floor`, `ceil`, `round`,
/// `min`, `max` work without the prefix and are not listed
/// here.
const MATH_PREFIX_FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "sinh", "cosh", "tanh", "asinh", "acosh",
    "atanh", "sqrt", "cbrt", "ln", "log", "log2", "log10", "exp", "exp2", "pow", "abs", "hypot",
];

// =========================================================
// The gadget
// =========================================================

/// The settings the calculator reads on every call, kept in step with
/// the host's store by `GadgetEvent::SettingChanged`. Both views get
/// this value as their context.
struct CalculatorPlugin {
    heuristic_enabled: bool,
    history_enabled: bool,
    retention_days: u32,
}

define_gadget!(CalculatorPlugin, views: [CalcView, EntryView]);

/// What the actions of the inline view in `query` do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Command {
    /// Copy the result and record it in the history. `result_type` is
    /// `"number"` or `"boolean"`, what the history records the result as.
    Copy {
        expression: String,
        result: String,
        result_type: String,
    },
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

impl Gadget for CalculatorPlugin {
    type Msg = Command;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        // Seed the value from the settings store (or from the
        // manifest defaults if the store has no user values yet).
        // `GadgetEvent::SettingChanged` refreshes the fields when the user
        // toggles a control in the settings panel.
        let calculator = CalculatorPlugin {
            heuristic_enabled: settings::get_or("heuristic_enabled", true),
            history_enabled: settings::get_or("history_enabled", true),
            retention_days: settings::get_or::<u32>("retention_days", 30),
        };
        info!("Calculator enabled");
        Ok((calculator, Cmd::none()))
    }

    fn stop(self) {
        info!("Calculator disabled");
    }

    fn subscriptions(&self) -> Sub<Command> {
        Sub::every(
            "retention-cleanup",
            RETENTION_CLEANUP_INTERVAL,
            Command::CleanUp,
        )
        // A first cleanup soon after the start, as the history may have
        // outlived its retention while the app was off.
        .soon_after_start()
    }

    fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
        match event {
            GadgetEvent::Msg(Command::Copy {
                expression,
                result,
                result_type,
            }) => {
                let payload = CopyPayload {
                    expression,
                    result,
                    result_type,
                };
                match copy_method(self.history_enabled, payload) {
                    Ok(_) => Cmd::dismiss(),
                    Err(failure) => Cmd::show_message(failure),
                }
            }
            // The host writes `=` and the expression into the field, as
            // if typed, and opens the calculator view on it.
            GadgetEvent::Msg(Command::OpenCalculator(expression)) => {
                Cmd::open_view(ViewRequest::new::<CalcView>().query(expression))
            }
            GadgetEvent::SettingChanged { key, value } => {
                self.apply_setting(&key, value);
                Cmd::none()
            }
            // A timer cannot ask the launcher for anything, so a failure
            // belongs in the console.
            GadgetEvent::Msg(Command::CleanUp) => {
                match cleanup_expired_history(self.retention_days) {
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
    // `=` belongs to its view, so `query` only ever sees queries
    // without a prefix.
    fn query(&self, request: &QueryRequest) -> (QueryResponse<Command>, Cmd<Command>) {
        let query = request.query.as_str();
        let matched_prefix = request.matched_prefix.as_deref();
        let response = match matched_prefix {
            None => heuristic_mode_search(self.heuristic_enabled, query),
            Some(_) => QueryResponse::nothing(),
        };
        (response, Cmd::none())
    }
}

impl CalculatorPlugin {
    /// Take over a changed setting. A value of the wrong type, or a key
    /// the calculator has no field for, changes nothing.
    fn apply_setting(&mut self, key: &str, value: serde_json::Value) {
        match key {
            "heuristic_enabled" => {
                if let Ok(enabled) = serde_json::from_value(value) {
                    self.heuristic_enabled = enabled;
                }
            }
            "history_enabled" => {
                if let Ok(enabled) = serde_json::from_value(value) {
                    self.history_enabled = enabled;
                }
            }
            "retention_days" => {
                if let Ok(days) = serde_json::from_value(value) {
                    self.retention_days = days;
                }
            }
            _ => {}
        }
    }
}

/// Heuristic-mode query (no prefix). A math-looking query that
/// evaluates is answered with its value above the results; anything
/// else, a failed evaluation included, takes no part in the query.
fn heuristic_mode_search(enabled: bool, query: &str) -> QueryResponse<Command> {
    if !enabled {
        return QueryResponse::nothing();
    }
    match try_extract_math(query).map(|expr| (expr, evaluate(expr))) {
        Some((expr, Ok(result))) => {
            let copy = Command::Copy {
                expression: expr.to_owned(),
                result: result.value.clone(),
                result_type: result.result_type.to_owned(),
            };
            let actions = copy_actions(copy).secondary(
                "Open in Calculator",
                Command::OpenCalculator(expr.to_owned()),
            );
            QueryResponse::inline(
                ui::InlineTree::new(
                    RESULT_KEY,
                    result.value.as_str(),
                    result_content(expr, &result),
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

/// The value of `expression` large over the expression, the answer of
/// the inline view and of the entry view. A comparison's `true` or
/// `false` stands in the accent colour, so it does not read as a number.
fn result_content<M>(expression: &str, result: &EvalResult) -> ui::Primitive<M> {
    let value_colour = if result.result_type == "boolean" {
        Color::Accent(Step::of(11))
    } else {
        Color::Text
    };
    ui::column(ui::Column {
        gap: 4.0,
        ..ui::Column::new(vec![
            text(
                &result.value,
                TextSize::ThreeXl,
                Weight::Semibold,
                value_colour,
            ),
            text(
                expression,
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

/// Padding of `x` points at the sides and `y` above and below.
fn inset(x: f32, y: f32) -> ui::Edges<f32> {
    ui::Edges {
        top: y,
        right: x,
        bottom: y,
        left: x,
    }
}

// =========================================================
// The calculator view, behind `=`
// =========================================================

/// The messages of both views. A history row's actions mean nothing
/// outside a view, so they are apart from the gadget's `Command`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum CalcMsg {
    Copy {
        expression: String,
        result: String,
        result_type: String,
    },
    /// Open one history entry on top of this view.
    ShowEntry(String),
    Remove(String),
    /// Sent with `notify` when the history table changed under a view.
    HistoryChanged,
}

fn calc_copy(copy: CopyPayload) -> CalcMsg {
    CalcMsg::Copy {
        expression: copy.expression,
        result: copy.result,
        result_type: copy.result_type,
    }
}

/// Copies and records like the inline in `query`; Enter in a view is the
/// user's, so the launcher closes.
fn copy_from_view(calculator: &CalculatorPlugin, message: CalcMsg) -> Cmd<CalcMsg> {
    let CalcMsg::Copy {
        expression,
        result,
        result_type,
    } = message
    else {
        return Cmd::none();
    };
    let payload = CopyPayload {
        expression,
        result,
        result_type,
    };
    match copy_method(calculator.history_enabled, payload) {
        Ok(()) => Cmd::dismiss(),
        Err(failure) => Cmd::show_message(failure),
    }
}

struct CalcView {
    query: String,
    /// `None` while the query is empty.
    outcome: Option<Result<EvalResult, String>>,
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
    fn reload_history(&mut self, calculator: &CalculatorPlugin) -> Cmd<CalcMsg> {
        self.history_enabled = calculator.history_enabled;
        if !calculator.history_enabled {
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

    type Context = CalculatorPlugin;
    type Msg = CalcMsg;

    /// The host opens the view when `=` is typed, when "Open in
    /// Calculator" asks for it, and again when the user comes back from
    /// the entry view, with the query the field held then.
    fn open(
        calculator: &CalculatorPlugin,
        request: OpenRequest,
    ) -> Result<(Self, Cmd<CalcMsg>), String> {
        let mut view = CalcView {
            query: String::new(),
            outcome: None,
            history: Arc::default(),
            history_enabled: true,
        };
        view.take_query(request.query);
        let cmd = view.reload_history(calculator);
        Ok((view, cmd))
    }

    fn update(&mut self, calculator: &CalculatorPlugin, event: Event<CalcMsg>) -> Cmd<CalcMsg> {
        match event {
            // The history is matched against the query as `view` builds
            // the list, so only the result is computed here.
            Event::Query(query) => {
                self.take_query(query);
                Cmd::none()
            }
            Event::Msg(copy @ CalcMsg::Copy { .. }) => copy_from_view(calculator, copy),
            // The host remembers this view, its query and the selected
            // row, and opens the entry view on top.
            Event::Msg(CalcMsg::ShowEntry(id)) => {
                Cmd::open_view(ViewRequest::new::<EntryView>().argument(id))
            }
            Event::Msg(CalcMsg::HistoryChanged) => self.reload_history(calculator),
            // `Gadget::update` stored the new value before this arrives.
            Event::SettingChanged { key, .. } if key == "history_enabled" => {
                self.reload_history(calculator)
            }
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
            Some(Ok(result)) => result_row = Some(result_entry(&self.query, result)),
            Some(Err(message)) => parts.push(error_notice(message, &self.query)),
        }

        // The best match first; a blank query keeps the newest first. The
        // matcher reads the whole history; the list's source builds the
        // rows of the matches the excerpt sends.
        let matched = ui::filter_list(&self.history, &self.query);
        let no_matches = matched.no_matches();
        let found: Arc<[_]> = matched
            .sections
            .into_iter()
            .flat_map(|section| section.items)
            .collect();
        let lead = usize::from(result_row.is_some());
        let total = lead + found.len();

        parts.push(if total > 0 {
            let history = Arc::clone(&self.history);
            let rows = ui::RowSource::new(total, move |range: Range<usize>| {
                range
                    .map(|index| match (&result_row, index) {
                        (Some(result), 0) => result.clone(),
                        _ => {
                            let hit = &found[index - lead];
                            history_entry(
                                &history[hit.index],
                                hit.title_highlights.clone(),
                                hit.subtitle_highlights.clone(),
                            )
                        }
                    })
                    .collect()
            });
            ui::list(ui::List::new("history", "History", rows))
        } else if no_matches {
            ui::empty_state(empty_state("No matches found", None))
        } else {
            ui::empty_state(history_empty(self.history_enabled))
        });
        filling_column(parts)
    }

    fn subscriptions(&self) -> Sub<CalcMsg> {
        Sub::setting("history_enabled")
    }
}

/// `parts` one above the other in a column as tall as the view, so the
/// list at its end takes the room the parts above it leave. The kit's
/// `column` is only as tall as its content, and a list takes its height
/// from its parent.
fn filling_column(parts: Vec<ui::Primitive<CalcMsg>>) -> ui::Primitive<CalcMsg> {
    let mut column = ui::column(ui::Column::new(parts));
    if let ui::Primitive::Div(div) = &mut column {
        div.sizing.grow = 1.0;
        div.sizing.min.height = ui::Size::Points(0.0);
    }
    column
}

/// What the view shows behind a bare `=`.
fn hint() -> ui::Primitive<CalcMsg> {
    ui::column(ui::Column {
        padding: inset(16.0, 12.0),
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
            padding: inset(16.0, 12.0).map(ui::Space::Points),
            ..Layout::default()
        },
        children: vec![icon, texts],
        ..DivProps::default()
    })
}

/// The current result above the history: the value over the expression.
fn result_entry(expression: &str, result: &EvalResult) -> ui::Primitive<CalcMsg> {
    let copy = CalcMsg::Copy {
        expression: expression.to_owned(),
        result: result.value.clone(),
        result_type: result.result_type.to_owned(),
    };
    ui::list_entry(ui::ListEntry {
        icon: Some(Icon::HeroIcon("calculator".into())),
        subtitle: Some(ui::Subtitle::Text(expression.into())),
        actions: copy_actions(copy),
        ..ui::ListEntry::new(RESULT_KEY, result.value.as_str())
    })
}

/// A history row as the list shows it, with the lines the matcher reads,
/// so the highlights point into the text the entry draws.
struct ShownRow {
    row: HistoryRow,
    expression: ui::Line,
    result: ui::Line,
}

impl ShownRow {
    fn of(row: HistoryRow) -> Self {
        ShownRow {
            expression: ui::Line::sanitized(&row.expression),
            result: ui::Line::sanitized(&row.result),
            row,
        }
    }
}

impl ui::MatchFields for ShownRow {
    fn match_fields(&self) -> Option<ui::Fields<'_>> {
        Some(ui::Fields {
            title: self.expression.as_str(),
            subtitle: Some(self.result.as_str()),
            keywords: &[],
        })
    }
}

/// Enter and Cmd+C copy a history row; Cmd+Enter opens its entry view.
/// The query's matches are marked in the expression and the result.
fn history_entry(
    shown: &ShownRow,
    title_highlights: Vec<u32>,
    subtitle_highlights: Vec<u32>,
) -> ui::Primitive<CalcMsg> {
    let row = &shown.row;
    ui::list_entry(ui::ListEntry {
        icon: Some(Icon::HeroIcon("clock".into())),
        subtitle: Some(ui::Subtitle::Text(shown.result.clone())),
        accessories: vec![ui::Accessory::Time {
            unix_seconds: row.computed_at_unix_seconds,
        }],
        actions: copy_actions(calc_copy(row.copy_payload()))
            .secondary("Show Details", CalcMsg::ShowEntry(row.id.clone())),
        title_highlights,
        subtitle_highlights,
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

    type Context = CalculatorPlugin;
    type Msg = CalcMsg;

    fn open(_: &CalculatorPlugin, request: OpenRequest) -> Result<(Self, Cmd<CalcMsg>), String> {
        let id = request.argument.ok_or("no history entry named")?;
        let entry = load_history_row(&sql_storage::connection(), &id)?;
        Ok((EntryView { entry }, Cmd::none()))
    }

    // The field filters nothing here, so `Event::Query` does nothing.
    fn update(&mut self, calculator: &CalculatorPlugin, event: Event<CalcMsg>) -> Cmd<CalcMsg> {
        match event {
            Event::Msg(copy @ CalcMsg::Copy { .. }) => copy_from_view(calculator, copy),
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
        let kind = match row.result_type {
            "boolean" => "Boolean",
            _ => "Number",
        };
        // The result in the card the inline view above the results is
        // drawn in. A lone actionable never takes the search field's
        // Return, the tabgroup around it does, so Enter copies.
        let result = ui::Primitive::from(ActionableProps {
            key: RESULT_KEY.into(),
            label: row.result.as_str().into(),
            actions: copy_actions(calc_copy(row.copy_payload())).delete(Action::labeled(
                "Remove from History",
                CalcMsg::Remove(row.id.clone()),
            )),
            disabled: false,
            query_preview: None,
            child: ui::card(result_content(&row.expression, &row.as_result())),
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
        let facts = ui::facts(
            vec![
                fact(
                    "Expression",
                    ui::FactValue::Text(row.expression.as_str().into()),
                ),
                fact("Type", ui::FactValue::Text(kind.into())),
                fact(
                    "Calculated",
                    ui::FactValue::Time {
                        unix_seconds: row.computed_at_unix_seconds,
                    },
                ),
            ],
            ui::FactsLayout::Rows,
            ui::tokens::TextSize::Base,
        );
        ui::column(ui::Column {
            gap: 12.0,
            ..ui::Column::new(vec![
                stop,
                ui::column(ui::Column {
                    padding: inset(16.0, 0.0),
                    ..ui::Column::new(vec![facts])
                }),
            ])
        })
    }
}

// =========================================================
// Copying a result
// =========================================================

/// A result the user copies, with the expression that gave it.
struct CopyPayload {
    expression: String,
    result: String,
    result_type: String,
}

/// Anything other than an explicit `"boolean"` flag is rendered
/// numerically, since only these two kinds exist.
fn result_kind(result_type: &str) -> &'static str {
    if result_type == "boolean" {
        "boolean"
    } else {
        "number"
    }
}

fn copy_method(history_enabled: bool, req: CopyPayload) -> Result<(), String> {
    clipboard::write_text(&req.result).map_err(|e| format!("copy to clipboard: {e}"))?;

    // The copy has already happened, so a failing history write
    // is logged instead of reported: the action would otherwise
    // fail and keep the launcher open although the result is on
    // the clipboard.
    if history_enabled {
        let db = sql_storage::connection();
        let entry = EvalResult {
            value: req.result,
            result_type: result_kind(&req.result_type),
        };
        if let Err(e) = save_to_history(&db, &req.expression, &entry) {
            torchsnap_gadget_sdk::warn!(error = torchsnap_gadget_sdk::logging::display(&e); "saving copied result to history failed");
        }
    }
    Ok(())
}

fn history_entry_count() -> Result<i64, String> {
    let db = sql_storage::connection();
    let rows = db
        .query("SELECT COUNT(*) FROM calc_history", &[])
        .map_err(|e| format!("count: {e}"))?;
    Ok(match rows.first().and_then(|row| row.first()) {
        Some(SqlValue::Integer(n)) => *n,
        _ => 0,
    })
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

/// The result of evaluating a math expression, ready to display.
struct EvalResult {
    /// Formatted display value (`"0.5"`, `"true"`, `"42"`).
    value: String,
    /// Type tag of the result: `"number"` or
    /// `"boolean"`.
    result_type: &'static str,
}

/// Evaluate a math expression. Returns `Ok(EvalResult)` on
/// success or `Err(message)` with a human-readable error
/// from the parser or evaluator.
///
/// Integer literals are promoted to floats via AST rewriting
/// before evaluation so `1 / 2` returns `0.5` instead of
/// `0` (evalexpr's default integer division). Boolean
/// results from comparison operators are preserved because
/// only `Const { Value::Int }` nodes are rewritten — the
/// comparison operators themselves are untouched.
fn evaluate(expr: &str) -> Result<EvalResult, String> {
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

    match value {
        Value::Float(f) => Ok(EvalResult {
            value: format_float(f),
            result_type: "number",
        }),
        Value::Int(i) => Ok(EvalResult {
            value: i.to_string(),
            result_type: "number",
        }),
        Value::Boolean(b) => Ok(EvalResult {
            value: b.to_string(),
            result_type: "boolean",
        }),
        // String, Tuple, Empty — unsupported for display.
        _ => Err("unsupported result type".to_string()),
    }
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
        return format!("{f:.6e}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string();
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
        Regex::new(
            r"(?i)\b(sin|cos|tan|asin|acos|atan|atan2|sinh|cosh|tanh|sqrt|cbrt|ln|log|log2|log10|exp|abs|floor|ceil|round|pow|min|max)\s*\(",
        )
        .expect("math function regex")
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

/// Save an expression+result to history with deduplication.
///
/// If the same expression already exists (by content hash),
/// its timestamp and result are bumped. Otherwise a new row
/// is inserted with a fresh ULID.
fn save_to_history(db: &SqlHandle, expression: &str, result: &EvalResult) -> Result<(), String> {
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
                SqlValue::Text(result.value.clone()),
                SqlValue::Text(result.result_type.to_string()),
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
                SqlValue::Text(result.value.clone()),
                SqlValue::Text(result.result_type.to_string()),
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

/// One row of the history, with the kind its result was stored as.
#[derive(Debug, Clone, PartialEq)]
struct HistoryRow {
    id: String,
    expression: String,
    result: String,
    result_type: &'static str,
    computed_at_unix_seconds: i64,
}

impl HistoryRow {
    fn copy_payload(&self) -> CopyPayload {
        CopyPayload {
            expression: self.expression.clone(),
            result: self.result.clone(),
            result_type: self.result_type.to_owned(),
        }
    }

    fn as_result(&self) -> EvalResult {
        EvalResult {
            value: self.result.clone(),
            result_type: self.result_type,
        }
    }

    /// Columns in the order of [`HISTORY_COLUMNS`].
    fn from_columns(columns: &[SqlValue]) -> Option<Self> {
        let integer = |value: Option<&SqlValue>| match value? {
            SqlValue::Integer(number) => Some(*number),
            _ => None,
        };
        Some(HistoryRow {
            id: expect_text(columns.first())?,
            expression: expect_text(columns.get(1))?,
            result: expect_text(columns.get(2))?,
            result_type: result_kind(&expect_text(columns.get(3)).unwrap_or_default()),
            computed_at_unix_seconds: integer(columns.get(4)).unwrap_or_default(),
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
        history.extend(
            rows.iter()
                .filter_map(|columns| HistoryRow::from_columns(columns)),
        );
        if rows.len() < page_size {
            return Ok(history);
        }
        seen += limit;
    }
}

/// One history row by its id; `None` when it is gone.
fn load_history_row(db: &SqlHandle, id: &str) -> Result<Option<HistoryRow>, String> {
    let rows = db
        .query(
            &format!("SELECT {HISTORY_COLUMNS} FROM calc_history WHERE id = ?"),
            &[SqlValue::Text(id.to_owned())],
        )
        .map_err(|e| format!("read a history entry: {e}"))?;
    Ok(rows
        .first()
        .and_then(|columns| HistoryRow::from_columns(columns)))
}

fn delete_history_row(db: &SqlHandle, id: &str) -> Result<(), String> {
    db.execute(
        "DELETE FROM calc_history WHERE id = ?",
        &[SqlValue::Text(id.to_owned())],
    )
    .map_err(|e| format!("remove a history entry: {e}"))?;
    Ok(())
}

fn expect_text(value: Option<&SqlValue>) -> Option<String> {
    match value? {
        SqlValue::Text(s) => Some(s.clone()),
        _ => None,
    }
}

// The tests run the gadget on the SDK's fakes (`testing`), its SQL on
// an in-memory database.

#[cfg(test)]
mod tests;
