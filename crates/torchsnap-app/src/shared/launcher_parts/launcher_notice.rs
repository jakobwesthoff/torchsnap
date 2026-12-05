// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The notice under the search row: one line, a button that acts on what
//! it says (by default a link to the Gadgets settings page, for gadgets
//! that failed to start) and one to dismiss it.

use std::rc::Rc;

use gpui::{App, Div, ElementId, SharedString, Stateful, Window, div, prelude::*, px, svg};

use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::controls::Button;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct LauncherNotice {
    message: SharedString,
    /// What assistive technology reads instead of the cut-off line.
    description: Option<SharedString>,
    /// Prefix of the element ids and debug selectors.
    ids: &'static str,
    open_label: SharedString,
    on_open: Option<Handler>,
    on_dismiss: Option<Handler>,
    /// What the open button starts is running.
    busy: bool,
    /// Part of the line's id, see [`LauncherNotice::announcement`].
    announcement: u64,
}

impl LauncherNotice {
    /// Padding, the small buttons and the divider below.
    pub const HEIGHT: f32 = 8.0 + Button::SMALL_HEIGHT + 8.0 + 1.0;

    pub fn new(message: impl Into<SharedString>) -> Self {
        Self {
            message: message.into(),
            description: None,
            ids: "gadget-notice",
            open_label: "Gadget settings".into(),
            on_open: None,
            on_dismiss: None,
            busy: false,
            announcement: 0,
        }
    }

    /// What the open button starts is running: the button is disabled,
    /// and the line is a status in the quiet colour, not an alert.
    #[must_use]
    pub fn busy(mut self) -> Self {
        self.busy = true;
        self
    }

    /// Makes the line a new node for each `count`, so assistive technology
    /// announces the same message again, such as a save of the settings
    /// that failed again with the error of the attempt before.
    #[must_use]
    pub fn announcement(mut self, count: u64) -> Self {
        self.announcement = count;
        self
    }

    /// Names the notice's elements `<ids>`, `<ids>-text`, `<ids>-open` and
    /// `<ids>-dismiss`, for a second kind of notice.
    #[must_use]
    pub fn ids(mut self, ids: &'static str) -> Self {
        self.ids = ids;
        self
    }

    #[must_use]
    pub fn open_label(mut self, label: impl Into<SharedString>) -> Self {
        self.open_label = label.into();
        self
    }

    /// The full text for assistive technology, when the visible line is
    /// shorter than what the notice has to say.
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    #[must_use]
    pub fn on_open(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(handler));
        self
    }

    #[must_use]
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }
}

/// The notice's one line. The row cuts it to one line, so the node carries
/// the whole message for assistive technology as `label`.
fn line(ids: &str, announcement: u64, busy: bool, label: SharedString) -> Stateful<Div> {
    let role = if busy { Role::Status } else { Role::Alert };
    Accessible::labelled(role, label).apply(div().id(ElementId::NamedInteger(
        format!("{ids}-text").into(),
        announcement,
    )))
}

impl RenderOnce for LauncherNotice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let (tint, icon) = if self.busy {
            (palette.text_secondary, "heroicons/information-circle.svg")
        } else {
            (palette.error, "heroicons/exclamation-triangle.svg")
        };
        let ids = self.ids;
        let mut open = Button::new(format!("{ids}-open"), self.open_label.clone())
            .small()
            .disabled(self.busy);
        if let Some(handler) = self.on_open {
            open = open.on_click(move |window, cx| handler(window, cx));
        }
        let mut dismiss = Button::new(format!("{ids}-dismiss"), "Dismiss").small();
        if let Some(handler) = self.on_dismiss {
            dismiss = dismiss.on_click(move |window, cx| handler(window, cx));
        }

        div()
            .debug_selector(move || ids.into())
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(Self::HEIGHT))
            .flex_none()
            .px(px(20.))
            .border_b(px(1.))
            .border_color(palette.border)
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(tint)
            .child(svg().path(icon).size(px(16.)).flex_none().text_color(tint))
            .child(
                line(
                    ids,
                    self.announcement,
                    self.busy,
                    self.description
                        .clone()
                        .unwrap_or_else(|| self.message.clone()),
                )
                .flex_1()
                .min_w_0()
                .truncate()
                .child(self.message),
            )
            .child(
                div()
                    .debug_selector(move || format!("{ids}-open"))
                    .child(open),
            )
            .child(
                div()
                    .debug_selector(move || format!("{ids}-dismiss"))
                    .child(dismiss),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use torchsnap_ui::test_support::laid_out_height;

    use super::*;

    #[gpui::test]
    fn the_notice_has_its_fixed_height(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            LauncherNotice::new("Clipboard failed to start").into_any_element()
        });
        assert_eq!(height, LauncherNotice::HEIGHT);
    }

    #[gpui::test]
    fn a_busy_notice_has_its_fixed_height_too(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            LauncherNotice::new("Retrying...").busy().into_any_element()
        });
        assert_eq!(height, LauncherNotice::HEIGHT);
    }

    #[test]
    fn the_line_is_an_alert_named_by_the_whole_message() {
        use gpui::{Element as _, accesskit::Node};
        let line = line("save-failure-notice", 0, false, "Could not save".into());
        assert_eq!(line.a11y_role(), Some(Role::Alert));
        let mut node = Node::new(Role::Alert);
        line.write_a11y_info(&mut node);
        assert_eq!(node.label(), Some("Could not save"));
    }

    #[test]
    fn the_line_of_a_busy_notice_is_a_status() {
        use gpui::Element as _;
        let line = line("save-failure-notice", 0, true, "Retrying...".into());
        assert_eq!(line.a11y_role(), Some(Role::Status));
    }

    #[test]
    fn each_announcement_is_a_line_of_its_own() {
        use gpui::Element;
        let first = line("save-failure-notice", 0, false, "Could not save".into());
        let again = line("save-failure-notice", 1, false, "Could not save".into());
        assert_ne!(Element::id(&first), Element::id(&again));
    }
}
