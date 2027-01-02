// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Text as a record may hold it.

/// `text` with every URL in it cut before its `?` or `#` and without the
/// user and password before its host, as keys and tokens often stand there.
///
/// A word is taken for a URL when it holds a `/`, so an address typed
/// without a scheme counts too.
pub fn urls_without_secrets(text: &str) -> String {
    text.split_inclusive(char::is_whitespace)
        .map(|piece| {
            let word = piece.trim_end_matches(char::is_whitespace);
            let space = &piece[word.len()..];
            format!("{}{space}", word_without_secrets(word))
        })
        .collect()
}

/// [`urls_without_secrets`] for one word.
fn word_without_secrets(word: &str) -> String {
    if !word.contains('/') {
        return word.to_owned();
    }
    let word = &word[..word.find(['?', '#']).unwrap_or(word.len())];
    let Some((scheme, rest)) = word.split_once("://") else {
        return word.to_owned();
    };
    // An `@` after the first `/` belongs to the path, not to the host.
    let host_end = rest.find('/').unwrap_or(rest.len());
    let rest = match rest[..host_end].rfind('@') {
        Some(at) => &rest[at + 1..],
        None => rest,
    };
    format!("{scheme}://{rest}")
}

#[cfg(test)]
#[path = "redact_tests.rs"]
mod tests;
