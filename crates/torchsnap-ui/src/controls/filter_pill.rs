// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `FilterPill`: a toggle that switches one filter on or off and can
//! show how many items it matches.

use crate::text::label::ScaleStyled;
use std::rc::Rc;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    App, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Toggled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::primitive::style;
use crate::theme::{self, Colors};
use crate::traits::Disableable;

use super::interaction::{Handler, Ring, interactive};

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct FilterPill {
    id: ElementId,
    label: SharedString,
    active: bool,
    count: Option<usize>,
    accessible: Accessible,
    tint: Option<Hsla>,
    on_change: Option<ChangeHandler>,
}

/// The colours of one pill state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PillColors {
    pub border: Hsla,
    /// The fill at rest; an inactive pill has none.
    pub fill: Option<Hsla>,
    pub hover: Hsla,
    pub text: Hsla,
}

/// An active pill is drawn in `tint`, the accent unless the caller gives
/// the filter a colour of its own. An inactive pill is neutral either way.
///
/// A tint colours the border, the fill and the dot but not the label: the
/// level colours that fit the dark theme are 1.6:1 to 2.6:1 against the
/// light theme's surface, too faint for 12 px text, so the label keeps the
/// primary text colour (tested for both themes).
fn pill_colors(palette: &Colors, tint: Option<Hsla>, active: bool) -> PillColors {
    if active {
        let colour = tint.unwrap_or(palette.accent);
        PillColors {
            border: style::tint(colour, 0.5),
            fill: Some(style::tint(colour, 0.1)),
            hover: style::tint(colour, 0.2),
            text: if tint.is_some() {
                palette.text
            } else {
                palette.accent_text
            },
        }
    } else {
        PillColors {
            border: palette.border,
            fill: None,
            hover: palette.hover,
            text: palette.text_secondary,
        }
    }
}

impl FilterPill {
    /// The colours a pill with `tint` draws in the given state, so a
    /// caller that picks tints can check them against its theme.
    pub fn colors(palette: &Colors, tint: Option<Hsla>, active: bool) -> PillColors {
        pill_colors(palette, tint, active)
    }
    /// The side of the dot a tinted pill shows before its label.
    pub const DOT: f32 = 6.0;

    /// A pill named by its visible `label`, with the filter `active` or
    /// not.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, active: bool) -> Self {
        let label = label.into();
        Self {
            id: id.into(),
            accessible: Accessible::labelled(Role::Button, label.clone()),
            label,
            active,
            count: None,
            tint: None,
            on_change: None,
        }
    }

    /// Draws the pill in `tint` while it is active and puts a dot of that
    /// colour before the label, so the pill carries the colour of what it
    /// filters.
    #[must_use]
    pub fn tint(mut self, tint: Hsla) -> Self {
        self.tint = Some(tint);
        self
    }

    /// Shows how many items the filter matches.
    #[must_use]
    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self.accessible = self.accessible.valued(count.to_string());
        self
    }

    /// Receives the value the pill asks for, the opposite of the one it
    /// shows.
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    #[cfg(test)]
    pub(crate) fn accessible(&self) -> &Accessible {
        &self.accessible
    }
}

impl RenderOnce for FilterPill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let height = crate::theme::metrics(cx).control_sm;
        let active = self.active;
        let handler: Option<Handler> = self.on_change.map(|on_change| -> Handler {
            Rc::new(move |window, cx| on_change(&!active, window, cx))
        });

        let mut pill = div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(height)
            .px(px(10.))
            .rounded_full()
            .border_1()
            .text_scale(TextSize::Sm, &crate::theme::metrics(cx))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .aria_toggled(Toggled::from(active));
        let colors = pill_colors(&palette, self.tint, active);
        let hover = colors.hover;
        pill = pill
            .border_color(colors.border)
            .text_color(colors.text)
            .hover(move |style| style.bg(hover));
        if let Some(fill) = colors.fill {
            pill = pill.bg(fill);
        }
        // The dot stays when the pill is off, dimmed, so toggling does not
        // change the pill's width.
        if let Some(tint) = self.tint {
            let dot = if active { tint } else { style::tint(tint, 0.4) };
            pill = pill.child(
                div()
                    .debug_selector(|| "filter-pill-dot".into())
                    .flex_none()
                    .size(px(Self::DOT))
                    .rounded_full()
                    .bg(dot),
            );
        }
        pill = pill.child(self.label);
        if let Some(count) = self.count {
            pill = pill.child(div().opacity(0.7).child(count.to_string()));
        }
        let ring = Ring::kept((self.id, "focus"), f32::from(height) / 2., window, cx).bordered(1.);
        interactive(pill, self.accessible, handler, ring, cx)
    }
}

/// A disabled pill takes no focus and reports no change.
impl Disableable for FilterPill {
    fn disabled(mut self, disabled: bool) -> Self {
        self.accessible.disabled = disabled;
        self
    }
}

#[cfg(test)]
#[path = "filter_pill_tests.rs"]
mod tests;
