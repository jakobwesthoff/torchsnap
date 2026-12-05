// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The install review as a modal over the settings window.

use std::cell::Cell;
use std::rc::Rc;
use torchsnap_ui::flex::{h_flex, v_flex};
use torchsnap_ui::text::label::ScaleStyled;
use torchsnap_ui_kit::components::ButtonKind;
use torchsnap_ui_kit::tokens::{Scale, TextSize};

use gpui::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Text, div, px,
};
use torchsnap_install::InstallRequestId;
use torchsnap_install::permission_groups::{EntryTag, GroupEntry, PermissionGroup};
use torchsnap_install::review::Change;
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::controls::button::Button;
use torchsnap_ui::controls::copy_button::CopyButton;
use torchsnap_ui::focus_ring::REACH;
use torchsnap_ui::layout::permission_list::{
    Node, OtherSystems, PermissionEntry as UiEntry, PermissionGroup as UiGroup,
    PermissionLine as UiLine, PermissionList, PermissionTag,
};
use torchsnap_ui::overlay::modal::Modal;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;

use super::review::{Body, Identity, Notice, ReviewView, Reviewed, describe};
use crate::install;

/// Hands out the text nodes of one review. The review has far more
/// strings than a fixed name could tell apart, so each gets the next
/// number below the request's id.
#[derive(Clone)]
struct Nodes {
    owner: ElementId,
    /// The request's text-node prefix, which ids of other parts share.
    prefix: SharedString,
    next: Rc<Cell<usize>>,
}

impl Nodes {
    fn new(request_id: &InstallRequestId) -> Self {
        let prefix = SharedString::from(format!("install-review-text-{request_id}"));
        Self {
            owner: prefix.clone().into(),
            prefix,
            next: Rc::new(Cell::new(0)),
        }
    }

    /// An id for a tag, numbered from the same counter as the texts so
    /// two tags with the same label never share one.
    fn tag_id(&self) -> ElementId {
        let n = self.next.get();
        self.next.set(n + 1);
        SharedString::from(format!("{}-tag-{n}", self.prefix)).into()
    }

    /// An id for a text, numbered from the same counter as the tags.
    fn text_id(&self) -> ElementId {
        let n = self.next.get();
        self.next.set(n + 1);
        (self.owner.clone(), SharedString::from(format!("text-{n}"))).into()
    }

    fn text(&self, string: impl Into<SharedString>) -> Text {
        Text::new(self.text_id(), string.into())
    }
}

/// The tallest the review's body grows before it scrolls.
pub(super) const MAX_BODY_HEIGHT: f32 = 320.0;

#[cfg(test)]
thread_local! {
    static RAISED_BODY_LIMIT: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

/// Runs `draw` with the review body's scroll limit raised to `limit` points
/// on this thread, so a picture of a long review shows all of it, and
/// restores the previous limit afterwards.
#[cfg(test)]
pub(in crate::windows::settings) fn with_body_height_limit<T>(
    limit: f32,
    draw: impl FnOnce() -> T,
) -> T {
    let before = RAISED_BODY_LIMIT.with(|cell| cell.replace(Some(limit)));
    let result = draw();
    RAISED_BODY_LIMIT.with(|cell| cell.set(before));
    result
}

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
            .kind(ButtonKind::Outline)
            .on_click(cancel),
    );
    if let Some(label) = view.primary {
        let (installs, id) = (installs.clone(), request.id.clone());
        modal = modal.primary(
            Button::new("install-confirm", label)
                .kind(ButtonKind::Filled(Scale::Accent))
                .on_click(move |_, cx| {
                    installs.update(cx, |model, cx| model.confirm(&id, cx));
                }),
        );
    }
    Some(modal)
}

fn body(view: &ReviewView, request_id: &InstallRequestId, nodes: &Nodes, cx: &App) -> AnyElement {
    let palette = theme::palette(cx);
    let text = |text: String| {
        div()
            .text_scale(TextSize::Base, &torchsnap_ui::theme::metrics(cx))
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
        .max_h(px(MAX_BODY_HEIGHT + 2. * REACH))
        .p(px(REACH))
        .m(px(-REACH))
        .overflow_y_scroll();
    #[cfg(test)]
    if let Some(limit) = RAISED_BODY_LIMIT.with(std::cell::Cell::get) {
        column = column.max_h(px(limit + 2. * REACH));
    }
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
    request_id: &InstallRequestId,
    nodes: &Nodes,
    cx: &App,
) -> AnyElement {
    let palette = theme::palette(cx);
    let mut block = v_flex().gap(px(8.)).child(
        div()
            .text_scale(TextSize::Base, &torchsnap_ui::theme::metrics(cx))
            .text_color(palette.danger_text)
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
                .rounded(torchsnap_ui::theme::metrics(cx).radius_md)
                .bg(palette.surface_subtle)
                .text_scale(TextSize::Sm, &torchsnap_ui::theme::metrics(cx))
                .text_color(palette.text_secondary)
                .child(nodes.text(detail.to_owned())),
        );
    }
    block
        .child(
            h_flex().child(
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
    let metrics = theme::metrics(cx);
    // A line is 4 points taller than its text, which fits no step's line height.
    let line = |text: String, step: TextSize, color| {
        let size = metrics.text(step).size;
        div()
            .text_size(size)
            .line_height(size + px(4.))
            .text_color(color)
            .child(nodes.text(text))
    };
    let mut block = v_flex().gap(px(2.)).child(
        line(
            identity.name_and_version.clone(),
            TextSize::Base,
            palette.text,
        )
        .font_weight(FontWeight::MEDIUM),
    );
    block = block.child(line(
        identity.id.to_string(),
        TextSize::Sm,
        palette.text_muted,
    ));
    if let Some(description) = &identity.description {
        block = block.child(line(
            description.clone(),
            TextSize::Base,
            palette.text_secondary,
        ));
    }
    block = block.child(line(
        identity.source_path.clone(),
        TextSize::Sm,
        palette.text_muted,
    ));
    if let Some(provenance) = &identity.provenance {
        block = block.child(line(
            provenance.clone(),
            TextSize::Sm,
            palette.text_secondary,
        ));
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
                    .text_scale(TextSize::Base, &torchsnap_ui::theme::metrics(cx))
                    .text_color(color)
                    .child(nodes.text(text.clone())),
            ),
        );
    }
    if let Some(summary) = &reviewed.summary {
        column = column.child(
            div()
                .text_scale(TextSize::Sm, &torchsnap_ui::theme::metrics(cx))
                .text_color(palette.text_secondary)
                .child(nodes.text(summary.clone())),
        );
    }
    if reviewed.groups.is_empty() {
        return column.child(
            div()
                .text_scale(TextSize::Sm, &torchsnap_ui::theme::metrics(cx))
                .text_color(palette.text_muted)
                .child(nodes.text("This gadget asks for no permissions.")),
        );
    }
    let groups = reviewed
        .groups
        .iter()
        .map(|group| group_view(group, reviewed.show_changes))
        .collect();
    let nodes = nodes.clone();
    column.child(
        PermissionList::new("install-review-permissions", groups)
            .gap(12.)
            .node_ids(move |node, _| match node {
                Node::Text => nodes.text_id(),
                Node::Tag => nodes.tag_id(),
            }),
    )
}

/// The review's groups in the form the permission list draws.
fn group_view(group: &PermissionGroup, show_changes: bool) -> UiGroup {
    let entries = |entries: &[GroupEntry]| -> Vec<UiEntry> {
        entries
            .iter()
            .map(|entry| entry_view(entry, show_changes))
            .collect()
    };
    UiGroup {
        icon: group
            .icon
            .strip_prefix("heroicons:")
            .map(|name| SharedString::from(format!("heroicons/{name}.svg"))),
        note: group.note.map(SharedString::from),
        tag: group
            .broad
            .then(|| PermissionTag::new("Broad access", Scale::Warning)),
        other_systems: (!group.other_systems.is_empty()).then(|| OtherSystems {
            label: format!("+{} for other systems", group.other_systems.len()).into(),
            entries: entries(&group.other_systems),
        }),
        ..UiGroup::new(group.title, entries(&group.entries))
    }
}

fn entry_view(entry: &GroupEntry, show_changes: bool) -> UiEntry {
    let tags = |tags: &[EntryTag]| -> Vec<PermissionTag> {
        tags.iter()
            .map(|tag| PermissionTag::new(tag.label, Scale::Warning))
            .collect()
    };
    let marker = match (show_changes, entry.change) {
        (true, Change::Added) => Some("New"),
        (true, Change::Removed) => Some("Removed"),
        _ => None,
    };
    let text = match &entry.detail {
        Some(detail) => format!("{} {detail}", entry.text),
        None => entry.text.clone(),
    };
    UiEntry {
        removed: entry.change == Change::Removed,
        tags: tags(&entry.tags)
            .into_iter()
            .chain(marker.map(|marker| PermissionTag::new(marker, Scale::Accent)))
            .collect(),
        lines: entry
            .lines
            .iter()
            .map(|line| UiLine {
                text: line.text.clone().into(),
                tags: tags(&line.tags),
            })
            .collect(),
        ..UiEntry::new(text)
    }
}

#[cfg(test)]
#[path = "modal_tests.rs"]
mod tests;
