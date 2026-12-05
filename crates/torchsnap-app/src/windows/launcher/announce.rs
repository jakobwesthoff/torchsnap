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
#[path = "announce_tests.rs"]
mod tests;
