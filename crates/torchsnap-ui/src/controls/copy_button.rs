// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `CopyButton`: puts a given text on the clipboard and shows a
//! confirmation for a moment. A window of an app without text
//! selection gives every copyable value one of these.
//! It is a text button, or with [`CopyButton::icon`] a clipboard icon that
//! turns into a check mark, for a place where a labelled button is too
//! heavy.

use std::time::Duration;

use gpui::{
    App, ClipboardItem, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Task, Window, div,
};

use super::button::{Button, ButtonVariant};
use crate::assets::HeroIconAssets;
use crate::focus_ring::RingGroup;
use crate::icon::{Icon, IconTone};
use crate::overlay::tooltip::Tooltip;
use crate::scroll::child_id;
use crate::traits::{ControlSize, Disableable, Sizable};

/// How long "copied" shows.
pub const COPIED_FOR: Duration = Duration::from_millis(1500);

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
    size: ControlSize,
    disabled: bool,
    icon: bool,
    ring_group: Option<(RingGroup, usize)>,
}

impl CopyButton {
    /// The side of the icon an icon button shows.
    pub const ICON_SIZE: f32 = 14.0;

    /// A button showing `label` that copies `text`, then shows
    /// `copied_label` for [`COPIED_FOR`].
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
            size: ControlSize::Small,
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

    /// Shows a clipboard icon in place of the label, a check mark while the
    /// copy is confirmed. The labels stay the button's accessible name and
    /// its tooltip.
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
                    cx.background_executor().timer(COPIED_FOR).await;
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
        let button = if self.icon {
            let (name, tone) = if copied {
                ("check", IconTone::Accent)
            } else {
                ("clipboard-document", IconTone::Muted)
            };
            let glyph = Icon::hero(&HeroIconAssets::new(), name)
                .size(Self::ICON_SIZE)
                .tone(tone);
            Button::icon(button_id, glyph, label.clone())
        } else {
            Button::new(button_id, label.clone())
        }
        .variant(ButtonVariant::Quiet)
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
    fn with_size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::{ClipboardItem, TestAppContext, VisualTestContext};

    use super::*;
    use crate::controls::testing::{click_selector, focus_first_tab_stop, press, target};
    use crate::test_support::probe;

    fn copy_button(id: &'static str) -> CopyButton {
        CopyButton::new(id, "ssh-ed25519 AAAA", "Copy", "Copied")
    }

    fn shows_copied(cx: &mut VisualTestContext) -> bool {
        cx.debug_bounds("copy-copied").is_some()
    }

    fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
        cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
    }

    fn redraw(cx: &mut VisualTestContext) {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_click_copies_the_text_and_shows_copied(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(copy_button("key")));
        assert!(!shows_copied(cx));
        click_selector(cx, "copy-idle");
        assert_eq!(clipboard(cx).as_deref(), Some("ssh-ed25519 AAAA"));
        assert!(shows_copied(cx));
    }

    #[gpui::test]
    fn enter_and_space_copy_too(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(copy_button("key")));
        focus_first_tab_stop(cx);
        press(cx, "enter");
        assert_eq!(clipboard(cx).as_deref(), Some("ssh-ed25519 AAAA"));
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("other".into())));
        press(cx, "space");
        assert_eq!(clipboard(cx).as_deref(), Some("ssh-ed25519 AAAA"));
    }

    #[gpui::test]
    fn copied_ends_after_the_delay(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(copy_button("key")));
        click_selector(cx, "copy-idle");
        cx.executor()
            .advance_clock(COPIED_FOR - Duration::from_millis(1));
        cx.run_until_parked();
        assert!(shows_copied(cx));
        cx.executor().advance_clock(Duration::from_millis(1));
        cx.run_until_parked();
        assert!(!shows_copied(cx));
    }

    #[gpui::test]
    fn a_second_copy_restarts_the_delay(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(copy_button("key")));
        click_selector(cx, "copy-idle");
        cx.executor().advance_clock(COPIED_FOR / 2);
        click_selector(cx, "copy-copied");
        cx.executor()
            .advance_clock(COPIED_FOR / 2 + Duration::from_millis(1));
        cx.run_until_parked();
        assert!(
            shows_copied(cx),
            "the first timer must not end the second copy"
        );
        cx.executor().advance_clock(COPIED_FOR / 2);
        cx.run_until_parked();
        assert!(!shows_copied(cx));
    }

    #[gpui::test]
    fn a_disabled_button_copies_nothing(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(copy_button("key").disabled(true)));
        click_selector(cx, "copy-idle");
        focus_first_tab_stop(cx);
        press(cx, "enter");
        assert_eq!(clipboard(cx), None);
        assert!(!shows_copied(cx));
    }

    #[gpui::test]
    fn copied_survives_a_redraw_and_ends_with_a_changed_id(cx: &mut TestAppContext) {
        let id = Rc::new(Cell::new("first"));
        let (_, cx) = probe(cx, {
            let id = id.clone();
            move || target(copy_button(id.get()))
        });
        click_selector(cx, "copy-idle");
        redraw(cx);
        assert!(shows_copied(cx), "the state outlives frames");
        id.set("second");
        redraw(cx);
        assert!(!shows_copied(cx), "a new id starts without a confirmation");
    }

    #[gpui::test]
    fn both_states_take_the_height_of_the_button(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(copy_button("key")));
        let idle = cx.debug_bounds("target").expect("laid out").size.height;
        assert_eq!(f32::from(idle), Button::SMALL_HEIGHT);
        click_selector(cx, "copy-idle");
        let copied = cx.debug_bounds("target").expect("laid out").size.height;
        assert_eq!(f32::from(copied), Button::SMALL_HEIGHT);
    }

    // ---- the icon form ----

    fn icon_button(id: &'static str) -> CopyButton {
        copy_button(id).icon()
    }

    #[gpui::test]
    fn an_icon_button_is_a_square_that_keeps_its_size_when_copied(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(icon_button("key")));
        let idle = cx.debug_bounds("target").expect("laid out").size;
        assert_eq!(f32::from(idle.width), Button::SMALL_HEIGHT, "a square");
        assert_eq!(f32::from(idle.height), Button::SMALL_HEIGHT);
        click_selector(cx, "copy-idle");
        let copied = cx.debug_bounds("target").expect("laid out").size;
        assert_eq!(copied, idle);
    }

    #[gpui::test]
    fn clicking_an_icon_button_copies_and_shows_copied(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(icon_button("key")));
        assert!(!shows_copied(cx));
        click_selector(cx, "copy-idle");
        assert_eq!(clipboard(cx).as_deref(), Some("ssh-ed25519 AAAA"));
        assert!(shows_copied(cx));
        cx.executor().advance_clock(COPIED_FOR);
        cx.run_until_parked();
        assert!(!shows_copied(cx), "the check mark goes after the delay");
    }

    #[gpui::test]
    fn enter_presses_an_icon_button(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(icon_button("key")));
        focus_first_tab_stop(cx);
        press(cx, "enter");
        assert_eq!(clipboard(cx).as_deref(), Some("ssh-ed25519 AAAA"));
    }

    #[gpui::test]
    fn a_disabled_icon_button_copies_nothing(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(icon_button("key").disabled(true)));
        click_selector(cx, "copy-idle");
        focus_first_tab_stop(cx);
        press(cx, "enter");
        assert_eq!(clipboard(cx), None);
        assert!(!shows_copied(cx));
    }
}
