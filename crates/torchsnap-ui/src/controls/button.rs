// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Button` control: a label or an icon that runs a handler.

use std::rc::Rc;

use gpui::{
    App, ElementId, FocusHandle, FontWeight, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::focus_ring::RingGroup;
use crate::icon::Icon;
use crate::theme;
use crate::traits::{ControlSize, Disableable, Sizable};

use super::interaction::{Handler, Ring, interactive};

/// The corner radius of every button, which the focus ring follows.
const CORNER_RADIUS: f32 = 6.;

/// How loudly a button asks to be pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    /// The one main action of a view, on the accent colour.
    Primary,
    /// Text only until hovered.
    #[default]
    Quiet,
    /// An action that deletes or discards something.
    Destructive,
    /// A hairline border and no fill.
    Outline,
}

enum Content {
    Label(SharedString),
    Icon(Icon),
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    content: Content,
    accessible: Accessible,
    variant: ButtonVariant,
    size: ControlSize,
    focus_handle: Option<FocusHandle>,
    on_click: Option<Handler>,
    ring_group: Option<(RingGroup, usize)>,
}

impl Button {
    /// Height of a regular button.
    pub const HEIGHT: f32 = 32.0;
    /// Height of a small button.
    pub const SMALL_HEIGHT: f32 = 24.0;

    /// The height a button of `size` has.
    pub fn height(size: ControlSize) -> f32 {
        match size {
            ControlSize::Regular => Self::HEIGHT,
            ControlSize::Small => Self::SMALL_HEIGHT,
        }
    }

    /// A button whose visible `label` names it. GPUI draws a string child
    /// as text assistive technology does not see, so the label is also the
    /// accessible name.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self::build(
            id.into(),
            Content::Label(label.clone()),
            Accessible::labelled(Role::Button, label),
        )
    }

    /// A square button showing `icon`. Nothing visible names it, so
    /// `aria_label` is required. The icon keeps its own tone, which makes
    /// this a quiet or outline button: the accent and error fills would
    /// need a light icon.
    pub fn icon(id: impl Into<ElementId>, icon: Icon, aria_label: impl Into<SharedString>) -> Self {
        Self::build(
            id.into(),
            Content::Icon(icon),
            Accessible::labelled(Role::Button, aria_label),
        )
    }

    /// Names the button for assistive technology in place of its visible
    /// text, for a label such as "Uninstall" that repeats on a page and
    /// needs the thing it acts on.
    #[must_use]
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessible.label = Some(label.into());
        self
    }

    /// Adds text that assistive technology reads after the name, such as
    /// what a tooltip says.
    #[must_use]
    pub fn aria_description(mut self, description: impl Into<SharedString>) -> Self {
        self.accessible.description = Some(description.into());
        self
    }

    fn build(id: ElementId, content: Content, accessible: Accessible) -> Self {
        Self {
            id,
            content,
            accessible,
            variant: ButtonVariant::default(),
            size: ControlSize::default(),
            focus_handle: None,
            on_click: None,
            ring_group: None,
        }
    }

    #[must_use]
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Leaves the drawing of the focus ring to `group`, for a button whose
    /// ring reaches a neighbour that has a fill. The button is member
    /// `index` of the group.
    #[must_use]
    pub fn ring_group(mut self, group: &RingGroup, index: usize) -> Self {
        self.ring_group = Some((group.clone(), index));
        self
    }

    /// Focuses the button through `handle`, so its owner can move focus to
    /// it from code (a modal focuses its primary button when it opens).
    #[must_use]
    pub fn track_focus(mut self, handle: &FocusHandle) -> Self {
        self.focus_handle = Some(handle.clone());
        self
    }

    /// Runs on a click, and on Enter or Space while focused.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    #[cfg(test)]
    pub(crate) fn accessible(&self) -> &Accessible {
        &self.accessible
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let height = Button::height(self.size);
        let (text_size, line_height, padding) = match self.size {
            ControlSize::Regular => (14., 20., 12.),
            ControlSize::Small => (12., 16., 10.),
        };

        // Colours at rest, hovered and pressed. An accent or error fill
        // darkens; the other variants gain a quiet background.
        let (text, rest, hover, pressed) = match self.variant {
            ButtonVariant::Primary => (
                palette.on_accent,
                Some(palette.accent),
                palette.accent_hover,
                palette.accent_hover,
            ),
            ButtonVariant::Destructive => (
                palette.on_accent,
                Some(palette.error),
                palette.error.opacity(0.9),
                palette.error.opacity(0.8),
            ),
            ButtonVariant::Quiet => (
                palette.text_secondary,
                None,
                palette.surface_hover,
                palette.surface_active,
            ),
            ButtonVariant::Outline => (
                palette.text_primary,
                None,
                palette.surface_hover,
                palette.surface_active,
            ),
        };

        let mut button = div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(height))
            .rounded(px(CORNER_RADIUS))
            .text_size(px(text_size))
            .line_height(px(line_height))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .text_color(text);
        if let Some(fill) = rest {
            button = button.bg(fill);
        }
        if self.variant == ButtonVariant::Outline {
            button = button.border_1().border_color(palette.border);
        }
        match self.content {
            Content::Label(label) => button = button.px(px(padding)).child(label),
            Content::Icon(icon) => button = button.w(px(height)).child(icon),
        }
        let disabled = self.accessible.disabled;
        if !disabled {
            button = button
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed));
        }
        // A disabled button takes no focus, so `interactive` leaves its
        // handle unattached and focusing it from code does nothing.
        let handle = match &self.focus_handle {
            Some(handle) => handle.clone().tab_stop(true),
            None => window
                .use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| {
                    cx.focus_handle().tab_stop(true)
                })
                .read(cx)
                .clone(),
        };
        let ring = match self.variant {
            // The outline is the button's own border.
            ButtonVariant::Outline => Ring::new(handle, CORNER_RADIUS).bordered(1.),
            _ => Ring::new(handle, CORNER_RADIUS),
        };
        let ring = match &self.ring_group {
            Some((group, index)) => ring.in_group(group, *index),
            None => ring,
        };
        interactive(button, self.accessible, self.on_click, ring, cx)
    }
}

/// A disabled button takes no focus and runs no handler.
impl Disableable for Button {
    fn disabled(mut self, disabled: bool) -> Self {
        self.accessible.disabled = disabled;
        self
    }
}

impl Sizable for Button {
    fn with_size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
}

#[cfg(test)]
mod tests {
    use gpui::{IntoElement, TestAppContext};

    use super::*;
    use crate::assets::HeroIconAssets;
    use crate::controls::testing::{
        Count, bounds_around_focus, click, focus_first_tab_stop, press, ring_pixels, ring_quad,
        target,
    };
    use crate::test_support::{laid_out_height, probe};

    fn counted(count: &Count) -> Button {
        let count = count.clone();
        Button::new("save", "Save").on_click(move |_, _| count.bump())
    }

    #[gpui::test]
    fn each_size_takes_its_fixed_height(cx: &mut TestAppContext) {
        let regular = laid_out_height(cx, || Button::new("b", "Save").into_any_element());
        let small = laid_out_height(cx, || Button::new("b", "Save").small().into_any_element());
        assert_eq!(regular, Button::HEIGHT);
        assert_eq!(small, Button::SMALL_HEIGHT);
    }

    #[gpui::test]
    fn an_icon_button_is_a_square_of_its_height(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            target(Button::icon(
                "close",
                Icon::hero(&HeroIconAssets::new(), "x-mark").size(16.),
                "Close",
            ))
        });
        let bounds = cx.debug_bounds("target").expect("laid out");
        assert_eq!(f32::from(bounds.size.width), Button::HEIGHT);
        assert_eq!(f32::from(bounds.size.height), Button::HEIGHT);
    }

    #[gpui::test]
    fn a_click_runs_the_handler_once(cx: &mut TestAppContext) {
        let count = Count::default();
        let (_, cx) = probe(cx, {
            let count = count.clone();
            move || target(counted(&count))
        });
        click(cx);
        assert_eq!(count.get(), 1);
    }

    #[gpui::test]
    fn enter_and_space_run_the_handler_on_the_focused_button(cx: &mut TestAppContext) {
        let count = Count::default();
        let (_, cx) = probe(cx, {
            let count = count.clone();
            move || target(counted(&count))
        });
        focus_first_tab_stop(cx);
        press(cx, "enter");
        assert_eq!(count.get(), 1);
        press(cx, "space");
        assert_eq!(count.get(), 2);
    }

    #[gpui::test]
    fn a_disabled_button_runs_nothing_and_takes_no_focus(cx: &mut TestAppContext) {
        let count = Count::default();
        let (_, cx) = probe(cx, {
            let count = count.clone();
            move || target(counted(&count).disabled(true))
        });
        click(cx);
        focus_first_tab_stop(cx);
        press(cx, "enter");
        press(cx, "space");
        assert_eq!(count.get(), 0);
        let (before, after) = ring_pixels(
            || Button::new("b", "Save").disabled(true).into_any_element(),
            1,
        );
        assert_eq!(before, after, "a disabled control takes no focus ring");
    }

    #[test]
    fn the_button_is_a_tab_stop_and_shows_the_focus_ring() {
        let (before, after) = ring_pixels(|| Button::new("b", "Save").into_any_element(), 1);
        assert!(
            after > before,
            "{before} ring pixels before Tab, {after} after"
        );
    }

    #[gpui::test]
    fn the_focus_ring_stands_off_the_button_and_follows_its_corners(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(Button::new("b", "Save")));
        let button = cx.debug_bounds("target").expect("laid out");
        assert!(ring_quad(cx).is_none(), "no ring before the focus");
        focus_first_tab_stop(cx);
        let (ring, radius) = ring_quad(cx).expect("a ring after Tab");
        let reach = px(4.);
        assert_eq!(ring.origin, button.origin - gpui::point(reach, reach));
        assert_eq!(ring.size, button.size + gpui::size(reach * 2., reach * 2.));
        assert_eq!(radius, 6. + 4., "the button's corners grown by the reach");
    }

    #[gpui::test]
    fn a_click_shows_no_ring_and_a_click_elsewhere_removes_it(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(Button::new("b", "Save")));
        click(cx);
        assert!(ring_quad(cx).is_none(), "a pointer focus shows no ring");
        focus_first_tab_stop(cx);
        assert!(ring_quad(cx).is_some());
        cx.simulate_click(gpui::point(px(1.), px(1.)), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(ring_quad(cx).is_none(), "the pointer takes the ring away");
    }

    #[gpui::test]
    fn the_ring_of_an_outline_button_stands_off_its_border(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            target(Button::new("b", "Save").variant(ButtonVariant::Outline))
        });
        let button = cx.debug_bounds("target").expect("laid out");
        focus_first_tab_stop(cx);
        let (ring, _) = ring_quad(cx).expect("a ring after Tab");
        let reach = px(4.);
        assert_eq!(ring.origin, button.origin - gpui::point(reach, reach));
        assert_eq!(ring.size, button.size + gpui::size(reach * 2., reach * 2.));
    }

    #[gpui::test]
    fn the_focus_ring_leaves_a_hugging_button_where_and_as_big_as_it_was(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || target(Button::new("b", "Save")));
        let (before, after) = bounds_around_focus(cx, &["target"]);
        assert_eq!(before, after);
    }

    #[gpui::test]
    fn a_tracked_handle_focuses_the_button_and_enter_runs_it(cx: &mut TestAppContext) {
        let count = Count::default();
        let handle = cx.update(|cx| cx.focus_handle());
        let (_, cx) = probe(cx, {
            let (count, handle) = (count.clone(), handle.clone());
            move || target(counted(&count).track_focus(&handle))
        });
        cx.update(|window, cx| window.focus(&handle, cx));
        assert!(cx.update(|window, _| handle.is_focused(window)));
        press(cx, "enter");
        assert_eq!(count.get(), 1);
        // Tab reaches the same button, so the handle is a tab stop.
        cx.update(|window, cx| window.blur(cx));
        focus_first_tab_stop(cx);
        assert!(cx.update(|window, _| handle.is_focused(window)));
    }

    #[gpui::test]
    fn a_disabled_button_leaves_its_tracked_handle_unattached(cx: &mut TestAppContext) {
        let count = Count::default();
        let handle = cx.update(|cx| cx.focus_handle());
        let (_, cx) = probe(cx, {
            let (count, handle) = (count.clone(), handle.clone());
            move || target(counted(&count).track_focus(&handle).disabled(true))
        });
        focus_first_tab_stop(cx);
        press(cx, "enter");
        assert_eq!(count.get(), 0);
        assert!(!cx.update(|window, _| handle.is_focused(window)));
    }

    #[test]
    fn an_aria_label_replaces_the_visible_text_as_the_name() {
        let uninstall = Button::new("u", "Uninstall").aria_label("Uninstall Bangs");
        assert_eq!(
            uninstall.accessible(),
            &Accessible::labelled(Role::Button, "Uninstall Bangs")
        );
    }

    #[test]
    fn a_description_keeps_the_name_and_survives_a_rename() {
        let undo = Button::new("u", "Undo")
            .aria_description("Takes the change back")
            .aria_label("Undo the change to Bangs");
        assert_eq!(
            undo.accessible(),
            &Accessible::labelled(Role::Button, "Undo the change to Bangs")
                .described("Takes the change back")
        );
    }

    #[test]
    fn a_text_button_is_named_by_its_text_and_an_icon_button_by_its_label() {
        let text = Button::new("save", "Save");
        assert_eq!(
            text.accessible(),
            &Accessible::labelled(Role::Button, "Save")
        );
        let icon = Button::icon("close", Icon::emoji("x"), "Close");
        assert_eq!(
            icon.accessible(),
            &Accessible::labelled(Role::Button, "Close")
        );
    }
}
