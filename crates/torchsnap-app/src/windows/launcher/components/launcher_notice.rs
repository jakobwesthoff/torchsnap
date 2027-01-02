// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A notice under the search row: one line, a button that acts on what it
//! says (by default a link to the Gadgets settings page, for gadgets that
//! failed to start) and, for one that can be dismissed, one to dismiss it.
//! It is not a `Banner`, which is a rounded box with a border of its own
//! that wraps its message.

use std::rc::Rc;
use torchsnap_ui::text::label::ScaleStyled;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{App, Div, ElementId, SharedString, Stateful, Window, div, prelude::*, px, svg};

use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::controls::Button;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;
use torchsnap_ui::theme::Metrics;
use torchsnap_ui_kit::components::ButtonSize;

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct LauncherNotice {
    message: SharedString,
    /// What assistive technology reads instead of the cut-off line.
    description: Option<SharedString>,
    /// Prefix of the element ids and debug selectors.
    ids: SharedString,
    open_label: SharedString,
    /// What assistive technology calls the Dismiss button.
    dismiss_label: Option<SharedString>,
    on_open: Option<Handler>,
    on_dismiss: Option<Handler>,
    /// What the open button starts is running.
    busy: bool,
    /// The line reports something without alerting.
    quiet: bool,
    /// Part of the line's id, see [`LauncherNotice::announcement`].
    announcement: u64,
}

impl LauncherNotice {
    /// Padding and the small buttons. The notice has no border of its own:
    /// the line between it and the results is the results panel's top line,
    /// and a border of the notice's would lie square on the card's rounded
    /// bottom edge when no results follow. The window's geometry has no
    /// theme to ask, so it takes the standard metrics, which every theme
    /// has.
    pub fn height() -> f32 {
        8.0 + f32::from(Button::height(ButtonSize::Small, &Metrics::standard())) + 8.0
    }

    pub fn new(message: impl Into<SharedString>) -> Self {
        Self {
            message: message.into(),
            description: None,
            ids: "gadget-notice".into(),
            open_label: "Gadget settings".into(),
            dismiss_label: None,
            on_open: None,
            on_dismiss: None,
            busy: false,
            quiet: false,
            announcement: 0,
        }
    }

    /// What the open button starts is running: the button is disabled,
    /// and the notice is [`quiet`](Self::quiet).
    #[must_use]
    pub fn busy(mut self) -> Self {
        self.busy = true;
        self.quiet()
    }

    /// The line is a status in the quiet colour, not an alert.
    #[must_use]
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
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
    /// `<ids>-dismiss`, for notices that show together.
    #[must_use]
    pub fn ids(mut self, ids: impl Into<SharedString>) -> Self {
        self.ids = ids.into();
        self
    }

    /// The Dismiss button's name for assistive technology, which tells the
    /// buttons of several rows apart.
    #[must_use]
    pub fn dismiss_label(mut self, label: impl Into<SharedString>) -> Self {
        self.dismiss_label = Some(label.into());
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
fn line(ids: &str, announcement: u64, quiet: bool, label: SharedString) -> Stateful<Div> {
    let role = if quiet { Role::Status } else { Role::Alert };
    Accessible::labelled(role, label).apply(div().id(ElementId::NamedInteger(
        format!("{ids}-text").into(),
        announcement,
    )))
}

impl RenderOnce for LauncherNotice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let (tint, icon) = if self.quiet {
            (palette.text_secondary, "heroicons/information-circle.svg")
        } else {
            (palette.danger_text, "heroicons/exclamation-triangle.svg")
        };
        let ids = self.ids.clone();
        let mut open = Button::new(format!("{ids}-open"), self.open_label.clone())
            .small()
            .disabled(self.busy);
        if let Some(handler) = self.on_open {
            open = open.on_click(move |window, cx| handler(window, cx));
        }
        let dismiss = self.on_dismiss.map(|handler| {
            let mut button = Button::new(format!("{ids}-dismiss"), "Dismiss")
                .small()
                .on_click(move |window, cx| handler(window, cx));
            if let Some(label) = self.dismiss_label {
                button = button.aria_label(label);
            }
            let selector = format!("{ids}-dismiss");
            div().debug_selector(move || selector).child(button)
        });

        div()
            .debug_selector({
                let ids = ids.clone();
                move || ids.to_string()
            })
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(Self::height()))
            .flex_none()
            .px(px(20.))
            .text_scale(TextSize::Sm, &torchsnap_ui::theme::metrics(cx))
            .text_color(tint)
            .child(svg().path(icon).size(px(16.)).flex_none().text_color(tint))
            .child(
                line(
                    &ids,
                    self.announcement,
                    self.quiet,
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
            .children(dismiss)
    }
}

#[cfg(test)]
#[path = "launcher_notice_tests.rs"]
mod tests;
