// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The inline view of a search: the one gadget-drawn view above the rows
//! (ADR 0035). The renderer draws it as the kit's card around the view's
//! content, inside an actionable that marks the card's selection; what the
//! frame says, its option key and its height are the launcher's.
//!
//! The card is as tall as its content, between 56 and 140 points, and
//! clips what does not fit. The caller reads the frame's laid-out height
//! back (`on_measure`) for its page arithmetic, since a wrapped text's
//! height is only known once GPUI laid it out.
//!
//! For assistive technology the frame is one option of the results list,
//! named by its title and caption; the nodes inside are hidden from the
//! tree, as a row's title and subtitle are.

use gpui::{AnyElement, App, ClickEvent, MouseMoveEvent, Window, canvas, div, prelude::*, px};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::traits::Selectable as _;
use torchsnap_ui_kit::components::{card, card_child_parent};
use torchsnap_ui_kit::primitives::ActionableProps;
use torchsnap_ui_kit::text::Line;
use torchsnap_ui_kit::tokens::Color;
use torchsnap_ui_kit::{Actions, Primitive, path};

use crate::ports::launcher::InlineView;

/// The id of the frame, and the selector tests find it by.
pub const FRAME_ID: &str = "inline-view";

/// The key of the actionable around the card, the root of the tree the
/// renderer draws.
const ACTIONABLE_KEY: &str = "inline";

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MouseMoveHandler = Box<dyn Fn(&MouseMoveEvent, &mut Window, &mut App)>;
type MeasureHandler = Box<dyn Fn(f32, &mut Window, &mut App)>;

// =========================================================
// What the frame says
// =========================================================

/// The frame's name for assistive technology: the title, and after a
/// comma the caption, the first secondary text of the content. A
/// calculator's answer reads "4, 2+2".
pub(in crate::windows::launcher) fn label(view: &InlineView) -> String {
    let mut caption = None;
    view.content.walk(&mut |node| {
        if caption.is_none()
            && let Primitive::Text(text) = node
            && text.color == Color::TextSecondary
        {
            caption = Some(text.text.as_str().to_owned());
        }
    });
    match caption {
        Some(caption) if !caption.is_empty() => format!("{}, {caption}", view.title),
        _ => view.title.clone(),
    }
}

/// The frame as an option of the results list. A stale frame, the view
/// of the previous query, is no option: it cannot be selected and leaves
/// the tree until its search answers.
pub(in crate::windows::launcher) fn accessible(
    view: &InlineView,
    selected: bool,
    stale: bool,
) -> Accessible {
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
pub(in crate::windows::launcher) fn option_key(view: &InlineView) -> String {
    format!("\u{0}inline/{}/{}", view.owner, view.key)
}

// =========================================================
// The tree the renderer draws
// =========================================================

/// The first segment of every path the renderer gives the view's nodes,
/// one per gadget.
pub(in crate::windows::launcher) fn render_root(view: &InlineView) -> String {
    format!("inline:{}", view.owner)
}

/// What the renderer draws for `view`: its content in the kit's card,
/// inside an actionable that shows the launcher's selection on the card.
/// The actionable has no actions, so a click on it runs nothing; the
/// frame's own click runs the view's primary slot.
pub(in crate::windows::launcher) fn tree(view: &InlineView) -> Primitive<String> {
    Primitive::from(ActionableProps {
        key: ACTIONABLE_KEY.to_owned(),
        label: Line::sanitized(&view.title),
        actions: Actions::new(),
        disabled: false,
        query_preview: None,
        child: card(view.content.clone()),
    })
}

/// The part of the renderer's path of a content node that comes before
/// the UI tree path of it: the host indexed the content as a tree of its
/// own, while the renderer draws it below the actionable and the card.
pub(in crate::windows::launcher) fn content_prefix(view: &InlineView) -> String {
    let actionable = path::child(&render_root(view), Some(ACTIONABLE_KEY), 0);
    card_child_parent(&path::child(&actionable, None, 0))
}

// =========================================================
// The frame
// =========================================================

#[derive(IntoElement)]
pub struct InlineFrame {
    /// What the frame is for assistive technology: an option of its list.
    accessible: Accessible,
    /// The view's tree, drawn by the renderer.
    content: AnyElement,
    on_click: Option<ClickHandler>,
    on_mouse_move: Option<MouseMoveHandler>,
    on_measure: Option<MeasureHandler>,
}

impl InlineFrame {
    pub fn new(accessible: Accessible, content: AnyElement) -> Self {
        Self {
            accessible,
            content,
            on_click: None,
            on_mouse_move: None,
            on_measure: None,
        }
    }

    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    #[must_use]
    pub fn on_mouse_move(
        mut self,
        handler: impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_mouse_move = Some(Box::new(handler));
        self
    }

    /// Runs with the frame's height each time it is laid out.
    #[must_use]
    pub fn on_measure(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_measure = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for InlineFrame {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let measure = self.on_measure;
        self.accessible
            .apply(div().id(FRAME_ID))
            .debug_selector(|| FRAME_ID.into())
            .relative()
            .w_full()
            .when_some(self.on_mouse_move, |frame, handler| {
                frame.on_mouse_move(handler)
            })
            .when_some(self.on_click, |frame, handler| frame.on_click(handler))
            .child(
                // The frame speaks for its content, so the nodes inside
                // stay out of the tree.
                Accessible::new(Role::Group)
                    .hidden()
                    .apply(div().id("inline-content"))
                    .w_full()
                    .child(self.content),
            )
            .child(
                canvas(
                    move |bounds, window, cx| {
                        if let Some(measure) = &measure {
                            measure(f32::from(bounds.size.height), window, cx);
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full(),
            )
    }
}

#[cfg(test)]
#[path = "inline_view_tests.rs"]
mod tests;
