// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Query grammar for the awake gadget.
//!
//! The gadget is keyword-matched in the launcher's global
//! search, so `query()` receives the raw query on every
//! keystroke and this module decides whether that query
//! addresses the awake gadget and, if so, what it requests.
//!
//! # Grammar
//!
//! The trimmed query is tokenized on ASCII whitespace and every
//! token is compared case-insensitively (lowercased).
//!
//! * **Keyword** — the first token. It must be a prefix of
//!   `awake` or `amphetamine` with a minimum length of three
//!   characters. So `awa`, `awak`, `awake` and `amp`…
//!   `amphetamine` address the gadget, while `aw`, `a`,
//!   `awakening` and `awoke` do not (the *token* must be a
//!   prefix of the keyword, never the other way around).
//!   Without a keyword the gadget produces no result at all.
//!
//! * **Arguments** — the remaining tokens in any order, each
//!   consumed at most once:
//!   - A duration, given at most once, in one of two forms. A
//!     compact token combines an optional `<digits>h` with an
//!     optional `<digits>m` (`30m`, `2h`, `1h30m`); at least one
//!     part is present and nothing else may appear in the token.
//!     Alternatively a bare number token is followed by a unit
//!     word (`45 min`, `2 hours`). Minute units are `m`, `min`,
//!     `mins`, `minute`, `minutes`; hour units are `h`, `hr`,
//!     `hrs`, `hour`, `hours`.
//!   - The `display` flag, the exact token `display`, given at
//!     most once. It permits the display to sleep while the
//!     system stays awake.
//!
//! Durations resolve to whole minutes (`u32`). A zero duration
//! (`0m`, `0 min`, `0h0m`) is invalid, and every numeric step
//! uses checked arithmetic so overflow is invalid too. A second
//! duration, a repeated `display`, or any leftover token that
//! fits none of the above makes the whole argument list invalid.
//!
//! # Result
//!
//! Parsing distinguishes four outcomes, captured by [`Query`]:
//! no keyword (the gadget stays out of the results), a bare
//! keyword (status/toggle surface), a valid start request, and a
//! keyword paired with arguments that do not parse (a hint
//! surface). Once the keyword matches, the gadget never falls
//! back to "no match": malformed arguments always land on the
//! hint outcome.

/// Outcome of classifying a launcher query against the awake
/// grammar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Query {
    /// The first token is not a keyword prefix. The gadget
    /// contributes nothing to the launcher results.
    NoMatch,
    /// A bare keyword with no arguments. Drives the status /
    /// toggle surface.
    Status,
    /// A keyword followed by a well-formed argument list.
    Start(StartRequest),
    /// A keyword followed by arguments that do not parse. The
    /// caller shows a syntax hint rather than dropping the
    /// gadget from the results.
    Hint,
}

/// A validated request to begin a keep-awake session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StartRequest {
    /// Session length in whole minutes, or `None` for an
    /// indefinite session (for example `awake display`).
    pub(crate) minutes: Option<u32>,
    /// Whether the display may sleep while the system stays
    /// awake. Defaults to `false`; set by the `display` flag.
    pub(crate) display_sleep_allowed: bool,
}

// =========================================================
// Keyword recognition
// =========================================================

/// Keywords the gadget answers to. Any prefix of these (subject
/// to [`MIN_KEYWORD_LEN`]) addresses the gadget.
const KEYWORDS: [&str; 2] = ["awake", "amphetamine"];

/// Shortest keyword prefix that still addresses the gadget.
/// Prefixes below this length match too many unrelated queries
/// in a global keystroke search.
const MIN_KEYWORD_LEN: usize = 3;

/// Whether `token` addresses the gadget: at least
/// [`MIN_KEYWORD_LEN`] characters and a prefix of some keyword.
/// `token` is expected already lowercased.
fn is_keyword(token: &str) -> bool {
    token.len() >= MIN_KEYWORD_LEN && KEYWORDS.iter().any(|kw| kw.starts_with(token))
}

// =========================================================
// Duration tokens
// =========================================================

/// Unit half of the two-token duration form (`45 min`).
enum Unit {
    Minutes,
    Hours,
}

/// The unit word for the two-token duration form, or `None` when
/// the token is not a recognized unit. `token` is expected
/// already lowercased.
fn parse_unit(token: &str) -> Option<Unit> {
    match token {
        "m" | "min" | "mins" | "minute" | "minutes" => Some(Unit::Minutes),
        "h" | "hr" | "hrs" | "hour" | "hours" => Some(Unit::Hours),
        _ => None,
    }
}

/// A run of ASCII digits as a `u32`. Rejects empty input and
/// anything the standard parser would otherwise tolerate, such
/// as a leading `+`, so numeric fragments stay strictly numeric.
/// Values beyond `u32::MAX` return `None`.
fn parse_digits(token: &str) -> Option<u32> {
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    token.parse::<u32>().ok()
}

/// Total minutes for a compact duration token, or `None` when
/// the token does not fit the `[<digits>h][<digits>m]` shape.
///
/// The token is scanned as an optional hours part terminated by
/// `h`, followed by an optional minutes part terminated by `m`,
/// with nothing left over. At least one part must be present.
/// Zero is a legal parse result here; the caller rejects it,
/// keeping the "is this a duration token" and "is this duration
/// usable" questions apart. Overflow of the hours-to-minutes
/// conversion returns `None`.
fn parse_compact_duration(token: &str) -> Option<u32> {
    let mut rest = token;
    let mut hours: Option<u32> = None;
    let mut minutes: Option<u32> = None;

    // Hours part: everything up to the first `h`, if any.
    if let Some(pos) = rest.find('h') {
        let (digits, after) = rest.split_at(pos);
        hours = Some(parse_digits(digits)?);
        rest = &after[1..];
    }

    // Minutes part: the remainder must end in `m` with digits
    // ahead of it, and `m` may appear only as that terminator.
    if !rest.is_empty() {
        let pos = rest.find('m')?;
        if pos != rest.len() - 1 {
            return None;
        }
        minutes = Some(parse_digits(&rest[..pos])?);
    }

    // Reject a token that carried neither part (for example a
    // bare `h`, which slips past both branches above).
    if hours.is_none() && minutes.is_none() {
        return None;
    }

    let total = hours
        .unwrap_or(0)
        .checked_mul(60)?
        .checked_add(minutes.unwrap_or(0))?;
    Some(total)
}

// =========================================================
// Top-level parse
// =========================================================

/// Classify a raw launcher query against the awake grammar.
pub(crate) fn parse(query: &str) -> Query {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .collect();

    // No first token means an empty or whitespace-only query,
    // which cannot carry a keyword.
    let Some(keyword) = tokens.first() else {
        return Query::NoMatch;
    };
    if !is_keyword(keyword) {
        return Query::NoMatch;
    }

    // A keyword on its own is the status / toggle surface.
    let args = &tokens[1..];
    if args.is_empty() {
        return Query::Status;
    }

    // From here the keyword has matched, so every failure below
    // resolves to `Hint`, never `NoMatch`.
    let mut minutes: Option<u32> = None;
    let mut display = false;

    let mut i = 0;
    while i < args.len() {
        let token = &args[i];

        // The `display` flag stands alone and appears once.
        if token == "display" {
            if display {
                return Query::Hint;
            }
            display = true;
            i += 1;
            continue;
        }

        // Compact duration (`30m`, `1h30m`), consuming one token.
        if let Some(total) = parse_compact_duration(token) {
            if minutes.is_some() || total == 0 {
                return Query::Hint;
            }
            minutes = Some(total);
            i += 1;
            continue;
        }

        // Two-token duration: a bare number followed by a unit
        // word (`45 min`). A number with no following unit, or a
        // following non-unit token, is invalid.
        if let Some(count) = parse_digits(token) {
            let unit = args.get(i + 1).and_then(|t| parse_unit(t));
            let Some(unit) = unit else {
                return Query::Hint;
            };
            let total = match unit {
                Unit::Minutes => Some(count),
                Unit::Hours => count.checked_mul(60),
            };
            let Some(total) = total else {
                return Query::Hint;
            };
            if minutes.is_some() || total == 0 {
                return Query::Hint;
            }
            minutes = Some(total);
            i += 2;
            continue;
        }

        // Anything else (a stray unit word, garbage, overflowing
        // numeric literal) invalidates the argument list.
        return Query::Hint;
    }

    Query::Start(StartRequest {
        minutes,
        display_sleep_allowed: display,
    })
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
