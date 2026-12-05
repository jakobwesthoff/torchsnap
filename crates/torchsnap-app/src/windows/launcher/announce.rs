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

use super::inline_view;
use crate::ports::launcher::{InlineView, SourcedEntry};

/// The selected result as the field's active option, spelled like the
/// result row's own label with its position in the list. The inline view,
/// when there is one, is the list's first option and the rows follow it.
/// `None` without results.
pub(super) fn active_option(
    entries: &[SourcedEntry],
    inline: Option<&InlineView>,
    inline_selected: bool,
    selected: usize,
) -> Option<ActiveOption> {
    let size = entries.len() + usize::from(inline.is_some());
    if let Some(view) = inline.filter(|_| inline_selected) {
        return Some(ActiveOption {
            key: inline_view::option_key(view).into(),
            label: inline_view::label(view).into(),
            position: 1,
            size,
        });
    }
    let entry = entries.get(selected)?;
    let label = match &entry.subtitle {
        Some(subtitle) => format!("{}, {subtitle}", entry.title),
        None => entry.title.clone(),
    };
    Some(ActiveOption {
        key: format!("{}/{}", entry.source, entry.id).into(),
        label: label.into(),
        position: selected + 1 + usize::from(inline.is_some()),
        size,
    })
}

/// "No results" once the search for a non-empty query finished and found
/// nothing, not even an inline view. `None` otherwise: while results are
/// listed the active option speaks, and "no results" would be premature
/// while the search runs or the field is empty.
pub(super) fn announcement(
    entries: &[SourcedEntry],
    has_inline: bool,
    query: &str,
    searching: bool,
) -> Option<&'static str> {
    (entries.is_empty() && !has_inline && !query.is_empty() && !searching).then_some("No results")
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

// =========================================================
// A view's announcer
// =========================================================

/// How long a view's announcement holds the next one back, so a view that
/// changes its status on every tick does not keep the reader talking.
pub(super) const VIEW_SPEECH_WINDOW: std::time::Duration = std::time::Duration::from_secs(2);

/// The most characters a view's announcement keeps.
const VIEW_SPEECH_CHARS: usize = 160;

/// `text` cut to what a view may say in one announcement.
pub(super) fn view_sentence(text: &str) -> String {
    if text.chars().count() <= VIEW_SPEECH_CHARS {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(VIEW_SPEECH_CHARS - 1).collect();
    cut.push('…');
    cut
}

/// The node a view's announcement is: a polite live region that holds the
/// sentence as its value, since macOS announces only a live node with a
/// value, and stays in the tree, as a hidden node never reaches the reader.
pub(super) fn view_speech(sentence: &str) -> Accessible {
    Accessible::announcement(sentence.to_owned())
}

/// The view's announcement as a node without size, its id carrying a hash
/// of the sentence so a change makes a new node.
pub(super) fn view_speech_node(sentence: &str) -> impl gpui::IntoElement {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    sentence.hash(&mut hasher);
    view_speech(sentence).apply(
        div()
            .id(ElementId::NamedInteger(
                "view-speech".into(),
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

    #[test]
    fn a_views_announcement_is_cut_to_160_characters() {
        let long = "ä".repeat(200);
        let cut = view_sentence(&long);
        assert_eq!(cut.chars().count(), 160);
        assert!(cut.ends_with('…'));
        assert_eq!(view_sentence("Syncing"), "Syncing");
    }

    #[test]
    fn a_views_announcement_is_a_polite_live_value_that_stays_in_the_tree() {
        let speech = view_speech("Syncing");
        assert_eq!(speech.role, Role::Status);
        assert_eq!(speech.value.as_deref(), Some("Syncing"));
        assert!(speech.live);
        assert!(!speech.hidden);
    }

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
        let safari = active_option(&entries, None, false, 0).expect("an entry is selected");
        assert_eq!(safari.label, "Safari, Web browser");
        assert_eq!((safari.position, safari.size), (1, 2));
        let mail = active_option(&entries, None, false, 1).expect("an entry is selected");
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
            active_option(&entries, None, false, 0).map(|option| option.key),
            active_option(&entries, None, false, 1).map(|option| option.key)
        );
    }

    #[test]
    fn nothing_listed_has_no_active_option() {
        assert_eq!(active_option(&[], None, false, 0), None);
    }

    fn calculator() -> InlineView {
        use torchsnap_gadget_ui::model;
        use torchsnap_gadget_ui::ui;
        InlineView {
            owner: "apps".into(),
            key: "Safari".into(),
            serial: 1,
            title: "4".into(),
            score: 1000,
            actions: Vec::new(),
            content: model::Content::from(ui::text("2+2").caption().muted())
                .validate()
                .expect("the content is valid")
                .value
                .map_icons(&mut |_| None),
            refreshed: false,
            markdown: Default::default(),
            images: Default::default(),
        }
    }

    #[test]
    fn the_selected_inline_view_is_the_first_option_of_the_list() {
        let entries = [entry("Safari", None), entry("Mail", None)];
        let view = calculator();
        let option = active_option(&entries, Some(&view), true, 0).expect("the view is selected");
        assert_eq!(option.label, "4, 2+2");
        assert_eq!((option.position, option.size), (1, 3));
    }

    #[test]
    fn the_rows_follow_the_inline_view_in_the_list() {
        let entries = [entry("Safari", None), entry("Mail", None)];
        let view = calculator();
        let mail = active_option(&entries, Some(&view), false, 1).expect("a row is selected");
        assert_eq!(mail.label, "Mail");
        assert_eq!((mail.position, mail.size), (3, 3));
    }

    #[test]
    fn an_inline_view_and_a_row_with_the_same_name_are_two_options() {
        // The view's owner and key spell the row's source and id.
        let entries = [entry("Safari", None)];
        let view = calculator();
        let row = active_option(&entries, Some(&view), false, 0).map(|option| option.key);
        let inline = active_option(&entries, Some(&view), true, 0).map(|option| option.key);
        assert_eq!(row.as_deref(), Some("apps/Safari"));
        assert_ne!(row, inline);
    }

    #[test]
    fn an_inline_view_alone_has_a_list_of_one() {
        let view = calculator();
        let option = active_option(&[], Some(&view), true, 0).expect("the view is selected");
        assert_eq!((option.position, option.size), (1, 1));
    }

    #[test]
    fn an_empty_result_for_a_query_says_so_once_the_search_finished() {
        assert_eq!(announcement(&[], false, "zzz", false), Some("No results"));
        assert_eq!(announcement(&[], false, "zzz", true), None);
    }

    #[test]
    fn an_inline_view_without_rows_is_a_result() {
        assert_eq!(announcement(&[], true, "2+2", false), None);
    }

    #[test]
    fn a_listed_result_is_not_announced_by_the_status() {
        let entries = [entry("Safari", None)];
        assert_eq!(announcement(&entries, false, "s", false), None);
    }

    #[test]
    fn an_empty_field_with_nothing_listed_announces_nothing() {
        assert_eq!(announcement(&[], false, "", false), None);
    }
}
