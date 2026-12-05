// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The install review as a modal over the settings window.

use std::cell::Cell;

use gpui::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Text, div, px, svg,
};
use torchsnap_core::gadget_install::permission_groups::{EntryTag, GroupEntry, PermissionGroup};
use torchsnap_core::gadget_install::review::Change;
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::button::{Button, ButtonVariant};
use torchsnap_ui::controls::copy_button::CopyButton;
use torchsnap_ui::controls::disclosure::Disclosure;
use torchsnap_ui::controls::tag::Tag;
use torchsnap_ui::focus_ring::REACH;
use torchsnap_ui::overlay::modal::Modal;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;

use super::review::{Body, Identity, Notice, ReviewView, Reviewed, describe};
use crate::install;

/// Hands out the text nodes of one review. The review has far more
/// strings than a fixed name could tell apart, so each gets the next
/// number below the request's id.
struct Nodes {
    owner: ElementId,
    /// The request's text-node prefix, which ids of other parts share.
    prefix: SharedString,
    next: Cell<usize>,
}

impl Nodes {
    fn new(request_id: &str) -> Self {
        let prefix = SharedString::from(format!("install-review-text-{request_id}"));
        Self {
            owner: prefix.clone().into(),
            prefix,
            next: Cell::new(0),
        }
    }

    /// An id for a [`Tag`], numbered from the same counter as the texts so
    /// two tags with the same label never share one.
    fn tag_id(&self) -> ElementId {
        let n = self.next.get();
        self.next.set(n + 1);
        SharedString::from(format!("{}-tag-{n}", self.prefix)).into()
    }

    fn text(&self, string: impl Into<SharedString>) -> Text {
        let n = self.next.get();
        self.next.set(n + 1);
        a11y_text::text(&self.owner, format!("text-{n}"), string)
    }
}

/// The tallest the review's body grows before it scrolls.
pub(super) const BODY_MAX_HEIGHT: f32 = 320.0;

/// The modal for the request at the head of the queue, or `None` when
/// the queue is empty. One review shows at a time, in arrival order.
/// Render it as a direct child of the window's root.
pub fn review_modal(cx: &App) -> Option<Modal> {
    let installs = install::try_model(cx)?;
    let request = installs.read(cx).under_review()?.clone();
    let view = describe(&request);

    let cancel = {
        let (installs, id) = (installs.clone(), request.id.clone());
        move |_: &mut gpui::Window, cx: &mut App| {
            installs.update(cx, |model, cx| model.dismiss(&id, cx));
        }
    };
    // The id carries the request and its state, so a request that
    // finishes staging is a new modal that takes focus again.
    let state = match view.primary {
        Some(_) => "ready",
        None => "waiting",
    };
    let mut modal = Modal::new(
        SharedString::from(format!("install-review-{}-{state}", request.id)),
        view.title.clone(),
    )
    .focus_return("install-review")
    .on_cancel(cancel.clone());

    modal = modal.child(body(&view, &request.id, &Nodes::new(&request.id), cx));
    modal = modal.secondary(
        Button::new("install-cancel", view.cancel)
            .variant(ButtonVariant::Quiet)
            .on_click(cancel),
    );
    if let Some(label) = view.primary {
        let (installs, id) = (installs.clone(), request.id.clone());
        modal = modal.primary(
            Button::new("install-confirm", label)
                .variant(ButtonVariant::Primary)
                .on_click(move |_, cx| {
                    installs.update(cx, |model, cx| model.confirm(&id, cx));
                }),
        );
    }
    Some(modal)
}

fn body(view: &ReviewView, request_id: &str, nodes: &Nodes, cx: &App) -> AnyElement {
    let palette = theme::palette(cx);
    let text = |text: String| {
        div()
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(palette.text_secondary)
            .child(nodes.text(text))
            .into_any_element()
    };
    // A gadget with many grants outgrows the window, so the body
    // scrolls inside the card and the buttons stay in view. A scrolling
    // box clips the focus rings of the controls at its edge. Padding of
    // the rings' reach keeps them inside, and the same negative margin
    // leaves the text where it was.
    let mut column = div()
        .id("install-review-body")
        .debug_selector(|| "install-review-body".into())
        .flex()
        .flex_col()
        .gap(px(12.))
        .min_w_0()
        .max_h(px(BODY_MAX_HEIGHT + 2. * REACH))
        .p(px(REACH))
        .m(px(-REACH))
        .overflow_y_scroll();
    match &view.body {
        Body::Reading { file_name } => {
            column = column.child(text(format!("Reading {file_name}…")));
        }
        Body::Failed { file_name, message } => {
            column = column
                .child(text(file_name.clone()))
                .child(failure(message, None, request_id, nodes, cx));
        }
        Body::Rejected {
            identity,
            reason,
            detail,
        } => {
            column = column
                .child(identity_block(identity, nodes, cx))
                .child(failure(reason, detail.as_deref(), request_id, nodes, cx));
        }
        Body::Reviewed(reviewed) => {
            column = reviewed_block(column, reviewed, nodes, cx);
        }
    }
    column.into_any_element()
}

/// A sentence in the error colour and, when there is one, the technical
/// error behind it with a button to copy it.
fn failure(
    reason: &str,
    detail: Option<&str>,
    request_id: &str,
    nodes: &Nodes,
    cx: &App,
) -> AnyElement {
    let palette = theme::palette(cx);
    let mut block = div().flex().flex_col().gap(px(8.)).child(
        div()
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(palette.error)
            .child(nodes.text(reason.to_owned())),
    );
    let copyable = match detail {
        Some(detail) => format!("{reason}\n{detail}"),
        None => reason.to_owned(),
    };
    if let Some(detail) = detail {
        block = block.child(
            div()
                .px(px(8.))
                .py(px(6.))
                .rounded(px(6.))
                .bg(palette.surface_inset)
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(palette.text_secondary)
                .child(nodes.text(detail.to_owned())),
        );
    }
    block
        .child(
            div().flex().child(
                CopyButton::new(
                    SharedString::from(format!("copy-install-error-{request_id}")),
                    copyable,
                    "Copy details",
                    "Copied",
                )
                .small(),
            ),
        )
        .into_any_element()
}

fn identity_block(identity: &Identity, nodes: &Nodes, cx: &App) -> AnyElement {
    let palette = theme::palette(cx);
    let line = |text: String, size: f32, color| {
        div()
            .text_size(px(size))
            .line_height(px(size + 4.))
            .text_color(color)
            .child(nodes.text(text))
    };
    let mut block = div().flex().flex_col().gap(px(2.)).child(
        line(identity.name_and_version.clone(), 14., palette.text_primary)
            .font_weight(FontWeight::MEDIUM),
    );
    block = block.child(line(identity.id.clone(), 12., palette.text_muted));
    if let Some(description) = &identity.description {
        block = block.child(line(description.clone(), 14., palette.text_secondary));
    }
    block = block.child(line(identity.source_path.clone(), 12., palette.text_muted));
    if let Some(provenance) = &identity.provenance {
        block = block.child(line(provenance.clone(), 12., palette.text_secondary));
    }
    block.into_any_element()
}

fn reviewed_block(
    column: gpui::Stateful<gpui::Div>,
    reviewed: &Reviewed,
    nodes: &Nodes,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let palette = theme::palette(cx);
    let mut column = column.child(identity_block(&reviewed.identity, nodes, cx));
    if let Some(Notice { text, warning }) = &reviewed.notice {
        let (color, role) = if *warning {
            (palette.warning, Role::Alert)
        } else {
            (palette.text_secondary, Role::Status)
        };
        column = column.child(
            Accessible::new(role).apply(
                div()
                    .id("install-notice")
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(color)
                    .child(nodes.text(text.clone())),
            ),
        );
    }
    if let Some(summary) = &reviewed.summary {
        column = column.child(
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(palette.text_secondary)
                .child(nodes.text(summary.clone())),
        );
    }
    if reviewed.groups.is_empty() {
        return column.child(
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(palette.text_muted)
                .child(nodes.text("This gadget asks for no permissions.")),
        );
    }
    for group in &reviewed.groups {
        column = column.child(group_block(group, reviewed.show_changes, nodes, cx));
    }
    column
}

fn group_block(group: &PermissionGroup, show_changes: bool, nodes: &Nodes, cx: &App) -> AnyElement {
    let palette = theme::palette(cx);
    let icon = group
        .icon
        .strip_prefix("heroicons:")
        .map_or_else(|| None, |name| Some(format!("heroicons/{name}.svg")));
    let mut heading = div().flex().items_center().gap(px(6.)).child(
        div()
            .text_size(px(12.))
            .line_height(px(16.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette.text_secondary)
            .child(nodes.text(group.title)),
    );
    if group.broad {
        heading = heading.child(tag("Broad access", palette.warning, nodes));
    }
    let mut lines = div().flex().flex_col().gap(px(2.)).min_w_0().child(heading);
    if let Some(note) = group.note {
        lines = lines.child(
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(palette.text_muted)
                .child(nodes.text(note)),
        );
    }
    for entry in &group.entries {
        lines = lines.child(entry_block(entry, show_changes, nodes, cx));
    }
    if !group.other_systems.is_empty() {
        // Grants for paths that exist on another system only stay out of
        // the way, but a reviewer can still read them.
        let mut other = Disclosure::new(
            SharedString::from(format!("other-systems-{}", group.title)),
            format!("+{} for other systems", group.other_systems.len()),
        );
        for entry in &group.other_systems {
            other = other.child(entry_block(entry, show_changes, nodes, cx));
        }
        lines = lines.child(other);
    }
    let mut row = div()
        .id(SharedString::from(format!(
            "permission-group-{}",
            group.title
        )))
        .flex()
        .gap(px(8.));
    if let Some(path) = icon {
        row = row.child(
            svg()
                .path(SharedString::from(path))
                .size(px(14.))
                .mt(px(1.))
                .flex_none()
                .text_color(palette.text_muted),
        );
    }
    Accessible::labelled(Role::Group, group.title)
        .apply(row.child(lines))
        .into_any_element()
}

fn entry_block(entry: &GroupEntry, show_changes: bool, nodes: &Nodes, cx: &App) -> AnyElement {
    let palette = theme::palette(cx);
    let removed = entry.change == Change::Removed;
    let line = |text: String, tags: &[EntryTag], marker: Option<&'static str>| {
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(palette.text_muted)
            .child(if removed {
                div().line_through().child(nodes.text(text))
            } else {
                div().child(nodes.text(text))
            });
        for entry_tag in tags {
            row = row.child(tag(entry_tag.label, palette.warning, nodes));
        }
        if let Some(marker) = marker {
            row = row.child(tag(marker, palette.accent, nodes));
        }
        row
    };
    let marker = match (show_changes, entry.change) {
        (true, Change::Added) => Some("New"),
        (true, Change::Removed) => Some("Removed"),
        _ => None,
    };
    let first = match &entry.detail {
        Some(detail) => format!("{} {detail}", entry.text),
        None => entry.text.clone(),
    };
    let mut block = div()
        .flex()
        .flex_col()
        .child(line(first, &entry.tags, marker));
    for extra in &entry.lines {
        block = block.child(
            div()
                .pl(px(12.))
                .child(line(extra.text.clone(), &extra.tags, None)),
        );
    }
    block.into_any_element()
}

/// A small label, such as "Broad access" or "New".
fn tag(label: &'static str, color: gpui::Hsla, nodes: &Nodes) -> AnyElement {
    Tag::filled(nodes.tag_id(), label, color).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_string_of_a_review_is_a_node_with_its_own_id() {
        let nodes = Nodes::new("req-1");
        let first = nodes.text("Weather 1.0");
        let second = nodes.text("Weather 1.0");
        assert!(first.id().is_some(), "the text has no id");
        assert_ne!(first.id(), second.id());
        assert_eq!(first.text().as_ref(), "Weather 1.0");
    }

    #[test]
    fn two_tags_with_the_same_label_get_different_ids() {
        let nodes = Nodes::new("req-1");
        assert_ne!(nodes.tag_id(), nodes.tag_id());
    }

    #[test]
    fn the_ids_of_texts_and_tags_come_from_one_counter() {
        let nodes = Nodes::new("req-1");
        let text = nodes.text("a");
        let id = nodes.tag_id();
        let next = nodes.text("b");
        assert_ne!(text.id(), next.id());
        assert_eq!(
            id,
            ElementId::from(SharedString::from("install-review-text-req-1-tag-1"))
        );
        assert_eq!(
            next.id(),
            Some(&ElementId::from((nodes.owner.clone(), "text-2")))
        );
    }

    #[test]
    fn two_requests_never_share_an_id() {
        let a = Nodes::new("req-1").text("x");
        let b = Nodes::new("req-2").text("x");
        assert_ne!(a.id(), b.id());
    }
}
