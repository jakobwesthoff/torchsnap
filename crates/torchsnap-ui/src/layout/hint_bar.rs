// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `HintBar`: a strip of key hints, each a combination of key caps
//! and the action it runs, or one error line in their place. Both forms
//! have the same height.

use gpui::{
    App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    Stateful, StatefulInteractiveElement, Styled, Window, div, px, svg,
};

use crate::a11y::{Accessible, Role};
use crate::controls::ShortcutKeys;
use crate::keys::Combo;
use crate::overlay::tooltip::Tooltip;
use crate::theme::{self, Palette};

/// Hints stand on at most this many lines; the rest of a longer bar is
/// clipped.
const MAX_LINES: usize = 2;
/// Space between two lines of hints.
const LINE_GAP: f32 = 4.0;

/// One hint: the keys that run an action and the action's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintItem {
    pub combo: Combo,
    /// A second key that runs the action's counterpart, drawn after the
    /// first: "⌃D ⌃U Scroll".
    pub also: Option<Combo>,
    pub label: SharedString,
}

impl HintItem {
    pub fn new(combo: Combo, label: impl Into<SharedString>) -> Self {
        Self {
            combo,
            also: None,
            label: label.into(),
        }
    }

    #[must_use]
    pub fn also(mut self, combo: Combo) -> Self {
        self.also = Some(combo);
        self
    }

    /// The keys and the label are drawn text no reader sees, so the group
    /// spells out both: "Return, Open".
    fn accessible(&self) -> Accessible {
        let keys = match &self.also {
            Some(also) => format!("{}, {}", self.combo.spoken(), also.spoken()),
            None => self.combo.spoken(),
        };
        Accessible::labelled(Role::Group, format!("{keys}, {}", self.label))
    }
}

#[derive(IntoElement)]
pub struct HintBar {
    id: SharedString,
    content: Content,
}

enum Content {
    Hints {
        primary: Option<HintItem>,
        others: Vec<HintItem>,
    },
    Line(LineLevel, SharedString),
}

/// How much a line in place of the hints asks for attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineLevel {
    /// Something did not work; the whole line is red.
    Error,
    /// The user has to do something again; the icon is amber and the text
    /// reads like the rest of the window.
    Warning,
}

impl HintBar {
    /// A border, 10 pt of padding and one row of key caps.
    pub const HEIGHT: f32 = 1.0 + 10.0 + ShortcutKeys::HEIGHT + 10.0;

    /// The bar's height with hints on [`MAX_LINES`] lines, which is the
    /// room a window reserves for it.
    pub const MAX_HEIGHT: f32 = 1.0
        + 10.0
        + MAX_LINES as f32 * ShortcutKeys::HEIGHT
        + (MAX_LINES - 1) as f32 * LINE_GAP
        + 10.0;

    /// The primary hint on the left, the other hints on the right. `id`
    /// names the bar (and the selector tests find it by) and prefixes the
    /// ids of its hints, so it must be unique in the window. The caller
    /// leaves out a bar with no hint at all.
    pub fn new(
        id: impl Into<SharedString>,
        primary: Option<HintItem>,
        others: Vec<HintItem>,
    ) -> Self {
        Self {
            id: id.into(),
            content: Content::Hints { primary, others },
        }
    }

    /// One red line, cut to the bar's width, with the whole message as a
    /// tooltip.
    pub fn error(id: impl Into<SharedString>, message: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            content: Content::Line(LineLevel::Error, message.into()),
        }
    }

    /// One line with an amber warning icon, cut to the bar's width, with
    /// the whole message as a tooltip.
    pub fn warning(id: impl Into<SharedString>, message: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            content: Content::Line(LineLevel::Warning, message.into()),
        }
    }
}

impl RenderOnce for HintBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        match self.content {
            Content::Hints { primary, others } => {
                hints_bar(&self.id, primary, others, &palette).into_any_element()
            }
            Content::Line(level, message) => {
                line_bar(&self.id, level, message, &palette).into_any_element()
            }
        }
    }
}

/// Primary hint left, the other hints right.
///
/// When the hints are wider than the bar, the right group moves onto a
/// second line, and a group wider than the bar wraps hint by hint. The bar
/// grows by that line.
fn hints_bar(
    id: &SharedString,
    primary: Option<HintItem>,
    others: Vec<HintItem>,
    palette: &Palette,
) -> Stateful<Div> {
    let selector = id.to_string();
    hints_accessible(primary.iter().chain(&others))
        .apply(div().id(ElementId::from(id.clone())))
        .debug_selector(move || selector)
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(16.))
        .gap_y(px(LINE_GAP))
        .border_t(px(1.))
        .border_color(palette.border)
        .px(px(20.))
        .py(px(10.))
        .max_h(px(HintBar::MAX_HEIGHT))
        .overflow_hidden()
        .children(primary.map(|item| hint(format!("{id}-primary").into(), item, palette)))
        // `ml_auto` keeps the group on the right, also when it stands on a
        // line of its own or there is no primary hint.
        .child(
            div()
                .ml_auto()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap_x(px(16.))
                .gap_y(px(LINE_GAP))
                .children(
                    others
                        .into_iter()
                        .enumerate()
                        .map(|(index, item)| hint(format!("{id}-{index}").into(), item, palette)),
                ),
        )
}

fn hint(id: SharedString, item: HintItem, palette: &Palette) -> impl IntoElement {
    let selector = id.to_string();
    item.accessible()
        .apply(div().id(ElementId::from(id)))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(palette.text_muted)
        .max_w_full()
        .debug_selector(move || selector)
        .child(
            div()
                .flex_none()
                .child(ShortcutKeys::new(item.combo.caps())),
        )
        .children(
            item.also
                .map(|also| div().flex_none().child(ShortcutKeys::new(also.caps()))),
        )
        // A label wider than the whole bar is the one case that is cut.
        .child(div().min_w_0().truncate().child(item.label))
}

/// The whole bar as a status, so the hints of a newly selected entry are
/// announced when the selection moves.
fn hints_accessible<'a>(items: impl Iterator<Item = &'a HintItem>) -> Accessible {
    let label = items
        .map(|item| item.accessible().label.unwrap_or_default())
        .collect::<Vec<_>>()
        .join(". ");
    Accessible::labelled(Role::Status, label)
}

/// The line is cut to one row, so the label carries the whole message for
/// assistive technology. An error interrupts as an alert; a warning waits
/// its turn as a status.
fn line_accessible(level: LineLevel, message: &SharedString) -> Accessible {
    let role = match level {
        LineLevel::Error => Role::Alert,
        LineLevel::Warning => Role::Status,
    };
    Accessible::labelled(role, message.clone())
}

/// The colours of the icon and the text of a line.
fn line_colours(level: LineLevel, palette: &Palette) -> (gpui::Hsla, gpui::Hsla) {
    match level {
        LineLevel::Error => (palette.error, palette.error),
        LineLevel::Warning => (palette.warning, palette.text_primary),
    }
}

/// A border and padding around one 20 pt line, as high as the key caps.
fn line_bar(id: &SharedString, level: LineLevel, message: SharedString, palette: &Palette) -> Div {
    let (icon, text) = line_colours(level, palette);
    let part = match level {
        LineLevel::Error => "error",
        LineLevel::Warning => "warning",
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .border_t(px(1.))
        .border_color(palette.border)
        .px(px(20.))
        .py(px(10.))
        .text_size(px(12.))
        .line_height(px(20.))
        .text_color(text)
        .child(
            svg()
                .path("heroicons/exclamation-triangle.svg")
                .size(px(16.))
                .flex_none()
                .text_color(icon),
        )
        // The line is cut to one row, so the tooltip carries the whole
        // message.
        .child(
            line_accessible(level, &message)
                .apply(div().id(ElementId::from(SharedString::from(format!("{id}-{part}")))))
                .flex_1()
                .min_w_0()
                .truncate()
                .tooltip(Tooltip::text(message.clone()))
                .child(message),
        )
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::keys::Modifiers;
    use crate::test_support::{laid_out_height, probe};

    fn item(modifiers: Modifiers, key: &str, label: &str) -> HintItem {
        HintItem::new(Combo::new(modifiers, key), label.to_owned())
    }

    fn open() -> HintItem {
        item(Modifiers::NONE, "Enter", "Open")
    }

    fn many() -> (HintItem, Vec<HintItem>) {
        (
            item(Modifiers::NONE, "Enter", "Safari"),
            vec![
                item(Modifiers::COMMAND, "C", "Copy"),
                item(Modifiers::COMMAND, "R", "Reveal in Finder"),
                item(Modifiers::COMMAND, "Backspace", "Delete"),
                item(Modifiers::COMMAND, "Comma", "Open settings"),
            ],
        )
    }

    fn bar_in_420(primary: HintItem, others: Vec<HintItem>) -> impl Fn() -> gpui::AnyElement {
        move || {
            div()
                .w(px(420.))
                .child(HintBar::new("bar", Some(primary.clone()), others.clone()))
                .into_any_element()
        }
    }

    #[gpui::test]
    fn the_hints_bar_has_its_fixed_height(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            HintBar::new(
                "bar",
                Some(open()),
                vec![item(Modifiers::COMMAND, "R", "Reveal")],
            )
            .into_any_element()
        });
        assert_eq!(height, HintBar::HEIGHT);
    }

    /// Hints that together are wider than the bar: the label of a hint
    /// must not run into the key caps of the next one.
    #[gpui::test]
    fn hints_wider_than_the_bar_do_not_overlap(cx: &mut TestAppContext) {
        let (primary, others) = many();
        let (_, cx) = probe(cx, bar_in_420(primary, others));
        let bar = cx.debug_bounds("bar").expect("the bar is drawn");
        let mut hints = vec![cx.debug_bounds("bar-primary").expect("primary hint")];
        for selector in ["bar-0", "bar-1", "bar-2", "bar-3"] {
            hints.push(cx.debug_bounds(selector).expect("a secondary hint"));
        }
        for (index, hint) in hints.iter().enumerate() {
            for other in &hints[index + 1..] {
                assert!(!hint.intersects(other), "{hint:?} runs into {other:?}");
            }
            assert!(hint.right() <= bar.right(), "{hint:?} leaves {bar:?}");
        }
    }

    /// Every label stays whole and the bar grows by a line when the hints
    /// do not fit.
    #[gpui::test]
    fn hints_wider_than_the_bar_grow_it_by_a_line(cx: &mut TestAppContext) {
        let (primary, mut others) = many();
        others.pop();
        let (bar, _) = probe(cx, bar_in_420(primary, others));
        let height = f32::from(bar.size.height);
        assert!(
            height > HintBar::HEIGHT && height <= HintBar::MAX_HEIGHT,
            "{height} is not between one and two lines"
        );
    }

    #[gpui::test]
    fn a_label_of_any_length_stays_within_the_tallest_bar(cx: &mut TestAppContext) {
        let long = "Open the selected document in the editor that was used last".repeat(3);
        let height = laid_out_height(
            cx,
            bar_in_420(
                item(Modifiers::NONE, "Enter", &long),
                vec![item(Modifiers::COMMAND, "C", &long)],
            ),
        );
        assert!(height <= HintBar::MAX_HEIGHT, "{height}");
    }

    #[gpui::test]
    fn a_bar_without_primary_hint_has_the_same_height(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            HintBar::new("bar", None, vec![item(Modifiers::COMMAND, "C", "Copy")])
                .into_any_element()
        });
        assert_eq!(height, HintBar::HEIGHT);
    }

    #[gpui::test]
    fn the_error_line_shows_its_full_text_as_a_tooltip_on_hover(cx: &mut TestAppContext) {
        let (bounds, cx) = probe(cx, || {
            HintBar::error("bar", "Safari failed: no such file or directory").into_any_element()
        });
        assert!(cx.debug_bounds("tooltip").is_none());

        cx.simulate_mouse_move(bounds.center(), None, gpui::Modifiers::none());
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
        assert!(cx.debug_bounds("tooltip").is_some(), "no tooltip on hover");
    }

    #[test]
    fn a_hint_is_a_group_that_names_its_key_and_its_action() {
        assert_eq!(
            open().accessible(),
            Accessible::labelled(Role::Group, "Return, Open")
        );
        assert_eq!(
            item(Modifiers::COMMAND, "C", "Copy").accessible(),
            Accessible::labelled(Role::Group, "Command C, Copy")
        );
    }

    #[test]
    fn the_hints_bar_is_a_status_that_lists_every_hint() {
        let items = [open(), item(Modifiers::COMMAND, "C", "Copy")];
        assert_eq!(
            hints_accessible(items.iter()),
            Accessible::labelled(Role::Status, "Return, Open. Command C, Copy")
        );
    }

    #[test]
    fn the_error_line_is_an_alert_that_carries_the_whole_message() {
        let message: SharedString = "Safari failed: no such file or directory".into();
        assert_eq!(
            line_accessible(LineLevel::Error, &message),
            Accessible::labelled(Role::Alert, message)
        );
    }

    #[test]
    fn the_warning_line_is_a_status_that_carries_the_whole_message() {
        let message: SharedString = "Changed, press again".into();
        assert_eq!(
            line_accessible(LineLevel::Warning, &message),
            Accessible::labelled(Role::Status, message)
        );
    }

    #[test]
    fn a_warning_has_the_warning_icon_and_text_in_the_body_colour() {
        let palette = crate::theme::Colors::light();
        assert_eq!(
            line_colours(LineLevel::Warning, &palette),
            (palette.warning, palette.text_primary)
        );
        assert_eq!(
            line_colours(LineLevel::Error, &palette),
            (palette.error, palette.error)
        );
    }

    #[gpui::test]
    fn the_warning_bar_has_the_same_height(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            HintBar::warning("bar", "Changed, press again").into_any_element()
        });
        assert_eq!(height, HintBar::HEIGHT);
    }

    #[gpui::test]
    fn the_error_bar_has_the_same_height(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            HintBar::error("bar", "Safari failed: no such file").into_any_element()
        });
        assert_eq!(height, HintBar::HEIGHT);
    }

    #[gpui::test]
    fn two_bars_name_their_hints_by_their_own_ids(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            div()
                .w(px(420.))
                .child(HintBar::new("first", Some(open()), vec![]))
                .child(HintBar::new("second", Some(open()), vec![]))
                .into_any_element()
        });
        assert!(cx.debug_bounds("first-primary").is_some());
        assert!(cx.debug_bounds("second-primary").is_some());
    }
}
