// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `FilterPill`: a toggle that switches one filter on or off and can
//! show how many items it matches.

use std::rc::Rc;

use gpui::{
    App, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Toggled, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::theme::{self, Palette};
use crate::traits::Disableable;

use super::interaction::{Handler, interactive};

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
fn pill_colors(palette: &Palette, tint: Option<Hsla>, active: bool) -> PillColors {
    if active {
        let colour = tint.unwrap_or(palette.accent);
        PillColors {
            border: colour.opacity(0.5),
            fill: Some(colour.opacity(0.1)),
            hover: colour.opacity(0.2),
            text: if tint.is_some() {
                palette.text_primary
            } else {
                colour
            },
        }
    } else {
        PillColors {
            border: palette.border,
            fill: None,
            hover: palette.surface_hover,
            text: palette.text_secondary,
        }
    }
}

impl FilterPill {
    pub const HEIGHT: f32 = 24.0;

    /// The colours a pill with `tint` draws in the given state, so a
    /// caller that picks tints can check them against its theme.
    pub fn colors(palette: &Palette, tint: Option<Hsla>, active: bool) -> PillColors {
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
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let active = self.active;
        let handler: Option<Handler> = self.on_change.map(|on_change| -> Handler {
            Rc::new(move |window, cx| on_change(&!active, window, cx))
        });

        let mut pill = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(Self::HEIGHT))
            .px(px(10.))
            .rounded_full()
            .border_1()
            .text_size(px(12.))
            .line_height(px(16.))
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
            let dot = if active { tint } else { tint.opacity(0.4) };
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
        interactive(pill, self.accessible, handler, cx)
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
mod tests {
    use std::cell::RefCell;

    use gpui::TestAppContext;

    use super::*;
    use crate::controls::testing::{
        Count, click, focus_first_tab_stop, laid_out_width, press, ring_pixels, target,
    };
    use crate::test_support::{laid_out_height, probe};

    fn recording(active: bool, asked: &Rc<RefCell<Vec<bool>>>) -> FilterPill {
        let asked = asked.clone();
        FilterPill::new("errors", "Errors", active)
            .on_change(move |value, _, _| asked.borrow_mut().push(*value))
    }

    /// A tint that no theme token equals.
    fn red() -> Hsla {
        Palette::light().error.opacity(0.99)
    }

    #[test]
    fn an_untinted_active_pill_keeps_the_accent_in_both_themes() {
        for palette in [Palette::light(), Palette::dark()] {
            assert_eq!(
                pill_colors(&palette, None, true),
                PillColors {
                    border: palette.accent.opacity(0.5),
                    fill: Some(palette.accent.opacity(0.1)),
                    hover: palette.accent.opacity(0.2),
                    text: palette.accent,
                }
            );
        }
    }

    #[test]
    fn an_inactive_pill_is_neutral_with_or_without_a_tint() {
        for palette in [Palette::light(), Palette::dark()] {
            let neutral = PillColors {
                border: palette.border,
                fill: None,
                hover: palette.surface_hover,
                text: palette.text_secondary,
            };
            assert_eq!(pill_colors(&palette, None, false), neutral);
            assert_eq!(pill_colors(&palette, Some(red()), false), neutral);
        }
    }

    #[test]
    fn a_tinted_active_pill_takes_its_border_fill_hover_and_text_from_the_tint() {
        let palette = Palette::light();
        assert_eq!(
            pill_colors(&palette, Some(red()), true),
            PillColors {
                border: red().opacity(0.5),
                fill: Some(red().opacity(0.1)),
                hover: red().opacity(0.2),
                text: palette.text_primary,
            }
        );
    }

    /// WCAG relative luminance of an opaque colour.
    fn luminance(colour: gpui::Rgba) -> f32 {
        let linear = |c: f32| {
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(colour.r) + 0.7152 * linear(colour.g) + 0.0722 * linear(colour.b)
    }

    /// `top` painted over the opaque `under`.
    fn over(top: Hsla, under: gpui::Rgba) -> gpui::Rgba {
        let top = gpui::Rgba::from(top);
        let mix = |t: f32, u: f32| t * top.a + u * (1.0 - top.a);
        let mut over = under;
        over.r = mix(top.r, under.r);
        over.g = mix(top.g, under.g);
        over.b = mix(top.b, under.b);
        over
    }

    fn contrast(a: gpui::Rgba, b: gpui::Rgba) -> f32 {
        let (light, dark) = (
            luminance(a).max(luminance(b)),
            luminance(a).min(luminance(b)),
        );
        (light + 0.05) / (dark + 0.05)
    }

    #[test]
    fn the_label_of_a_tinted_pill_reads_on_every_tint_fill_in_both_themes() {
        for palette in [Palette::light(), Palette::dark()] {
            let surface = gpui::Rgba::from(palette.surface);
            for tint in [
                palette.error,
                palette.warning,
                palette.accent,
                palette.text_secondary,
                palette.text_muted,
            ] {
                let colors = pill_colors(&palette, Some(tint), true);
                let fill = over(colors.fill.expect("an active pill has a fill"), surface);
                let ratio = contrast(over(colors.text, fill), fill);
                assert!(ratio >= 4.5, "{ratio} for the tint {tint:?}");
            }
        }
    }

    #[gpui::test]
    fn only_a_tinted_pill_shows_a_dot_and_toggling_keeps_its_width(cx: &mut TestAppContext) {
        let (_, plain) = probe(cx, || target(FilterPill::new("f", "Error", true)));
        assert!(plain.debug_bounds("filter-pill-dot").is_none());

        let widths: Vec<f32> = [true, false]
            .into_iter()
            .map(|active| {
                let (_, cx) = probe(cx, move || {
                    target(FilterPill::new("f", "Error", active).tint(red()).count(3))
                });
                let dot = cx.debug_bounds("filter-pill-dot").expect("a dot");
                assert_eq!(f32::from(dot.size.width), FilterPill::DOT);
                f32::from(cx.debug_bounds("target").expect("laid out").size.width)
            })
            .collect();
        assert_eq!(widths[0], widths[1]);
    }

    #[gpui::test]
    fn the_pill_takes_its_fixed_height_and_a_count_widens_it(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            FilterPill::new("f", "Errors", false).into_any_element()
        });
        assert_eq!(height, FilterPill::HEIGHT);
        let plain = laid_out_width(cx, || FilterPill::new("f", "Errors", false));
        let counted = laid_out_width(cx, || FilterPill::new("f", "Errors", false).count(12));
        assert!(counted > plain, "{counted} is not wider than {plain}");
    }

    #[gpui::test]
    fn a_click_asks_for_the_opposite_value(cx: &mut TestAppContext) {
        for shown in [false, true] {
            let asked = Rc::new(RefCell::new(Vec::new()));
            let (_, cx) = probe(cx, {
                let asked = asked.clone();
                move || target(recording(shown, &asked))
            });
            click(cx);
            assert_eq!(*asked.borrow(), [!shown]);
        }
    }

    #[gpui::test]
    fn enter_and_space_ask_for_the_opposite_value(cx: &mut TestAppContext) {
        let asked = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = probe(cx, {
            let asked = asked.clone();
            move || target(recording(false, &asked))
        });
        focus_first_tab_stop(cx);
        press(cx, "enter");
        press(cx, "space");
        assert_eq!(*asked.borrow(), [true, true]);
    }

    #[gpui::test]
    fn a_disabled_pill_asks_for_nothing_and_takes_no_focus(cx: &mut TestAppContext) {
        let count = Count::default();
        let (_, cx) = probe(cx, {
            let count = count.clone();
            move || {
                let count = count.clone();
                target(
                    FilterPill::new("f", "Errors", false)
                        .disabled(true)
                        .on_change(move |_, _, _| count.bump()),
                )
            }
        });
        click(cx);
        focus_first_tab_stop(cx);
        press(cx, "enter");
        press(cx, "space");
        assert_eq!(count.get(), 0);
        let (before, after) = ring_pixels(
            || {
                FilterPill::new("f", "Errors", false)
                    .disabled(true)
                    .into_any_element()
            },
            1,
        );
        assert_eq!(before, after, "a disabled control takes no focus ring");
    }

    #[test]
    fn the_pill_is_a_tab_stop_and_shows_the_focus_ring() {
        let (before, after) = ring_pixels(
            || FilterPill::new("f", "Errors", false).into_any_element(),
            1,
        );
        assert!(
            after > before,
            "{before} ring pixels before Tab, {after} after"
        );
    }

    #[test]
    fn the_pill_is_a_toggle_button_named_by_its_text() {
        assert_eq!(
            FilterPill::new("f", "Errors", true).accessible(),
            &Accessible::labelled(Role::Button, "Errors")
        );
    }

    #[test]
    fn the_count_is_the_value_of_the_pill() {
        let pill = FilterPill::new("f", "Errors", true).count(3);
        assert_eq!(pill.accessible().value.as_deref(), Some("3"));
    }
}
