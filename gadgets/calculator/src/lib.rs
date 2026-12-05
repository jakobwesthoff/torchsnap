// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Calculator Gadget (WASM port)
//
// Evaluates math expressions inline using `evalexpr`.
//
// Two modes:
//
// - Prefix mode (`=`): exclusive routing. The gadget returns
//   `CustomUI { view = "history" }` from `search()`, with the
//   history rows as `results`. The launcher shows the rows
//   and draws no view (ADR 0078).
//
// - Heuristic mode (no prefix): the gadget's `search()`
//   detects math-looking queries via regex heuristics and
//   returns `InlineUI { view = "result" }` with no rows. The
//   launcher draws no view (ADR 0078), so nothing shows.
//
// History is persisted to per-gadget SQLite via the WIT
// `sql` host import. Retention cleanup runs as a scheduled
// background task declared in `manifest.toml` — no
// dedicated cleanup thread (which would be impossible
// anyway since `wasm32-wasip2` has no thread support).
//
// Settings (`heuristicEnabled`, `historyEnabled`,
// `retentionDays`) are read at `enable()` time and refreshed
// reactively via `on_setting_changed`.
// =========================================================

use std::cell::Cell;
use std::sync::LazyLock;

use evalexpr::{Node, Operator, Value, build_operator_tree};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::{SqlHandle, SqlValue};

// =========================================================
// Constants
// =========================================================

/// Maximum number of history entries returned by a search.
const HISTORY_LIMIT: i64 = 100;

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
// Reactive setting cache
//
// `wasm32-wasip2` is single-threaded, so cell-based interior
// mutability is sufficient — there is no second thread that
// could observe a torn write. The `enable` lifecycle method
// seeds these from the host's settings store; the
// `on_setting_changed` lifecycle method refreshes them when
// the user toggles a setting.
// =========================================================

thread_local! {
    static HEURISTIC_ENABLED: Cell<bool> = const { Cell::new(true) };
    static HISTORY_ENABLED: Cell<bool> = const { Cell::new(true) };
    static RETENTION_DAYS: Cell<u32> = const { Cell::new(30) };
}

// =========================================================
// Gadget trait wiring
// =========================================================

struct CalculatorPlugin;
define_legacy_gadget!(CalculatorPlugin);

impl Lifecycle for CalculatorPlugin {
    fn enable() -> Result<(), String> {
        // Seed the in-memory cache from the settings store
        // (or from the manifest defaults if the store has no
        // user values yet). On_setting_changed below
        // refreshes these reactively when the user toggles
        // a control in the settings panel.
        HEURISTIC_ENABLED.with(|c| c.set(settings::get_or("heuristicEnabled", true)));
        HISTORY_ENABLED.with(|c| c.set(settings::get_or("historyEnabled", true)));
        RETENTION_DAYS.with(|c| c.set(settings::get_or::<u32>("retentionDays", 30)));

        info!("Calculator enabled");
        Ok(())
    }

    fn disable() {
        info!("Calculator disabled");
    }

    fn on_setting_changed(key: String, value: String) {
        match key.as_str() {
            "heuristicEnabled" => {
                if let Ok(v) = serde_json::from_str::<bool>(&value) {
                    HEURISTIC_ENABLED.with(|c| c.set(v));
                }
            }
            "historyEnabled" => {
                if let Ok(v) = serde_json::from_str::<bool>(&value) {
                    HISTORY_ENABLED.with(|c| c.set(v));
                }
            }
            "retentionDays" => {
                if let Ok(v) = serde_json::from_str::<u32>(&value) {
                    RETENTION_DAYS.with(|c| c.set(v));
                }
            }
            _ => {}
        }
    }
}

/// What a history row's actions do: copy its stored result and
/// record it in the history again, like the views' `copy`
/// message.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum Command {
    Copy { expression: String, result: String },
}

/// A history row shows the expression with its result below. Enter
/// and Cmd+C both copy it.
fn history_row(id: String, expression: String, result: String) -> ui::Item<Command> {
    let copy = || Command::Copy {
        expression: expression.clone(),
        result: result.clone(),
    };
    ui::item(id, expression.as_str())
        .subtitle(result.as_str())
        .icon(Icon::HeroIcon("clock".into()))
        .primary("Copy to Clipboard", copy())
        .copy(copy())
}

// Calculator is purely query-driven: `entries()` keeps the
// trait's empty default, which keeps it out of the always-on
// result list.
impl Search for CalculatorPlugin {
    type Command = Command;

    fn search(query: String, matched_prefix: Option<String>) -> SearchResponse<Command> {
        match matched_prefix.as_deref() {
            Some("=") => prefix_mode_search(&query),
            None => heuristic_mode_search(&query),
            _ => SearchResponse::nothing(),
        }
    }

    fn execute(command: Command) -> Result<Cmd<Never>, String> {
        match command {
            // History rows store no result type; they render and
            // are recorded as numbers.
            Command::Copy { expression, result } => copy_method(CopyPayload {
                expression,
                result,
                result_type: "number".to_string(),
            })?,
        };
        Ok(Cmd::dismiss())
    }
}

// =========================================================
// Search mode dispatch
// =========================================================

/// Prefix-mode search (`=` typed). Answers the history rows that
/// match the typed expression, or no rows when history is disabled.
fn prefix_mode_search(query: &str) -> SearchResponse<Command> {
    if !HISTORY_ENABLED.with(Cell::get) {
        return SearchResponse::results(vec![]);
    }
    let db = sql_storage::connection();
    SearchResponse::results(query_history(&db, query))
}

/// Heuristic-mode search (no prefix). Math-looking queries are
/// detected and evaluated, but the launcher has no row to show the
/// result in, so the gadget takes no part in the query either way.
fn heuristic_mode_search(query: &str) -> SearchResponse<Command> {
    if !HEURISTIC_ENABLED.with(Cell::get) {
        return SearchResponse::nothing();
    }

    // TODO(01M7V7W0VK9W001NX91FQWVQM6-show-a-gadget-drawn-inline-view-above-the-results-and-give-the.md):
    // the evaluation is discarded until the inline view can show it.
    if let Some(expr) = try_extract_math(query) {
        let _ = evaluate(expr);
    }
    SearchResponse::nothing()
}

// =========================================================
// Messaging
// =========================================================

/// Every message the calculator answers: `copy` from its former
/// launcher views, and the two of its settings page.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(tag = "method", content = "payload", rename_all = "snake_case")]
enum Request {
    /// Copy a result to the clipboard and record it in the
    /// history.
    Copy(CopyPayload),
    /// Statistics for the host's settings page: rows of label and
    /// value text.
    SettingsStats,
    /// Wipe the history table for the host's settings page, which asks
    /// for confirmation first. Answers `{}`.
    SettingsClearHistory,
}

impl Messaging for CalculatorPlugin {
    type Request = Request;

    fn handle(request: Request) -> Result<serde_json::Value, String> {
        match request {
            Request::Copy(payload) => copy_method(payload),
            Request::SettingsStats => {
                history_entry_count().map(|count| settings_stats_reply(count).into())
            }
            Request::SettingsClearHistory => clear_history().map(|()| ActionReply::done().into()),
        }
    }
}

/// Payload of `copy`. Field names are the JSON keys of the message.
#[derive(Debug, Deserialize, PartialEq)]
struct CopyPayload {
    expression: String,
    result: String,
    #[serde(rename = "resultType")]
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

fn copy_method(req: CopyPayload) -> Result<serde_json::Value, String> {
    clipboard::write_text(&req.result).map_err(|e| format!("copy to clipboard: {e}"))?;

    // The copy has already happened, so a failing history write
    // is logged instead of reported: the view would otherwise
    // keep the launcher open although the result is on the
    // clipboard.
    let saved = HISTORY_ENABLED.with(Cell::get)
        && {
            let db = sql_storage::connection();
            let entry = EvalResult {
                value: req.result,
                result_type: result_kind(&req.result_type),
            };
            match save_to_history(&db, &req.expression, &entry) {
                Ok(()) => true,
                Err(e) => {
                    torchsnap_gadget_sdk::warn!(error = torchsnap_gadget_sdk::logging::display(&e); "saving copied result to history failed");
                    false
                }
            }
        };

    Ok(json!({ "copied": true, "saved": saved }))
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

impl TasksGuest for CalculatorPlugin {
    fn run_task(task_id: String) -> Result<(), String> {
        match task_id.as_str() {
            "retention-cleanup" => cleanup_expired_history(),
            other => Err(format!("unknown task: {other}")),
        }
    }
}

/// Delete history rows older than the configured retention
/// period. Called by the host's scheduler at the cadence
/// declared in `manifest.toml`'s `[[tasks]]` block.
fn cleanup_expired_history() -> Result<(), String> {
    let days = RETENTION_DAYS.with(Cell::get).max(1);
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

/// Query history entries, optionally filtered by an
/// expression substring. Returns entries ordered by most
/// recent first.
fn query_history(db: &SqlHandle, filter: &str) -> Vec<Scored<Command>> {
    // `result_type` is not fetched: a row has no field to carry it,
    // so every history row renders as a number.
    let (sql_text, params) = if filter.is_empty() {
        (
            "SELECT id, expression, result FROM calc_history \
             ORDER BY computed_at DESC LIMIT ?"
                .to_string(),
            vec![SqlValue::Integer(HISTORY_LIMIT)],
        )
    } else {
        (
            "SELECT id, expression, result FROM calc_history \
             WHERE expression LIKE ? \
             ORDER BY computed_at DESC LIMIT ?"
                .to_string(),
            vec![
                SqlValue::Text(format!("%{filter}%")),
                SqlValue::Integer(HISTORY_LIMIT),
            ],
        )
    };

    let rows = match db.query(&sql_text, &params) {
        Ok(r) => r,
        Err(_) => return vec![],
    };

    rows.into_iter()
        .filter_map(|columns| {
            // Each row carries id, expression, result as Text columns.
            let id = expect_text(columns.first())?;
            let expression = expect_text(columns.get(1))?;
            let result = expect_text(columns.get(2))?;
            Some(history_row(id, expression, result).scored(0))
        })
        .collect()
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
    use torchsnap_gadget_sdk::messaging;

    #[test]
    fn copy_request_decodes_the_views_json() {
        let request: Request = messaging::decode_request(
            "copy",
            r#"{"expression":"6*7","result":"42","resultType":"number"}"#,
        )
        .expect("valid copy request");
        assert_eq!(
            request,
            Request::Copy(CopyPayload {
                expression: "6*7".into(),
                result: "42".into(),
                result_type: "number".into(),
            })
        );
    }

    #[test]
    fn copy_request_without_a_result_is_rejected() {
        let err = messaging::decode_request::<Request>(
            "copy",
            r#"{"expression":"6*7","resultType":"number"}"#,
        )
        .expect_err("result is required");
        assert!(err.contains("result"), "error names the field: {err}");
    }

    #[test]
    fn unprefixed_settings_messages_are_unknown() {
        for method in ["stats", "clear_history"] {
            messaging::decode_request::<Request>(method, "{}")
                .expect_err("only the settings page's prefixed names are methods");
        }
    }

    #[test]
    fn the_host_settings_page_sends_its_own_prefixed_messages() {
        assert_eq!(
            messaging::decode_request("settings_stats", "{}"),
            Ok(Request::SettingsStats)
        );
        assert_eq!(
            messaging::decode_request("settings_clear_history", "{}"),
            Ok(Request::SettingsClearHistory)
        );
    }

    #[test]
    fn the_settings_stats_reply_lists_the_history_entries_as_a_row() {
        assert_eq!(
            serde_json::Value::from(settings_stats_reply(1234)),
            json!({ "rows": [{ "label": "History entries", "value": "1234" }] })
        );
    }

    #[test]
    fn save_history_is_no_longer_a_calculator_message() {
        messaging::decode_request::<Request>("save_history", "{}")
            .expect_err("copy replaced save_history");
    }

    #[test]
    fn history_rows_copy_on_enter_and_on_cmd_c() {
        let row = history_row("1".into(), "6*7".into(), "42".into());
        let actions = row.actions();
        let command = Command::Copy {
            expression: "6*7".into(),
            result: "42".into(),
        };
        let primary = actions.primary.as_ref().expect("primary copies");
        assert_eq!(primary.label.as_deref(), Some("Copy to Clipboard"));
        assert_eq!(primary.command, command);
        let copy = actions.copy.as_ref().expect("copy slot filled");
        assert_eq!(copy.label, None);
        assert_eq!(copy.command, command);
        assert_eq!(actions.secondary, None);
    }

    #[test]
    fn history_rows_show_the_expression_over_its_result() {
        let row = history_row("7".into(), "6*7".into(), "42".into());
        assert_eq!(row.key(), "7");
        assert_eq!(row.title_text(), "6*7");
        assert_eq!(row.subtitle_text(), Some("42"));
        assert_eq!(row.icon_ref(), Some(&Icon::HeroIcon("clock".into())));
    }

    #[test]
    fn a_prefix_other_than_equals_takes_no_part() {
        let response = <CalculatorPlugin as Search>::search("6*7".into(), Some("?".into()));
        assert!(response.results.is_none());
    }

    #[test]
    fn without_a_prefix_the_calculator_takes_no_part() {
        let response = <CalculatorPlugin as Search>::search("6*7".into(), None);
        assert!(response.results.is_none());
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
}
