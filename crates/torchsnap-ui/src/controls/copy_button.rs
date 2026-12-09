// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `CopyButton`: puts a given text on the clipboard and shows a
//! confirmation for a moment. A window of an app without text
//! selection gives every copyable value one of these.
//! It shows a clipboard icon that turns into a check mark while the copy
//! is confirmed, before its label, or with [`CopyButton::icon`] alone, for
//! a place where a labelled button is too heavy.

use std::time::Duration;
use torchsnap_ui_kit::components::ButtonKind;

use gpui::{
    App, ClipboardItem, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Task, Window, div,
};

use super::button::Button;
use crate::assets::HeroIconAssets;
use crate::focus_ring::RingGroup;
use crate::icon::Icon;
use crate::overlay::tooltip::Tooltip;
use crate::scroll::child_id;
use crate::theme::IconStep;
use crate::traits::{Disableable, Sizable};
use torchsnap_ui_kit::components::ButtonSize;
use torchsnap_ui_kit::tokens::{Color, Step};

/// How long "copied" shows.
pub const COPIED_DURATION: Duration = Duration::from_millis(1500);

/// Whether the confirmation shows, and the timer that ends it.
#[derive(Default)]
struct CopyState {
    copied: bool,
    reset: Option<Task<()>>,
}

#[derive(IntoElement)]
pub struct CopyButton {
    id: ElementId,
    text: SharedString,
    label: SharedString,
    copied_label: SharedString,
    size: ButtonSize,
    disabled: bool,
    icon: bool,
    ring_group: Option<(RingGroup, usize)>,
}

/// The icon of the button: a Heroicon of the `sm` step.
fn glyph(name: &str, color: Color) -> Icon {
    Icon::hero(&HeroIconAssets::new(), name)
        .size(IconStep::Sm)
        .color(color)
}

impl CopyButton {
    /// A button showing a clipboard icon and `label` that copies `text`,
    /// then shows a check mark and `copied_label` for [`COPIED_DURATION`].
    pub fn new(
        id: impl Into<ElementId>,
        text: impl Into<SharedString>,
        label: impl Into<SharedString>,
        copied_label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            label: label.into(),
            copied_label: copied_label.into(),
            size: ButtonSize::Small,
            disabled: false,
            icon: false,
            ring_group: None,
        }
    }

    /// Leaves the drawing of the focus ring to `group`, as member `index`.
    /// See [`Button::ring_group`].
    #[must_use]
    pub fn ring_group(mut self, group: &RingGroup, index: usize) -> Self {
        self.ring_group = Some((group.clone(), index));
        self
    }

    /// Shows the icon without the label. The labels stay the button's
    /// accessible name and its tooltip.
    #[must_use]
    pub fn icon(mut self) -> Self {
        self.icon = true;
        self
    }
}

impl RenderOnce for CopyButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| CopyState::default());
        let copied = state.read(cx).copied;

        let text = self.text;
        let on_click = move |_: &mut Window, cx: &mut App| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
            state.update(cx, |state, cx| {
                state.copied = true;
                // Replacing the task cancels the previous timer, so the
                // newest copy always gets the full delay.
                state.reset = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(COPIED_DURATION).await;
                    crate::released::ignore_released(this.update(cx, |state, cx| {
                        state.copied = false;
                        state.reset = None;
                        cx.notify();
                    }));
                }));
                cx.notify();
            });
        };

        let (label, selector) = if copied {
            (self.copied_label, "copy-copied")
        } else {
            (self.label, "copy-idle")
        };
        let button_id = (self.id.clone(), "button");
        let (name, color) = if copied {
            ("check", Color::Accent(Step::of(9)))
        } else {
            ("clipboard-document", Color::TextMuted)
        };
        let glyph = glyph(name, color);
        let button = if self.icon {
            Button::icon(button_id, glyph, label.clone())
        } else {
            Button::with_icon(button_id, glyph, label.clone())
        }
        .kind(ButtonKind::Quiet)
        .with_size(self.size)
        .disabled(self.disabled)
        .on_click(on_click);
        let button = match &self.ring_group {
            Some((group, index)) => button.ring_group(group, *index),
            None => button,
        };
        let host = div().debug_selector(|| selector.into());
        if self.icon {
            // The icon carries no text, so the label is also its tooltip.
            host.id(child_id(&self.id, "tooltip"))
                .tooltip(Tooltip::text(label))
                .child(button)
                .into_any_element()
        } else {
            host.child(button).into_any_element()
        }
    }
}

/// A disabled button copies nothing.
impl Disableable for CopyButton {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Sizable for CopyButton {
    fn with_size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }
}

#[cfg(test)]
#[path = "copy_button_tests.rs"]
mod tests;
