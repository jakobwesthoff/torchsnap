// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The inline view of a search: the one gadget-drawn view above the rows
//! (ADR 0120). The shared renderer draws its frame
//! (`shared::gadget_view`); what the frame says, its option key and its
//! icons are the launcher's, since they read the port's `InlineView`.
//!
//! For assistive technology the frame is one option of the results list,
//! named by its title and caption.

use torchsnap_gadget_ui::ui::IconSize;
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::traits::Selectable as _;

#[cfg(test)]
pub(super) use crate::shared::gadget_view::{CONTENT_ID, FRAME_ID};
pub(super) use crate::shared::gadget_view::{InlineFrame, InlineIcon, icon_points};
use crate::shared::gadget_view::{inline_label, node_icons};

use crate::ports::launcher::{EntryIcon, InlineContent, InlineView};

// =========================================================
// What the frame says
// =========================================================

/// The frame's name for assistive technology: the title, and after a
/// comma the caption, the first muted text of the content. A calculator's
/// answer reads "4, 2+2".
pub(super) fn label(view: &InlineView) -> String {
    inline_label(&view.title, &view.content)
}

/// The frame as an option of the results list. A stale frame, the view
/// of the previous query, is no option: it cannot be selected and leaves
/// the tree until its search answers.
pub(super) fn accessible(view: &InlineView, selected: bool, stale: bool) -> Accessible {
    let accessible = Accessible::labelled(Role::ListBoxOption, label(view)).selected(selected);
    if stale {
        accessible.hidden()
    } else {
        accessible
    }
}

/// The key the query field names the frame by as its active option. The
/// leading NUL keeps it apart from every row's `<source>/<id>`, which a
/// gadget can spell like anything else.
pub(super) fn option_key(view: &InlineView) -> String {
    format!("\u{0}inline/{}/{}", view.owner, view.key)
}

/// Every icon of `node` with the size it is drawn at, depth first.
pub(super) fn icons(node: &InlineContent) -> Vec<(&EntryIcon, IconSize)> {
    node_icons(node)
}

#[cfg(test)]
mod tests {
    use torchsnap_gadget_ui::Icon;
    use torchsnap_gadget_ui::model;
    use torchsnap_gadget_ui::ui::{self, Gap, Tone};

    use super::*;

    fn text(content: &str, tone: Tone) -> model::Content {
        ui::text(content).tone(tone).into()
    }

    fn stack(children: Vec<model::Content>) -> model::Content {
        ui::vstack().gap(Gap::Medium).children(children).into()
    }

    /// `content` as the host's validator passes it, with each icon
    /// resolved by `resolve`.
    fn valid(
        content: model::Content,
        resolve: &mut impl FnMut(Icon) -> Option<EntryIcon>,
    ) -> InlineContent {
        content
            .validate()
            .expect("the content is valid")
            .value
            .map_icons(resolve)
    }

    fn view(content: model::Content) -> InlineView {
        InlineView {
            owner: "calculator".into(),
            key: "result".into(),
            serial: 1,
            title: "4".into(),
            score: 1000,
            actions: Vec::new(),
            content: valid(content, &mut |_| None),
            refreshed: false,
            markdown: Default::default(),
            images: Default::default(),
        }
    }

    #[test]
    fn the_label_is_the_title_and_the_first_muted_text() {
        let answer = view(stack(vec![
            text("4", Tone::Accent),
            text("2+2", Tone::Muted),
            text("later", Tone::Muted),
        ]));
        assert_eq!(label(&answer), "4, 2+2");
        let bare = view(stack(vec![text("4", Tone::Normal)]));
        assert_eq!(label(&bare), "4");
    }

    #[test]
    fn the_frame_is_a_selectable_option_and_a_stale_one_leaves_the_tree() {
        let answer = view(stack(vec![text("2+2", Tone::Muted)]));
        assert_eq!(
            accessible(&answer, true, false),
            Accessible::labelled(Role::ListBoxOption, "4, 2+2").selected(true)
        );
        assert_eq!(
            accessible(&answer, false, true),
            Accessible::labelled(Role::ListBoxOption, "4, 2+2")
                .selected(false)
                .hidden()
        );
    }

    #[test]
    fn the_option_key_cannot_be_a_rows_key() {
        let answer = view(stack(Vec::new()));
        assert_eq!(option_key(&answer), "\u{0}inline/calculator/result");
        // A row's key is `<source>/<id>`, and neither part can start with
        // the NUL the inline's key starts with.
        assert!(!"calculator/\u{0}inline/calculator/result".starts_with('\u{0}'));
    }

    #[test]
    fn icons_are_found_depth_first_with_their_size() {
        let icon = |name: &str| ui::icon(Icon::HeroIcon(name.into()));
        let content = stack(vec![
            icon("a").small().into(),
            stack(vec![icon("b").into(), icon("gone").small().into()]),
        ]);
        // The resolver drops `gone` as the host drops an icon that fails
        // its gate: the node stays and has no icon.
        let content = valid(content, &mut |icon| match icon {
            Icon::HeroIcon(name) if name != "gone" => Some(EntryIcon::HeroIcon(name)),
            _ => None,
        });
        let found: Vec<(String, f32)> = icons(&content)
            .into_iter()
            .map(|(icon, size)| (format!("{icon:?}"), icon_points(size)))
            .collect();
        assert_eq!(
            found,
            [
                (format!("{:?}", EntryIcon::HeroIcon("a".into())), 16.0),
                (format!("{:?}", EntryIcon::HeroIcon("b".into())), 20.0),
            ]
        );
    }
}
