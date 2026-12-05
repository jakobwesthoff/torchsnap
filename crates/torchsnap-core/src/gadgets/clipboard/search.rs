// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clipboard Search Query Construction
//
// Translates a raw user search string into an FTS5 MATCH
// expression. User input must never reach FTS5 unescaped: the
// MATCH argument is a query *language*, not a literal, so bare
// input containing `-`, `.`, `/`, `(`, `"` or `:` is either a
// syntax error or silently means something other than what the
// user typed. Clipboard histories are full of URLs, file paths,
// UUIDs and code, so unescaped input fails on a large share of
// realistic searches.
// =========================================================

/// Build an FTS5 MATCH expression for a user-typed search string.
///
/// The input is split into alphanumeric tokens, each quoted as an
/// FTS5 string so no character in it can be read as query syntax.
/// Tokens are implicitly ANDed, and the final token carries a `*`
/// so that results appear while the word is still being typed.
///
/// Returns `None` when the input holds no alphanumeric characters
/// at all (`"---"`, `" "`), because FTS5 has no expression for
/// "match everything" — callers treat this as an unfiltered query
/// rather than as a search for nothing.
///
/// # Examples
///
/// ```ignore
/// assert_eq!(build_fts_query("claude --resume").as_deref(), Some(r#""claude" "resume"*"#));
/// assert_eq!(build_fts_query("---"), None);
/// ```
pub fn build_fts_query(term: &str) -> Option<String> {
    let tokens: Vec<&str> = term
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect();

    let (last, leading) = tokens.split_last()?;

    // Quoting is what neutralizes the query language. It also keeps a
    // token that happens to spell an FTS5 keyword (AND, OR, NOT, NEAR)
    // from being parsed as one, so "and" searches for the word "and".
    let mut query = String::with_capacity(term.len() + 3 * tokens.len());
    for token in leading {
        push_quoted(&mut query, token);
        query.push(' ');
    }
    push_quoted(&mut query, last);
    query.push('*');

    Some(query)
}

/// Append a token as an FTS5 quoted string.
///
/// Tokens are alphanumeric by construction, so they cannot contain
/// the `"` that would need doubling to escape.
fn push_quoted(query: &mut String, token: &str) {
    query.push('"');
    query.push_str(token);
    query.push('"');
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
