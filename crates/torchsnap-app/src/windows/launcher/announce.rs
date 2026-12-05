// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the launcher tells assistive technology when the result list or
//! its selection changes. Focus stays in the query field, so the field
//! names the selected result as its active descendant
//! ([`active_option`]). A status node says when nothing matched, as there
//! is no result to name then.

use gpui::{ElementId, InteractiveElement, Styled, div, px};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::text::text_field::ActiveOption;

use crate::ports::launcher::SourcedEntry;

/// The selected result as the field's active option, spelled like the
/// result row's own label with its position in the list. `None` without
/// results.
pub(super) fn active_option(entries: &[SourcedEntry], selected: usize) -> Option<ActiveOption> {
    let entry = entries.get(selected)?;
    let label = match &entry.subtitle {
        Some(subtitle) => format!("{}, {subtitle}", entry.title),
        None => entry.title.clone(),
    };
    Some(ActiveOption {
        key: format!("{}/{}", entry.source, entry.id).into(),
        label: label.into(),
        position: selected + 1,
        size: entries.len(),
    })
}

/// "No results" once the search for a non-empty query finished and found
/// nothing. `None` otherwise: while results are listed the active option
/// speaks, and "no results" would be premature while the search runs or
/// the field is empty.
pub(super) fn announcement(
    entries: &[SourcedEntry],
    query: &str,
    searching: bool,
) -> Option<&'static str> {
    (entries.is_empty() && !query.is_empty() && !searching).then_some("No results")
}

/// The announcement as a node without size. Its id carries a hash of the
/// sentence, so every change makes a new node, which readers announce as a
/// change. GPUI at the pin has no live region, so `Role::Status` is the
/// closest thing.
pub(super) fn status_node(sentence: &str) -> impl gpui::IntoElement {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    sentence.hash(&mut hasher);
    Accessible::labelled(Role::Status, sentence.to_owned()).apply(
        div()
            .id(ElementId::NamedInteger(
                "launcher-status".into(),
                hasher.finish(),
            ))
            .absolute()
            .size(px(0.))
            .overflow_hidden(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(title: &str, subtitle: Option<&str>) -> SourcedEntry {
        SourcedEntry {
            source: "apps".to_owned(),
            id: title.to_owned(),
            title: title.to_owned(),
            subtitle: subtitle.map(str::to_owned),
            icon: None,
            score: 0,
            title_positions: Vec::new(),
            subtitle_positions: Vec::new(),
            actions: Vec::new(),
        }
    }

    #[test]
    fn the_selected_entry_is_the_active_option_with_its_position() {
        let entries = [entry("Safari", Some("Web browser")), entry("Mail", None)];
        let safari = active_option(&entries, 0).expect("an entry is selected");
        assert_eq!(safari.label, "Safari, Web browser");
        assert_eq!((safari.position, safari.size), (1, 2));
        let mail = active_option(&entries, 1).expect("an entry is selected");
        assert_eq!(mail.label, "Mail");
        assert_eq!((mail.position, mail.size), (2, 2));
        assert_ne!(safari.key, mail.key, "each result is a node of its own");
    }

    #[test]
    fn the_same_title_from_two_sources_is_two_options() {
        let mut other = entry("Safari", None);
        other.source = "bookmarks".to_owned();
        let entries = [entry("Safari", None), other];
        assert_ne!(
            active_option(&entries, 0).map(|option| option.key),
            active_option(&entries, 1).map(|option| option.key)
        );
    }

    #[test]
    fn nothing_listed_has_no_active_option() {
        assert_eq!(active_option(&[], 0), None);
    }

    #[test]
    fn an_empty_result_for_a_query_says_so_once_the_search_finished() {
        assert_eq!(announcement(&[], "zzz", false), Some("No results"));
        assert_eq!(announcement(&[], "zzz", true), None);
    }

    #[test]
    fn a_listed_result_is_not_announced_by_the_status() {
        let entries = [entry("Safari", None)];
        assert_eq!(announcement(&entries, "s", false), None);
    }

    #[test]
    fn an_empty_field_with_nothing_listed_announces_nothing() {
        assert_eq!(announcement(&[], "", false), None);
    }
}
