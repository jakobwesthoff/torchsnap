// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the launcher tells assistive technology when the result list or
//! its selection changes. Focus stays in the query field, and GPUI honours
//! `aria_active_descendant` only for an ancestor of the focused node, so
//! the selection is announced through a status node instead.

use gpui::{ElementId, InteractiveElement, Styled, div, px};
use torchsnap_ui::a11y::{Accessible, Role};

use crate::ports::launcher::SourcedEntry;

/// The sentence for the current list state: the selected entry with its
/// position, or that nothing matched. `None` while the field is empty and
/// nothing is listed, and while a search for a non-empty query has not
/// finished, since "no results" would be premature.
pub(super) fn announcement(
    entries: &[SourcedEntry],
    selected: usize,
    query: &str,
    searching: bool,
) -> Option<String> {
    match entries.get(selected) {
        Some(entry) => {
            let position = format!("{} of {}", selected + 1, entries.len());
            Some(match &entry.subtitle {
                Some(subtitle) => format!("{}, {subtitle}, {position}", entry.title),
                None => format!("{}, {position}", entry.title),
            })
        }
        None if query.is_empty() || searching => None,
        None => Some("No results".to_owned()),
    }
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
    fn the_selected_entry_is_announced_with_its_position() {
        let entries = [entry("Safari", Some("Web browser")), entry("Mail", None)];
        assert_eq!(
            announcement(&entries, 0, "s", false).as_deref(),
            Some("Safari, Web browser, 1 of 2")
        );
        assert_eq!(
            announcement(&entries, 1, "s", false).as_deref(),
            Some("Mail, 2 of 2")
        );
    }

    #[test]
    fn an_empty_result_for_a_query_says_so_once_the_search_finished() {
        assert_eq!(
            announcement(&[], 0, "zzz", false).as_deref(),
            Some("No results")
        );
        assert_eq!(announcement(&[], 0, "zzz", true), None);
    }

    #[test]
    fn an_empty_field_with_nothing_listed_announces_nothing() {
        assert_eq!(announcement(&[], 0, "", false), None);
    }
}
