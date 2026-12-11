// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The texts a search finds an entry by, besides its shown name: the
//! English name where it differs, and `GenericName` and `Keywords` in the
//! system language and in English, so a German session finds Displays by
//! "Bildschirm" and by "display".
//!
//! `Comment` is left out: the search is fuzzy, and a whole sentence would
//! match almost any short input.

use freedesktop_desktop_entry::DesktopEntry;

/// The keywords of `file` shown as `shown_name` to a session in
/// `languages`, in a fixed order, without duplicates and without the
/// shown name.
pub(crate) fn keywords_of(
    file: &DesktopEntry,
    shown_name: &str,
    languages: &[String],
) -> Vec<String> {
    let english: &[&str] = &[];
    let mut candidates: Vec<String> = Vec::new();
    candidates.extend(file.name(english).map(String::from));
    candidates.extend(file.generic_name(languages).map(String::from));
    candidates.extend(file.generic_name(english).map(String::from));
    candidates.extend(
        file.keywords(languages)
            .into_iter()
            .flatten()
            .map(String::from),
    );
    candidates.extend(
        file.keywords(english)
            .into_iter()
            .flatten()
            .map(String::from),
    );

    let mut keywords: Vec<String> = Vec::new();
    for candidate in candidates {
        let candidate = candidate.trim();
        if !candidate.is_empty()
            && candidate != shown_name
            && !keywords.iter().any(|kept| kept == candidate)
        {
            keywords.push(candidate.to_owned());
        }
    }
    keywords
}
