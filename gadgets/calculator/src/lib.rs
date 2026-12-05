// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Calculator Gadget (WASM port)
//
// Evaluates math expressions using `evalexpr`. Three ways in, all
// answered from one gadget value:
//
// - Math typed without a prefix (`2+2`): `search` detects
//   math-looking queries via regex heuristics, evaluates them and
//   answers with an inline view above the results: the value over the
//   expression. Enter and Cmd+C copy the value; "Open in Calculator"
//   continues in the calculator view. A query that does not evaluate
//   answers nothing.
// - `=` routes to the calculator view (`CalcView`): the current result
//   as an inline above the history list, which the host's matcher
//   filters as the user types.
// - A history row's secondary action opens the entry view
//   (`EntryView`) on top of the calculator view; Escape on an empty
//   field goes back.
//
// History is persisted to per-gadget SQLite through the
// `sql_storage` host service. Retention cleanup is the
// scheduled task `retention-cleanup` declared in
// `manifest.toml`, which reaches `update` as
// `GadgetEvent::Scheduled`. `wasm32-wasip2` has no threads
// to run it otherwise.
//
// Settings (`heuristicEnabled`, `historyEnabled`,
// `retentionDays`) are read in `start` and kept current by
// `GadgetEvent::SettingChanged`.
// =========================================================

use std::sync::LazyLock;

use evalexpr::{Node, Operator, Value, build_operator_tree};
use regex::Regex;
use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::limits::LIST_ITEMS;
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::{SqlHandle, SqlValue};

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

/// What the actions of the inline view in search do.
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
}

impl Gadget for CalculatorPlugin {
    type Msg = Command;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        // Seed the value from the settings store (or from the
        // manifest defaults if the store has no user values yet).
        // `GadgetEvent::SettingChanged` refreshes the fields when the user
        // toggles a control in the settings panel.
        let calculator = CalculatorPlugin {
            heuristic_enabled: settings::get_or("heuristicEnabled", true),
            history_enabled: settings::get_or("historyEnabled", true),
            retention_days: settings::get_or::<u32>("retentionDays", 30),
        };
        info!("Calculator enabled");
        Ok((calculator, Cmd::none()))
    }

    fn stop(self) {
        info!("Calculator disabled");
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
            // Scheduled work cannot ask the launcher for anything, so a
            // failure belongs in the console.
            GadgetEvent::Scheduled(task_id) => {
                let outcome = match task_id.as_str() {
                    "retention-cleanup" => cleanup_expired_history(self.retention_days),
                    other => Err(format!("unknown task: {other}")),
                };
                match outcome {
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

    // The calculator keeps no catalog entries and has no search prefix:
    // `=` belongs to its view, so `search` only ever sees queries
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
            "heuristicEnabled" => {
                if let Ok(enabled) = serde_json::from_value(value) {
                    self.heuristic_enabled = enabled;
                }
            }
            "historyEnabled" => {
                if let Ok(enabled) = serde_json::from_value(value) {
                    self.history_enabled = enabled;
                }
            }
            "retentionDays" => {
                if let Ok(days) = serde_json::from_value(value) {
                    self.retention_days = days;
                }
            }
            _ => {}
        }
    }
}

/// Heuristic-mode search (no prefix). A math-looking query that
/// evaluates is answered with its value above the results; anything
/// else, a failed evaluation included, takes no part in the query.
fn heuristic_mode_search(enabled: bool, query: &str) -> QueryResponse<Command> {
    if !enabled {
        return QueryResponse::nothing();
    }
    match try_extract_math(query).map(|expr| (expr, evaluate(expr))) {
        Some((expr, Ok(result))) => QueryResponse::inline(
            result_inline(expr, &result, |copy| Command::Copy {
                expression: copy.expression,
                result: copy.result,
                result_type: copy.result_type,
            })
            .secondary(
                "Open in Calculator",
                Command::OpenCalculator(expr.to_owned()),
            )
            .scored(INLINE_SCORE),
        ),
        _ => QueryResponse::nothing(),
    }
}

/// The value of `expression` in display size over the expression,
/// shared by search and both views; `copy` builds the copy message of
/// the scope it is used in. A comparison's `true` or `false` stands in
/// the accent tone, so it does not read as a number.
fn result_inline<M>(
    expression: &str,
    result: &EvalResult,
    copy: impl Fn(CopyPayload) -> M,
) -> ui::Inline<M> {
    let value = ui::text(result.value.as_str()).display();
    let value = if result.result_type == "boolean" {
        value.accent()
    } else {
        value
    };
    let content = ui::vstack()
        .gap(ui::Gap::Medium)
        .child(value)
        .child(ui::text(expression).caption().muted());
    let payload = || CopyPayload {
        expression: expression.to_owned(),
        result: result.value.clone(),
        result_type: result.result_type.to_owned(),
    };
    ui::inline("result", result.value.as_str(), content)
        .primary("Copy to Clipboard", copy(payload()))
        .copy(copy(payload()))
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

/// Copies and records like the inline in search; Enter in a view is the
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
    history: Vec<HistoryRow>,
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
            self.history.clear();
            return Cmd::none();
        }
        match query_history(&sql_storage::connection()) {
            Ok(rows) => {
                self.history = rows;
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
            history: Vec::new(),
            history_enabled: true,
        };
        view.take_query(request.query);
        let cmd = view.reload_history(calculator);
        Ok((view, cmd))
    }

    fn update(&mut self, calculator: &CalculatorPlugin, event: Event<CalcMsg>) -> Cmd<CalcMsg> {
        match event {
            // Only the result is computed again: the host's matcher
            // filters the history.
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
            Event::SettingChanged { key, .. } if key == "historyEnabled" => {
                self.reload_history(calculator)
            }
            _ => Cmd::none(),
        }
    }

    fn view(&self) -> ui::Node<CalcMsg> {
        // The current result is an inline above the list: the first stop,
        // so Enter copies it. An error is an inline without actions,
        // still a stop, so a screen reader reads it.
        let current: Option<ui::Inline<CalcMsg>> = match &self.outcome {
            Some(Ok(result)) => Some(result_inline(&self.query, result, calc_copy)),
            Some(Err(message)) => Some(ui::inline(
                "error",
                message.as_str(),
                ui::content::error(message.as_str(), self.query.as_str()),
            )),
            None => None,
        };
        // The newest history goes out whole, and the matcher ranks the
        // rows against the query without a call per key.
        let history = ui::list("History")
            .items(&self.history, |row| row.id.as_str(), history_item)
            .filter_matcher()
            .empty(history_empty(self.history_enabled));
        ui::vstack()
            .gap(ui::Gap::Small)
            .when_some(current, |stack, inline| stack.child(inline))
            .when(self.outcome.is_none(), |stack| {
                stack.child(
                    ui::text("Type a math expression, such as 2 + 3 * 4 or sqrt(144)")
                        .caption()
                        .muted(),
                )
            })
            .child(history)
            .into()
    }

    fn subscriptions(&self) -> Sub<CalcMsg> {
        Sub::setting("historyEnabled")
    }
}

/// What the empty history list says: where copied results go, or, with
/// the history switched off, why none show and where to turn it on.
fn history_empty(history_enabled: bool) -> ui::Empty {
    if history_enabled {
        ui::empty("No calculations yet").description("Copied results show up here")
    } else {
        ui::empty("History is off")
            .description("Turn it on in the calculator's settings to keep copied results.")
    }
}

/// Enter and Cmd+C copy a history row; Cmd+Enter opens its entry view.
fn history_item(row: &HistoryRow) -> ui::Item<CalcMsg> {
    ui::item(row.id.as_str(), row.expression.as_str())
        .subtitle(row.result.as_str())
        .icon(Icon::HeroIcon("clock".into()))
        .accessory(ui::Accessory::time(row.computed_at_unix))
        .primary("Copy to Clipboard", calc_copy(row.copy_payload()))
        .copy(calc_copy(row.copy_payload()))
        .secondary("Show Details", CalcMsg::ShowEntry(row.id.clone()))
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

    fn view(&self) -> ui::Node<CalcMsg> {
        let Some(row) = &self.entry else {
            // An empty list's empty state is a stop, so a screen reader
            // reaches the sentence.
            let nothing: [HistoryRow; 0] = [];
            return ui::list("History entry")
                .items(&nothing, |row| row.id.as_str(), history_item)
                .empty(ui::empty("This calculation is no longer in the history"))
                .into();
        };
        let kind = match row.result_type {
            "boolean" => "Boolean",
            _ => "Number",
        };
        ui::vstack()
            .gap(ui::Gap::Medium)
            .child(
                result_inline(&row.expression, &row.as_result(), calc_copy).delete(
                    Action::labeled("Remove from History", CalcMsg::Remove(row.id.clone())),
                ),
            )
            .child(ui::facts([
                ("Expression", ui::FactValue::from(row.expression.as_str())),
                ("Type", ui::FactValue::from(kind)),
                (
                    "Calculated",
                    ui::time(row.computed_at_unix).relative().into(),
                ),
            ]))
            .into()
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
// Scheduled tasks (retention cleanup)
// =========================================================

/// Delete history rows older than the configured retention
/// period. Called by the host's scheduler at the cadence
/// declared in `manifest.toml`'s `[schedules.retention-cleanup]` table.
fn cleanup_expired_history(retention_days: u32) -> Result<(), String> {
    let days = retention_days.max(1);
    let db = sql_storage::connection();
    db.execute(
        "DELETE FROM calc_history \
         WHERE computed_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?)",
        &[SqlValue::Text(format!("-{days} days"))],
    )
    .map_err(|e| format!("delete expired: {e}"))?;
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
    computed_at_unix: i64,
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
            computed_at_unix: integer(columns.get(4)).unwrap_or_default(),
        })
    }
}

/// What a history row is read as, the stored kind included.
const HISTORY_COLUMNS: &str =
    "id, expression, result, result_type, CAST(strftime('%s', computed_at) AS INTEGER)";

/// The newest history, at most as many rows as a view's list holds:
/// older rows would be cut by the host anyway, and the matcher filters
/// what is sent.
fn query_history(db: &SqlHandle) -> Result<Vec<HistoryRow>, String> {
    let rows = db
        .query(
            &format!(
                "SELECT {HISTORY_COLUMNS} FROM calc_history ORDER BY computed_at DESC LIMIT ?"
            ),
            &[SqlValue::Integer(
                i64::try_from(LIST_ITEMS).expect("the list cap fits an integer"),
            )],
        )
        .map_err(|e| format!("read the history: {e}"))?;
    Ok(rows
        .iter()
        .filter_map(|columns| HistoryRow::from_columns(columns))
        .collect())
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

// =========================================================
// Tests — pure compute paths only
//
// Storage and settings tests live in the integration test
// fixture (still pending) — those need a real wasmtime host
// to wire up the WIT imports. The tests below cover the
// expression evaluator and the heuristic detector, which
// are pure functions with no host dependencies.
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use torchsnap_gadget_sdk::model;

    #[test]
    fn the_settings_stats_reply_lists_the_history_entries_as_a_row() {
        assert_eq!(
            serde_json::Value::from(settings_stats_reply(1234)),
            json!({ "rows": [{ "label": "History entries", "value": "1234" }] })
        );
    }

    fn row(id: &str, expression: &str, result: &str, result_type: &'static str) -> HistoryRow {
        HistoryRow {
            id: id.into(),
            expression: expression.into(),
            result: result.into(),
            result_type,
            computed_at_unix: 1_700_000_000,
        }
    }

    #[test]
    fn history_rows_copy_on_enter_and_on_cmd_c_and_show_details_on_cmd_enter() {
        let item = history_item(&row("1", "6*7", "42", "number"));
        let actions = item.actions();
        let command = CalcMsg::Copy {
            expression: "6*7".into(),
            result: "42".into(),
            result_type: "number".into(),
        };
        let primary = actions.primary.as_ref().expect("primary copies");
        assert_eq!(primary.label.as_deref(), Some("Copy to Clipboard"));
        assert_eq!(primary.command, command);
        let copy = actions.copy.as_ref().expect("copy slot filled");
        assert_eq!(copy.label, None);
        assert_eq!(copy.command, command);
        let details = actions.secondary.as_ref().expect("details");
        assert_eq!(details.label.as_deref(), Some("Show Details"));
        assert_eq!(details.command, CalcMsg::ShowEntry("1".into()));
    }

    // ----- the gadget against the fakes ----------------------

    use torchsnap_gadget_sdk::logging::Level;
    use torchsnap_gadget_sdk::testing::{self, Fakes};

    fn started() -> testing::TestGadget<CalculatorPlugin> {
        testing::start::<CalculatorPlugin>().expect("the calculator starts")
    }

    /// The titles of the calculator view's history, as a fresh `=` lists it.
    fn history_titles(gadget: &testing::TestGadget<CalculatorPlugin>) -> Vec<String> {
        let session =
            testing::open::<CalcView>(gadget, OpenRequest::new("")).expect("the view opens");
        let titles = session
            .item_titles()
            .into_iter()
            .map(str::to_owned)
            .collect();
        session.close();
        titles
    }

    fn copy(expression: &str, result: &str) -> GadgetEvent<Command> {
        GadgetEvent::Msg(Command::Copy {
            expression: expression.into(),
            result: result.into(),
            result_type: "number".into(),
        })
    }

    fn errors() -> Vec<String> {
        Fakes::current()
            .take_logs()
            .into_iter()
            .filter(|record| record.level as u8 == Level::Error as u8)
            .map(|record| record.message)
            .collect()
    }

    fn settings_of(gadget: &mut testing::TestGadget<CalculatorPlugin>) -> (bool, bool, u32) {
        testing::with_gadget(gadget, |calculator| {
            (
                calculator.heuristic_enabled,
                calculator.history_enabled,
                calculator.retention_days,
            )
        })
    }

    #[test]
    fn start_reads_the_settings_the_host_holds() {
        assert_eq!(settings_of(&mut started()), (true, true, 30));
        let mut gadget = testing::start_with::<CalculatorPlugin>(|fakes| {
            fakes.set_setting("historyEnabled", "false");
            fakes.set_setting("retentionDays", "7");
        })
        .expect("starts");
        assert_eq!(settings_of(&mut gadget), (true, false, 7));
    }

    #[test]
    fn a_changed_setting_reaches_the_value() {
        let mut gadget = started();
        for (key, value) in [
            ("heuristicEnabled", serde_json::json!(false)),
            ("historyEnabled", serde_json::json!(false)),
            ("retentionDays", serde_json::json!(90)),
        ] {
            let cmd = testing::update(
                &mut gadget,
                GadgetEvent::SettingChanged {
                    key: key.into(),
                    value,
                },
            );
            assert!(cmd.effects().is_empty());
        }
        assert_eq!(settings_of(&mut gadget), (false, false, 90));
    }

    #[test]
    fn a_setting_of_the_wrong_type_or_an_unknown_key_changes_nothing() {
        let mut gadget = started();
        for (key, value) in [
            ("historyEnabled", serde_json::json!("yes")),
            ("retentionDays", serde_json::json!(-3)),
            ("somethingElse", serde_json::json!(true)),
        ] {
            let _ = testing::update(
                &mut gadget,
                GadgetEvent::SettingChanged {
                    key: key.into(),
                    value,
                },
            );
        }
        assert_eq!(settings_of(&mut gadget), (true, true, 30));
    }

    #[test]
    fn a_search_behind_any_prefix_takes_no_part() {
        let gadget = started();
        for prefix in ["?", "="] {
            assert!(
                testing::query_with_prefix(&gadget, prefix, "6*7")
                    .0
                    .is_nothing(),
                "{prefix}"
            );
        }
    }

    /// The inline view of the answer to `query`, as the host takes it.
    fn inline_of(
        gadget: &testing::TestGadget<CalculatorPlugin>,
        query: &str,
    ) -> model::ValidInline<Icon> {
        let (response, _) = testing::query(gadget, query);
        assert!(response.rows().is_empty(), "the answer has no rows");
        testing::validate(&response)
            .expect("the host takes the answer")
            .inline
            .unwrap_or_else(|| panic!("{query:?} answers an inline view"))
    }

    #[test]
    fn math_without_a_prefix_answers_with_its_value_above_the_results() {
        let gadget = started();

        let inline = inline_of(&gadget, "2+2");

        assert_eq!((inline.key(), inline.title()), ("result", "4"));
        assert_eq!(inline.score(), 1_000);
        assert_eq!(testing::content_text(inline.content()), ["4", "2+2"]);
        let actions = inline.actions();
        let primary = actions.primary.as_ref().expect("Enter copies");
        assert_eq!(primary.label.as_deref(), Some("Copy to Clipboard"));
        assert!(actions.copy.is_some(), "Cmd+C copies");
        assert_eq!(
            actions
                .secondary
                .as_ref()
                .and_then(|open| open.label.as_deref()),
            Some("Open in Calculator")
        );
    }

    #[test]
    fn a_comparison_answers_true_or_false_in_the_accent_tone() {
        let gadget = started();

        let inline = inline_of(&gadget, "2<3");

        assert_eq!(inline.title(), "true");
        let model::ValidKind::Stack { children, .. } = inline.content().kind() else {
            panic!("the value and its expression stand in a stack");
        };
        let model::ValidKind::Text { tone, .. } = children[0].kind() else {
            panic!("the value is a text");
        };
        assert_eq!(*tone, ui::Tone::Accent);
    }

    #[test]
    fn a_number_answers_in_the_normal_tone() {
        let gadget = started();
        let inline = inline_of(&gadget, "6*7");
        let model::ValidKind::Stack { children, .. } = inline.content().kind() else {
            panic!("the value and its expression stand in a stack");
        };
        let model::ValidKind::Text { tone, .. } = children[0].kind() else {
            panic!("the value is a text");
        };
        assert_eq!(*tone, ui::Tone::Normal);
    }

    #[test]
    fn text_that_is_no_math_or_does_not_evaluate_takes_no_part() {
        let gadget = started();
        // The second looks like math to the heuristic but does not
        // evaluate; the calculator shows nothing rather than an error.
        for query in ["hello", "2+2+"] {
            assert!(testing::query(&gadget, query).0.is_nothing(), "{query}");
        }
    }

    #[test]
    fn with_the_heuristic_off_math_takes_no_part() {
        let gadget = testing::start_with::<CalculatorPlugin>(|fakes| {
            fakes.set_setting("heuristicEnabled", "false");
        })
        .expect("starts");
        assert!(testing::query(&gadget, "2+2").0.is_nothing());
    }

    #[test]
    fn enter_on_a_comparison_copies_it_and_records_it_as_a_boolean() {
        let mut gadget = started();
        let (response, _) = testing::query(&gadget, "2<3");
        let enter = response
            .inline
            .as_ref()
            .and_then(|inline| inline.inline.actions().primary.as_ref())
            .map(|action| action.command.clone())
            .expect("the inline view runs on Enter");

        let cmd = testing::update(&mut gadget, GadgetEvent::Msg(enter));

        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        assert_eq!(testing::clipboard_text().as_deref(), Some("true"));
        let rows = sql_storage::connection()
            .query("SELECT expression, result_type FROM calc_history", &[])
            .expect("the history reads");
        let recorded: Vec<(Option<String>, Option<String>)> = rows
            .iter()
            .map(|columns| (expect_text(columns.first()), expect_text(columns.get(1))))
            .collect();
        assert_eq!(
            recorded,
            [(Some("2<3".to_owned()), Some("boolean".to_owned()))]
        );
    }

    #[test]
    fn the_inline_view_is_the_value_over_its_expression() {
        let command =
            r#""{\"Copy\":{\"expression\":\"2+2\",\"result\":\"4\",\"result_type\":\"number\"}}""#;
        let open = r#""{\"OpenCalculator\":\"2+2\"}""#;
        let expected = [
            format!(
                "ts.inline #result title=\"4\" score=1000 \
                 action.primary.label=\"Copy to Clipboard\" \
                 action.primary.command={command} \
                 action.secondary.label=\"Open in Calculator\" \
                 action.secondary.command={open} action.copy.command={command}"
            ),
            r#"  ts.stack axis="vertical" gap="medium" align="start""#.to_owned(),
            r#"    ts.text text="4" style="display" tone="normal""#.to_owned(),
            r#"    ts.text text="2+2" style="caption" tone="muted""#.to_owned(),
        ];
        let gadget = started();
        let (response, _) = testing::query(&gadget, "2+2");
        let inline = response.inline.as_ref().expect("an inline view");
        assert_eq!(testing::dump(inline), expected.join("\n") + "\n");
    }

    #[test]
    fn the_manifest_asks_for_the_inline_view() {
        let manifest = include_str!("../manifest.toml");
        let permissions = manifest
            .split("[permissions]")
            .nth(1)
            .and_then(|rest| rest.split("\n[").next())
            .expect("the manifest has a permissions table");
        assert!(
            permissions
                .lines()
                .any(|line| line.trim() == "inline-view = true"),
            "{permissions}"
        );
    }

    #[test]
    fn copying_a_history_row_writes_the_clipboard_records_it_and_dismisses() {
        let mut gadget = started();
        let cmd = testing::update(&mut gadget, copy("2+2", "4"));
        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        assert_eq!(testing::clipboard_text().as_deref(), Some("4"));
        assert_eq!(history_titles(&gadget), ["2+2"]);
    }

    #[test]
    fn with_history_off_a_copy_is_not_recorded_and_the_view_lists_nothing() {
        let mut gadget = testing::start_with::<CalculatorPlugin>(|fakes| {
            fakes.set_setting("historyEnabled", "false");
        })
        .expect("starts");
        let _ = testing::update(&mut gadget, copy("2+2", "4"));
        assert_eq!(testing::clipboard_text().as_deref(), Some("4"));
        assert!(history_titles(&gadget).is_empty());
        assert_eq!(stats_rows(&gadget)["rows"][0]["value"], "0");
    }

    #[test]
    fn a_failing_clipboard_shows_the_error_and_records_nothing() {
        let mut gadget = started();
        Fakes::current().fail_clipboard(true);
        let cmd = testing::update(&mut gadget, copy("2+2", "4"));
        match cmd.effects().as_slice() {
            [Effect::ShowMessage(text)] => {
                assert!(text.starts_with("copy to clipboard: "), "{text}")
            }
            other => panic!("expected the failure message, got {other:?}"),
        }
        assert!(errors().is_empty());
        assert!(history_titles(&gadget).is_empty());
    }

    fn stats_rows(gadget: &testing::TestGadget<CalculatorPlugin>) -> serde_json::Value {
        serde_json::Value::from(testing::stats(gadget, "stats").expect("the stats item answers"))
    }

    #[test]
    fn the_statistics_item_counts_the_history_entries() {
        let mut gadget = started();
        assert_eq!(
            stats_rows(&gadget),
            json!({ "rows": [{ "label": "History entries", "value": "0" }] })
        );
        let _ = testing::update(&mut gadget, copy("2+2", "4"));
        let _ = testing::update(&mut gadget, copy("6*7", "42"));
        assert_eq!(
            stats_rows(&gadget),
            json!({ "rows": [{ "label": "History entries", "value": "2" }] })
        );
    }

    #[test]
    fn a_statistics_item_the_calculator_does_not_declare_is_an_error() {
        let gadget = started();
        assert_eq!(
            testing::stats(&gadget, "settings_nope").map(|_| ()),
            Err("gadget has no statistics: settings_nope".to_string())
        );
    }

    #[test]
    fn the_clear_action_empties_the_history_and_has_nothing_to_say() {
        let mut gadget = started();
        let _ = testing::update(&mut gadget, copy("2+2", "4"));
        let cmd = testing::update(
            &mut gadget,
            GadgetEvent::SettingsAction("clear-history".into()),
        );
        assert!(cmd.effects().is_empty(), "{cmd:?}");
        assert!(history_titles(&gadget).is_empty());
        assert_eq!(
            stats_rows(&gadget),
            json!({ "rows": [{ "label": "History entries", "value": "0" }] })
        );
    }

    #[test]
    fn the_clear_action_works_while_the_history_is_switched_off() {
        let mut gadget = started();
        let _ = testing::update(&mut gadget, copy("2+2", "4"));
        let _ = testing::update(
            &mut gadget,
            GadgetEvent::SettingChanged {
                key: "historyEnabled".into(),
                value: json!(false),
            },
        );
        let _ = testing::update(
            &mut gadget,
            GadgetEvent::SettingsAction("clear-history".into()),
        );
        assert_eq!(
            stats_rows(&gadget),
            json!({ "rows": [{ "label": "History entries", "value": "0" }] })
        );
    }

    #[test]
    fn a_clear_that_fails_returns_its_reason_as_a_message_and_logs_no_error() {
        let mut gadget = started();
        sql_storage::connection()
            .execute("DROP TABLE calc_history", &[])
            .expect("drops");
        let cmd = testing::update(
            &mut gadget,
            GadgetEvent::SettingsAction("clear-history".into()),
        );
        match cmd.effects().as_slice() {
            [Effect::ShowMessage(text)] => assert!(text.starts_with("delete: "), "{text}"),
            other => panic!("expected the failure message, got {other:?}"),
        }
        assert!(errors().is_empty());
    }

    #[test]
    fn an_action_the_calculator_does_not_declare_says_so() {
        let mut gadget = started();
        let cmd = testing::update(
            &mut gadget,
            GadgetEvent::SettingsAction("settings_nope".into()),
        );
        assert_eq!(
            cmd.effects(),
            [Effect::ShowMessage(
                "unknown settings action: settings_nope".into()
            )]
        );
    }

    #[test]
    fn the_retention_task_deletes_only_the_rows_older_than_the_setting() {
        let mut gadget = started();
        let db = sql_storage::connection();
        db.execute(
            "INSERT INTO calc_history (id, expression, result, result_type, computed_at, content_hash) \
             VALUES ('old', 'old', '1', 'number', '2000-01-01T00:00:00.000Z', 'h1')",
            &[],
        )
        .expect("inserts the old row");
        let _ = testing::update(&mut gadget, copy("fresh", "2"));
        let cmd = testing::update(
            &mut gadget,
            GadgetEvent::Scheduled("retention-cleanup".into()),
        );
        assert!(cmd.effects().is_empty());
        assert_eq!(history_titles(&gadget), ["fresh"]);
    }

    #[test]
    fn a_retention_task_that_cannot_run_reports_an_error() {
        let mut gadget = started();
        sql_storage::connection()
            .execute("DROP TABLE calc_history", &[])
            .expect("drops");
        let _ = testing::update(
            &mut gadget,
            GadgetEvent::Scheduled("retention-cleanup".into()),
        );
        let _ = testing::update(&mut gadget, GadgetEvent::Scheduled("nightly".into()));
        let reported = errors();
        assert!(
            reported.iter().any(|m| m.contains("delete expired")),
            "{reported:?}"
        );
        assert!(
            reported.iter().any(|m| m.contains("unknown task: nightly")),
            "{reported:?}"
        );
    }

    #[test]
    fn history_rows_show_the_expression_over_its_result() {
        let item = history_item(&row("7", "6*7", "42", "number"));
        assert_eq!(item.key(), "7");
        assert_eq!(item.title_text(), "6*7");
        assert_eq!(item.subtitle_text(), Some("42"));
        assert_eq!(item.icon_ref(), Some(&Icon::HeroIcon("clock".into())));
    }

    #[test]
    fn result_kind_keeps_booleans_and_treats_everything_else_as_number() {
        assert_eq!(result_kind("boolean"), "boolean");
        assert_eq!(result_kind("number"), "number");
        assert_eq!(result_kind(""), "number");
        assert_eq!(result_kind("Boolean"), "number");
    }

    #[test]
    fn basic_arithmetic() {
        let r = evaluate("2 + 3").unwrap();
        assert_eq!(r.value, "5");
        assert_eq!(r.result_type, "number");
    }

    // The pinned evalexpr release parses hex literals but not binary or
    // octal ones. These tests pin that set, so a dependency change that
    // alters it fails here.
    #[test]
    fn hex_literals_evaluate() {
        let r = evaluate("0xff + 1").unwrap();
        assert_eq!(r.value, "256");
    }

    #[test]
    fn binary_literals_are_rejected() {
        assert!(evaluate("0b101").is_err());
    }

    #[test]
    fn octal_literals_are_rejected() {
        assert!(evaluate("0o17").is_err());
    }

    #[test]
    fn float_division() {
        let r = evaluate("1 / 2").unwrap();
        assert_eq!(r.value, "0.5");
    }

    #[test]
    fn integer_display() {
        let r = evaluate("2^3").unwrap();
        assert_eq!(r.value, "8");
    }

    #[test]
    fn boolean_comparison() {
        let r = evaluate("4 > 2").unwrap();
        assert_eq!(r.value, "true");
        assert_eq!(r.result_type, "boolean");
    }

    #[test]
    fn intra_expression_variables() {
        let r = evaluate("a = 5; a + 1").unwrap();
        assert_eq!(r.value, "6");
    }

    #[test]
    fn math_function() {
        let r = evaluate("sqrt(144)").unwrap();
        assert_eq!(r.value, "12");
    }

    #[test]
    fn incomplete_expression() {
        assert!(evaluate("3+").is_err());
    }

    #[test]
    fn parse_error() {
        assert!(evaluate("abc").is_err());
    }

    #[test]
    fn scientific_notation_large() {
        let r = evaluate("10^16").unwrap();
        assert!(
            r.value.contains('e'),
            "expected scientific notation: {}",
            r.value
        );
    }

    #[test]
    fn heuristic_binary_op() {
        assert!(try_extract_math("20+24").is_some());
        assert!(try_extract_math("3 * 4").is_some());
    }

    #[test]
    fn heuristic_comparison() {
        assert!(try_extract_math("4 > 2").is_some());
        assert!(try_extract_math("1 == 1").is_some());
    }

    #[test]
    fn heuristic_math_fn() {
        assert!(try_extract_math("sin(20)").is_some());
        assert!(try_extract_math("sqrt(144)").is_some());
    }

    #[test]
    fn heuristic_paren_expr() {
        assert!(try_extract_math("(3+4)*2").is_some());
    }

    #[test]
    fn heuristic_no_match_bare_number() {
        assert!(try_extract_math("2024").is_none());
    }

    #[test]
    fn heuristic_no_match_unary_minus() {
        assert!(try_extract_math("-5").is_none());
    }

    #[test]
    fn heuristic_no_match_app_name() {
        assert!(try_extract_math("VS Code 2").is_none());
    }

    #[test]
    fn heuristic_no_match_version_string() {
        assert!(try_extract_math("v1.2.3").is_none());
    }

    // ----- the views ------------------------------------------

    fn calc_view(
        gadget: &testing::TestGadget<CalculatorPlugin>,
        query: &str,
    ) -> testing::TestSession<CalcView> {
        testing::open::<CalcView>(gadget, OpenRequest::new(query)).expect("the view opens")
    }

    /// Writes `count` history rows, the newest last, as copies would.
    fn seed_history(count: usize) {
        let db = sql_storage::connection();
        for index in 0..count {
            db.execute(
                "INSERT INTO calc_history (id, expression, result, result_type, computed_at, content_hash) \
                 VALUES (?, ?, ?, 'number', strftime('%Y-%m-%dT%H:%M:%fZ', '2024-01-01', ?), ?)",
                &[
                    SqlValue::Text(format!("id{index:04}")),
                    SqlValue::Text(format!("{index}+0")),
                    SqlValue::Text(index.to_string()),
                    SqlValue::Text(format!("+{index} seconds")),
                    SqlValue::Text(format!("hash{index}")),
                ],
            )
            .expect("a history row inserts");
        }
    }

    #[test]
    fn the_calculator_has_no_search_prefix_and_its_view_takes_equals() {
        assert!(<CalculatorPlugin as Gadget>::PREFIXES.is_empty());
        let views = <CalculatorPlugin as torchsnap_gadget_sdk::GadgetViews>::views();
        let prefixes: Vec<(&str, Option<&str>)> = views
            .iter()
            .map(|view| (view.name.as_str(), view.prefix.as_deref()))
            .collect();
        assert_eq!(prefixes, [("calc", Some("=")), ("entry", None)]);
    }

    #[test]
    fn typing_an_expression_shows_its_result_first() {
        let gadget = started();
        let mut session = calc_view(&gadget, "");
        assert!(session.tree().inline().is_none(), "nothing typed yet");

        let _ = session.query("6*7");

        let inline = session.tree().inline().expect("the result");
        assert_eq!((inline.key(), inline.title()), ("result", "42"));
        assert!(
            session.outline()[0].starts_with("option \"42"),
            "the first stop"
        );
    }

    #[test]
    fn an_expression_that_does_not_evaluate_shows_its_error_as_a_stop_without_actions() {
        let gadget = started();
        let session = calc_view(&gadget, "2+");
        let inline = session.tree().inline().expect("the error");
        assert_eq!(inline.key(), "error");
        assert!(inline.actions().primary.is_none());
    }

    #[test]
    fn copying_from_the_view_dismisses_and_records_the_history() {
        let gadget = started();
        let mut session = calc_view(&gadget, "6*7");

        let cmd = session.run_slot("result", Slot::Primary);

        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        assert_eq!(testing::clipboard_text().as_deref(), Some("42"));
        session.close();
        assert_eq!(history_titles(&gadget), ["6*7"]);
    }

    #[test]
    fn a_history_row_opens_the_entry_view_on_top() {
        let mut gadget = started();
        let _ = testing::update(&mut gadget, copy("1+1", "2"));
        let mut session = calc_view(&gadget, "");
        let key = session.item_keys()[0].to_owned();

        let cmd = session.run_slot(&key, Slot::Secondary);

        assert_eq!(
            cmd.effects(),
            [Effect::OpenView(
                ViewRequest::new::<EntryView>().argument(key.clone())
            )]
        );
        session.close();
        let entry = testing::open::<EntryView>(&gadget, OpenRequest::new("").with_argument(key))
            .expect("the entry view opens");
        assert_eq!(entry.tree().inline().expect("the result").title(), "2");
    }

    #[test]
    fn copying_a_result_from_the_entry_view_dismisses_the_launcher() {
        let mut gadget = started();
        let _ = testing::update(&mut gadget, copy("1+1", "2"));
        let key = calc_view(&gadget, "").item_keys()[0].to_owned();
        let mut entry =
            testing::open::<EntryView>(&gadget, OpenRequest::new("").with_argument(key))
                .expect("the entry view opens");

        let cmd = entry.run_slot("result", Slot::Copy);

        assert_eq!(cmd.effects(), [Effect::Dismiss]);
        assert_eq!(testing::clipboard_text().as_deref(), Some("2"));
    }

    #[test]
    fn the_whole_history_is_listed_newest_first_for_the_matcher() {
        let gadget = started();
        seed_history(150);
        let session = calc_view(&gadget, "");
        let collection = session.collection().expect("the history list");
        assert_eq!(collection.total(), 150);
        assert_eq!(
            collection.filter(),
            model::Filter::Matcher,
            "the host filters it"
        );
        assert_eq!(session.items()[0].key(), "id0149", "the newest first");
    }

    #[test]
    fn at_most_a_lists_worth_of_history_is_read() {
        let gadget = started();
        seed_history(600);
        let session = calc_view(&gadget, "");
        assert_eq!(session.collection().expect("the history list").total(), 512);
    }

    #[test]
    fn a_stored_boolean_reaches_the_row_and_the_entry_view() {
        let mut gadget = started();
        let _ = testing::update(
            &mut gadget,
            GadgetEvent::Msg(Command::Copy {
                expression: "2<3".into(),
                result: "true".into(),
                result_type: "boolean".into(),
            }),
        );
        let session = calc_view(&gadget, "");
        let item = session.items()[0];
        assert_eq!(
            item.actions()
                .primary
                .as_ref()
                .map(|action| action.command.clone()),
            Some(
                serde_json::to_string(&CalcMsg::Copy {
                    expression: "2<3".into(),
                    result: "true".into(),
                    result_type: "boolean".into(),
                })
                .expect("encodes")
            )
        );
    }

    #[test]
    fn the_inline_from_search_offers_open_in_calculator() {
        let mut gadget = started();
        let (response, _) = testing::query(&gadget, "2+2");
        let open = response
            .inline
            .as_ref()
            .and_then(|inline| inline.inline.actions().secondary.as_ref())
            .map(|action| action.command.clone())
            .expect("a secondary action");

        let cmd = testing::update(&mut gadget, GadgetEvent::Msg(open));

        assert_eq!(
            cmd.effects(),
            [Effect::OpenView(
                ViewRequest::new::<CalcView>().query("2+2")
            )]
        );
    }

    #[test]
    fn removing_an_entry_closes_the_entry_view() {
        let mut gadget = started();
        let _ = testing::update(&mut gadget, copy("1+1", "2"));
        let key = calc_view(&gadget, "").item_keys()[0].to_owned();
        let mut entry =
            testing::open::<EntryView>(&gadget, OpenRequest::new("").with_argument(key.clone()))
                .expect("the entry view opens");

        let cmd = entry.run_slot("result", Slot::Delete);

        assert_eq!(cmd.effects(), [Effect::CloseView]);
        assert!(history_titles(&gadget).is_empty());
    }

    #[test]
    fn an_entry_deleted_meanwhile_shows_the_empty_state() {
        let gadget = started();
        let entry = testing::open::<EntryView>(&gadget, OpenRequest::new("").with_argument("gone"))
            .expect("the entry view opens");
        assert_eq!(
            entry.outline(),
            ["option \"This calculation is no longer in the history\" 1 of 1"]
        );
    }

    #[test]
    fn clearing_the_history_notifies_open_calc_views() {
        let mut gadget = started();
        let _ = testing::update(&mut gadget, copy("1+1", "2"));
        let mut session = calc_view(&gadget, "");

        let _ = testing::update(
            &mut gadget,
            GadgetEvent::SettingsAction("clear-history".into()),
        );

        let notified = Fakes::current().notified();
        assert_eq!(notified.len(), 1, "{notified:?}");
        let _ = session.notify(&CalcMsg::HistoryChanged);
        assert!(
            session.item_keys().is_empty(),
            "the view read the history again"
        );
    }

    #[test]
    fn the_retention_cleanup_notifies_open_calc_views() {
        let mut gadget = started();
        let _ = testing::update(
            &mut gadget,
            GadgetEvent::Scheduled("retention-cleanup".into()),
        );
        assert_eq!(Fakes::current().notified().len(), 1);
    }

    #[test]
    fn switching_the_history_off_empties_an_open_view() {
        let mut gadget = started();
        let _ = testing::update(&mut gadget, copy("1+1", "2"));
        let mut session = calc_view(&gadget, "");
        assert_eq!(session.item_keys().len(), 1);
        assert_eq!(session.subscriptions(), Sub::setting("historyEnabled"));

        let _ = testing::update(
            &mut gadget,
            GadgetEvent::SettingChanged {
                key: "historyEnabled".into(),
                value: json!(false),
            },
        );
        let _ = session.setting("historyEnabled", json!(false));

        assert!(session.item_keys().is_empty());
    }

    #[test]
    fn the_calc_view_is_called_calculator() {
        use torchsnap_gadget_sdk::ViewInfo;
        assert_eq!(
            ViewInfo::of::<CalcView>().shown_name(),
            "Calculator",
            "the Settings page names the view by it"
        );
    }

    /// The empty list's title and description, as the view draws them.
    fn empty_state(session: &testing::TestSession<CalcView>) -> (String, Option<String>) {
        let empty = session
            .tree()
            .collection()
            .and_then(|collection| collection.empty())
            .expect("the history list has an empty state");
        (
            empty.title().to_owned(),
            empty.description().map(str::to_owned),
        )
    }

    #[test]
    fn an_empty_history_says_where_copied_results_go() {
        let gadget = started();
        let session = calc_view(&gadget, "");
        assert_eq!(
            empty_state(&session),
            (
                "No calculations yet".to_owned(),
                Some("Copied results show up here".to_owned())
            )
        );
    }

    #[test]
    fn with_history_off_the_empty_list_says_so_and_where_to_turn_it_on() {
        let gadget = testing::start_with::<CalculatorPlugin>(|fakes| {
            fakes.set_setting("historyEnabled", "false");
        })
        .expect("starts");
        let session = calc_view(&gadget, "");
        assert_eq!(
            empty_state(&session),
            (
                "History is off".to_owned(),
                Some("Turn it on in the calculator's settings to keep copied results.".to_owned())
            )
        );
    }

    #[test]
    fn switching_the_history_off_in_an_open_view_changes_its_empty_state() {
        let mut gadget = started();
        let mut session = calc_view(&gadget, "");
        let _ = testing::update(
            &mut gadget,
            GadgetEvent::SettingChanged {
                key: "historyEnabled".into(),
                value: json!(false),
            },
        );
        let _ = session.setting("historyEnabled", json!(false));

        assert_eq!(empty_state(&session).0, "History is off");
    }
}
