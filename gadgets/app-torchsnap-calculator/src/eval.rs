// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A calculation: what an expression evaluates to and which queries look
//! like one.

use evalexpr::{Node, Operator, Value, build_operator_tree};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// Math functions that evalexpr requires a `math::` prefix
/// for. The preprocessor below adds the prefix automatically
/// so users can write `sqrt(144)` instead of
/// `math::sqrt(144)`.
pub(crate) const MATH_PREFIX_FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "sinh", "cosh", "tanh", "asinh", "acosh",
    "atanh", "sqrt", "cbrt", "ln", "log", "log2", "log10", "exp", "exp2", "pow", "abs", "hypot",
];

/// Math functions that evalexpr knows without a prefix.
pub(crate) const PLAIN_FUNCTIONS: &[&str] = &["floor", "ceil", "round", "min", "max"];

// =========================================================
// A calculation
// =========================================================

/// What an expression evaluates to. The history table holds the kind as
/// text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum ResultKind {
    Number,
    Boolean,
}

impl ResultKind {
    pub(crate) fn stored(self) -> &'static str {
        match self {
            ResultKind::Number => "number",
            ResultKind::Boolean => "boolean",
        }
    }

    /// Only the two kinds exist, so anything but `boolean` is a number.
    pub(crate) fn from_stored(text: &str) -> Self {
        if text == "boolean" {
            ResultKind::Boolean
        } else {
            ResultKind::Number
        }
    }
}

/// An expression with its result, formatted for display.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Calculation {
    pub(crate) expression: String,
    pub(crate) result: String,
    pub(crate) kind: ResultKind,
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
pub(crate) fn evaluate(expr: &str) -> Result<Calculation, String> {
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
pub(crate) fn preprocess_math_functions(expr: &str) -> String {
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
pub(crate) fn promote_ints_to_floats(node: &mut Node) {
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
pub(crate) fn format_float(f: f64) -> String {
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
pub(crate) fn try_extract_math(query: &str) -> Option<&str> {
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
