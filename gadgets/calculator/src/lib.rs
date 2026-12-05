// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Calculator Gadget (WASM port)
//
// Evaluates math expressions using `evalexpr`.
//
// Two modes:
//
// - Prefix mode (`=`, the gadget's `PREFIXES`): `search`
//   answers the history rows that match the typed
//   expression. Enter and Cmd+C on a row copy its result.
//
// - Heuristic mode (no prefix): `search` detects
//   math-looking queries via regex heuristics, evaluates them
//   and answers with an inline view above the results: the
//   value over the expression. Enter and Cmd+C copy the value.
//   A query that does not evaluate answers nothing.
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
// `GadgetEvent::Setting`.
// =========================================================

use std::sync::LazyLock;

use evalexpr::{Node, Operator, Value, build_operator_tree};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use torchsnap_gadget_sdk::messaging;
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::sql_storage::{SqlHandle, SqlValue};

// =========================================================
// Constants
// =========================================================

/// Maximum number of history entries returned by a search.
const HISTORY_LIMIT: i64 = 100;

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
/// the host's store by `GadgetEvent::Setting`.
struct CalculatorPlugin {
    heuristic_enabled: bool,
    history_enabled: bool,
    retention_days: u32,
}

define_gadget!(CalculatorPlugin);

/// What the actions of a history row and of the inline view do: copy
/// the result and record it in the history, like the views' `copy`
/// message. `result_type` is `"number"` or `"boolean"`, what the
/// history records the result as.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Command {
    Copy {
        expression: String,
        result: String,
        result_type: String,
    },
}

/// A history row shows the expression with its result below. Enter
/// and Cmd+C both copy it.
fn history_row(id: String, expression: String, result: String) -> ui::Item<Command> {
    // The history keeps no result type a row could show, so a row
    // copies as a number.
    let copy = || Command::Copy {
        expression: expression.clone(),
        result: result.clone(),
        result_type: "number".to_owned(),
    };
    ui::item(id, expression.as_str())
        .subtitle(result.as_str())
        .icon(Icon::HeroIcon("clock".into()))
        .primary("Copy to Clipboard", copy())
        .copy(copy())
}

impl Gadget for CalculatorPlugin {
    type Msg = Command;
    const PREFIXES: &'static [&'static str] = &["="];

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        // Seed the value from the settings store (or from the
        // manifest defaults if the store has no user values yet).
        // `GadgetEvent::Setting` refreshes the fields when the user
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
            GadgetEvent::Setting { key, value } => {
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
                if let Err(failure) = outcome {
                    error!("{failure}");
                }
                Cmd::none()
            }
            // The settings page asked for confirmation before it sent this.
            // A failure is the message, which the page shows as the
            // action's error.
            GadgetEvent::SettingsAction(action) => match action.as_str() {
                "settings_clear_history" => match clear_history() {
                    Ok(()) => Cmd::none(),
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

    fn stats(&self, item: &str) -> Result<StatsReply, String> {
        match item {
            "settings_stats" => history_entry_count().map(settings_stats_reply),
            other => StatsReply::unknown_item(other),
        }
    }

    // Calculator is purely query-driven: it keeps no catalog
    // entries, so it stays out of the always-on result list.
    fn search(
        &self,
        query: &str,
        matched_prefix: Option<&str>,
    ) -> (SearchResponse<Command>, Cmd<Command>) {
        let response = match matched_prefix {
            Some("=") => prefix_mode_search(self.history_enabled, query),
            None => heuristic_mode_search(self.heuristic_enabled, query),
            _ => SearchResponse::nothing(),
        };
        (response, Cmd::none())
    }

    fn handle_message(&mut self, method: &str, payload: &str) -> Result<String, String> {
        let reply = match messaging::decode_request::<Request>(method, payload)? {
            Request::Copy(payload) => copy_method(self.history_enabled, payload)?,
        };
        messaging::to_response(&reply)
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

// =========================================================
// Search mode dispatch
// =========================================================

/// Prefix-mode search (`=` typed). Answers the history rows that
/// match the typed expression, or no rows when history is disabled.
fn prefix_mode_search(history_enabled: bool, query: &str) -> SearchResponse<Command> {
    if !history_enabled {
        return SearchResponse::results(vec![]);
    }
    let db = sql_storage::connection();
    SearchResponse::results(query_history(&db, query))
}

/// Heuristic-mode search (no prefix). A math-looking query that
/// evaluates is answered with its value above the results; anything
/// else, a failed evaluation included, takes no part in the query.
fn heuristic_mode_search(enabled: bool, query: &str) -> SearchResponse<Command> {
    if !enabled {
        return SearchResponse::nothing();
    }
    match try_extract_math(query).map(|expr| (expr, evaluate(expr))) {
        Some((expr, Ok(result))) => {
            SearchResponse::inline(result_inline(expr, &result).scored(INLINE_SCORE))
        }
        _ => SearchResponse::nothing(),
    }
}

/// The value of `expression` in display size over the expression.
/// A comparison's `true` or `false` stands in the accent tone, so it
/// does not read as a number.
fn result_inline(expression: &str, result: &EvalResult) -> ui::Inline<Command> {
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
    let copy = || Command::Copy {
        expression: expression.to_owned(),
        result: result.value.clone(),
        result_type: result.result_type.to_owned(),
    };
    ui::inline("result", result.value.as_str(), content)
        .primary("Copy to Clipboard", copy())
        .copy(copy())
}

// =========================================================
// Messaging
// =========================================================

/// Every message the calculator answers: `copy` from its former
/// launcher views.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(tag = "method", content = "payload", rename_all = "snake_case")]
enum Request {
    /// Copy a result to the clipboard and record it in the
    /// history.
    Copy(CopyPayload),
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

fn copy_method(history_enabled: bool, req: CopyPayload) -> Result<serde_json::Value, String> {
    clipboard::write_text(&req.result).map_err(|e| format!("copy to clipboard: {e}"))?;

    // The copy has already happened, so a failing history write
    // is logged instead of reported: the view would otherwise
    // keep the launcher open although the result is on the
    // clipboard.
    let saved = history_enabled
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

/// Delete history rows older than the configured retention
/// period. Called by the host's scheduler at the cadence
/// declared in `manifest.toml`'s `[[tasks]]` block.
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
            result_type: "number".into(),
        };
        let primary = actions.primary.as_ref().expect("primary copies");
        assert_eq!(primary.label.as_deref(), Some("Copy to Clipboard"));
        assert_eq!(primary.command, command);
        let copy = actions.copy.as_ref().expect("copy slot filled");
        assert_eq!(copy.label, None);
        assert_eq!(copy.command, command);
        assert_eq!(actions.secondary, None);
    }

    // ----- the gadget against the fakes ----------------------

    use torchsnap_gadget_sdk::logging::Level;
    use torchsnap_gadget_sdk::testing::{self, Fakes};

    fn started() -> testing::TestGadget<CalculatorPlugin> {
        testing::start::<CalculatorPlugin>().expect("the calculator starts")
    }

    fn history_titles(gadget: &testing::TestGadget<CalculatorPlugin>, filter: &str) -> Vec<String> {
        let (response, _) = testing::search_with_prefix(gadget, "=", filter);
        response
            .rows()
            .iter()
            .map(|row| row.item.title_text().to_owned())
            .collect()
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
                GadgetEvent::Setting {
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
                GadgetEvent::Setting {
                    key: key.into(),
                    value,
                },
            );
        }
        assert_eq!(settings_of(&mut gadget), (true, true, 30));
    }

    #[test]
    fn a_prefix_other_than_equals_takes_no_part() {
        let gadget = started();
        assert!(
            testing::search_with_prefix(&gadget, "?", "6*7")
                .0
                .is_nothing()
        );
    }

    /// The inline view of the answer to `query`, as the host takes it.
    fn inline_of(
        gadget: &testing::TestGadget<CalculatorPlugin>,
        query: &str,
    ) -> ui::ValidInline<Icon> {
        let (response, _) = testing::search(gadget, query);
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

        assert_eq!(
            (inline.key.as_str(), inline.title.as_str()),
            ("result", "4")
        );
        assert_eq!(inline.score, 1_000);
        assert_eq!(testing::content_text(&inline.content), ["4", "2+2"]);
        let primary = inline.actions.primary.as_ref().expect("Enter copies");
        assert_eq!(primary.label.as_deref(), Some("Copy to Clipboard"));
        assert!(inline.actions.copy.is_some(), "Cmd+C copies");
        assert!(inline.actions.secondary.is_none());
    }

    #[test]
    fn a_comparison_answers_true_or_false_in_the_accent_tone() {
        let gadget = started();

        let inline = inline_of(&gadget, "2<3");

        assert_eq!(inline.title, "true");
        let ui::ValidKind::Stack { children, .. } = inline.content.kind() else {
            panic!("the value and its expression stand in a stack");
        };
        let ui::ValidKind::Text { tone, .. } = children[0].kind() else {
            panic!("the value is a text");
        };
        assert_eq!(*tone, ui::Tone::Accent);
    }

    #[test]
    fn a_number_answers_in_the_normal_tone() {
        let gadget = started();
        let inline = inline_of(&gadget, "6*7");
        let ui::ValidKind::Stack { children, .. } = inline.content.kind() else {
            panic!("the value and its expression stand in a stack");
        };
        let ui::ValidKind::Text { tone, .. } = children[0].kind() else {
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
            assert!(testing::search(&gadget, query).0.is_nothing(), "{query}");
        }
    }

    #[test]
    fn with_the_heuristic_off_math_takes_no_part() {
        let gadget = testing::start_with::<CalculatorPlugin>(|fakes| {
            fakes.set_setting("heuristicEnabled", "false");
        })
        .expect("starts");
        assert!(testing::search(&gadget, "2+2").0.is_nothing());
    }

    #[test]
    fn enter_on_a_comparison_copies_it_and_records_it_as_a_boolean() {
        let mut gadget = started();
        let (response, _) = testing::search(&gadget, "2<3");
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
        let expected = [
            format!(
                "ts.inline #result title=\"4\" score=1000 \
                 action.primary.label=\"Copy to Clipboard\" \
                 action.primary.command={command} action.copy.command={command}"
            ),
            r#"  ts.stack axis="vertical" gap="medium" align="start""#.to_owned(),
            r#"    ts.text text="4" style="display" tone="normal""#.to_owned(),
            r#"    ts.text text="2+2" style="caption" tone="muted""#.to_owned(),
        ];
        let gadget = started();
        let (response, _) = testing::search(&gadget, "2+2");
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
        assert_eq!(history_titles(&gadget, ""), ["2+2"]);
        assert_eq!(history_titles(&gadget, "2+"), ["2+2"]);
        assert!(history_titles(&gadget, "9").is_empty());
    }

    #[test]
    fn with_history_off_a_copy_is_not_recorded_and_the_prefix_answers_no_rows() {
        let mut gadget = testing::start_with::<CalculatorPlugin>(|fakes| {
            fakes.set_setting("historyEnabled", "false");
        })
        .expect("starts");
        let _ = testing::update(&mut gadget, copy("2+2", "4"));
        assert_eq!(testing::clipboard_text().as_deref(), Some("4"));
        let (response, _) = testing::search_with_prefix(&gadget, "=", "");
        assert!(!response.is_nothing(), "the prefix claims the query");
        assert!(response.rows().is_empty());
    }

    #[test]
    fn a_failing_clipboard_shows_the_error_and_records_nothing() {
        let mut gadget = started();
        Fakes::current().fail_clipboard(true);
        let cmd = testing::update(&mut gadget, copy("2+2", "4"));
        match cmd.effects() {
            [Effect::ShowMessage(text)] => {
                assert!(text.starts_with("copy to clipboard: "), "{text}")
            }
            other => panic!("expected the failure message, got {other:?}"),
        }
        assert!(errors().is_empty());
        assert!(history_titles(&gadget, "").is_empty());
    }

    #[test]
    fn the_copy_message_of_the_former_views_still_answers() {
        let mut gadget = started();
        let reply = testing::message(
            &mut gadget,
            "copy",
            r#"{"expression":"6*7","result":"42","resultType":"number"}"#,
        )
        .expect("copies");
        assert_eq!(reply, r#"{"copied":true,"saved":true}"#);
        assert_eq!(history_titles(&gadget, ""), ["6*7"]);
    }

    fn stats_rows(gadget: &testing::TestGadget<CalculatorPlugin>) -> serde_json::Value {
        serde_json::Value::from(
            testing::stats(gadget, "settings_stats").expect("the stats item answers"),
        )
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
            GadgetEvent::SettingsAction("settings_clear_history".into()),
        );
        assert!(cmd.effects().is_empty(), "{cmd:?}");
        assert!(history_titles(&gadget, "").is_empty());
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
            GadgetEvent::Setting {
                key: "historyEnabled".into(),
                value: json!(false),
            },
        );
        let _ = testing::update(
            &mut gadget,
            GadgetEvent::SettingsAction("settings_clear_history".into()),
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
            GadgetEvent::SettingsAction("settings_clear_history".into()),
        );
        match cmd.effects() {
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
        assert_eq!(history_titles(&gadget, ""), ["fresh"]);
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
        let row = history_row("7".into(), "6*7".into(), "42".into());
        assert_eq!(row.key(), "7");
        assert_eq!(row.title_text(), "6*7");
        assert_eq!(row.subtitle_text(), Some("42"));
        assert_eq!(row.icon_ref(), Some(&Icon::HeroIcon("clock".into())));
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
