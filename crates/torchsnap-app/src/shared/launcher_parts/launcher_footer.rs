// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The footer under the result list (`LauncherFooter.tsx`): the selected
//! entry's key hints, or one error line in their place while an action
//! has failed (ADR 0062). Both forms have the same height.

use gpui::{App, Div, ElementId, SharedString, Stateful, Window, div, prelude::*, px, svg};

use crate::shared::launcher_parts::slots::{FooterState, Hint};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::controls::ShortcutKeys;
use torchsnap_ui::overlay::tooltip::Tooltip;
use torchsnap_ui::theme::{self, Palette};

/// Hints stand on at most this many lines; the rest of a longer footer
/// is clipped.
const MAX_LINES: usize = 2;
/// Space between two lines of hints.
const LINE_GAP: f32 = 4.0;

#[derive(IntoElement)]
pub struct LauncherFooter {
    content: FooterContent,
}

enum FooterContent {
    Hints(FooterState),
    Error(SharedString),
}

impl LauncherFooter {
    /// `border-t py-2.5` around a row of key caps.
    pub const HEIGHT: f32 = 1.0 + 10.0 + ShortcutKeys::HEIGHT + 10.0;

    /// The footer's height with hints on [`MAX_LINES`] lines, which is
    /// the room a card reserves for it.
    pub const MAX_HEIGHT: f32 = 1.0
        + 10.0
        + MAX_LINES as f32 * ShortcutKeys::HEIGHT
        + (MAX_LINES - 1) as f32 * LINE_GAP
        + 10.0;

    /// The primary hint on the left, the other hints on the right. The
    /// caller leaves out a footer whose state is empty.
    pub fn hints(state: FooterState) -> Self {
        Self {
            content: FooterContent::Hints(state),
        }
    }

    /// One red line, cut to the footer's width.
    pub fn error(message: impl Into<SharedString>) -> Self {
        Self {
            content: FooterContent::Error(message.into()),
        }
    }
}

impl RenderOnce for LauncherFooter {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        match self.content {
            FooterContent::Hints(state) => hints_footer(state, &palette).into_any_element(),
            FooterContent::Error(message) => error_footer(message, &palette).into_any_element(),
        }
    }
}

/// `border-t px-5 py-2.5`: primary hint left, the other hints right.
///
/// When the hints are wider than the footer, the right group moves onto
/// a second line, and a group wider than the footer wraps hint by hint.
/// The footer grows by that line, as the Tauri footer does.
fn hints_footer(state: FooterState, palette: &Palette) -> Stateful<Div> {
    hints_accessible(&state)
        .apply(div().id("launcher-footer"))
        .debug_selector(|| "launcher-footer".into())
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(16.))
        .gap_y(px(LINE_GAP))
        .border_t(px(1.))
        .border_color(palette.border)
        .px(px(20.))
        .py(px(10.))
        .max_h(px(LauncherFooter::MAX_HEIGHT))
        .overflow_hidden()
        .children(
            state
                .primary
                .map(|primary| hint("footer-hint-primary".into(), primary, palette)),
        )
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
                    state
                        .hints
                        .into_iter()
                        .enumerate()
                        .map(|(index, item)| hint(("footer-hint", index).into(), item, palette)),
                ),
        )
}

/// The name tests find a hint by: the id, with the index of a secondary
/// hint joined by a dash (`footer-hint-2`).
fn id_selector(id: &ElementId) -> String {
    match id {
        ElementId::Name(name) => name.to_string(),
        ElementId::NamedInteger(name, index) => format!("{name}-{index}"),
        other => other.to_string(),
    }
}

/// `inline-flex items-center gap-1.5 text-xs text-text-muted`.
fn hint(id: ElementId, hint: Hint, palette: &Palette) -> impl IntoElement {
    let selector = id_selector(&id);
    hint_accessible(&hint)
        .apply(div().id(id))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(palette.text_muted)
        .max_w_full()
        .debug_selector(|| selector)
        .child(
            div()
                .flex_none()
                .child(ShortcutKeys::new(hint.combo.caps())),
        )
        // A label wider than the whole footer is the one case that is cut.
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(SharedString::from(hint.label)),
        )
}

/// The key caps and the label are drawn text no reader sees, so the
/// group spells out both: "Return, Open".
fn hint_accessible(hint: &Hint) -> Accessible {
    Accessible::labelled(
        Role::Group,
        format!("{}, {}", hint.combo.spoken(), hint.label),
    )
}

/// The whole footer as a status, so the hints of a newly selected entry
/// are announced when the selection moves.
fn hints_accessible(state: &FooterState) -> Accessible {
    let label = state
        .primary
        .iter()
        .chain(&state.hints)
        .map(|hint| hint_accessible(hint).label.unwrap_or_default())
        .collect::<Vec<_>>()
        .join(". ");
    Accessible::labelled(Role::Status, label)
}

/// The line is cut to one row, so the label carries the whole message
/// for assistive technology.
fn error_accessible(message: &SharedString) -> Accessible {
    Accessible::labelled(Role::Alert, message.clone())
}

/// `border-t px-5 py-2.5 text-xs text-red-500`, `leading-5` so the line
/// is as high as the key caps.
fn error_footer(message: SharedString, palette: &Palette) -> Div {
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
        .text_color(palette.error)
        .child(
            svg()
                .path("heroicons/exclamation-triangle.svg")
                .size(px(16.))
                .flex_none()
                .text_color(palette.error),
        )
        // The line is cut to one row, so the tooltip carries the whole
        // message.
        .child(
            error_accessible(&message)
                .apply(div().id("footer-error"))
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
    use crate::ports::launcher::{Action, ActionSlot};
    use torchsnap_ui::test_support::laid_out_height;

    #[gpui::test]
    fn the_hints_footer_has_its_fixed_height(cx: &mut TestAppContext) {
        let state = FooterState::for_entry(
            &[
                Action::labeled(ActionSlot::Primary, "Open"),
                Action::unlabeled(ActionSlot::Reveal),
            ],
            "Safari",
        );
        let height = laid_out_height(cx, move || {
            LauncherFooter::hints(state.clone()).into_any_element()
        });
        assert_eq!(height, LauncherFooter::HEIGHT);
    }

    /// Hints that together are wider than the footer: the label of a
    /// hint must not run into the key caps of the next one.
    #[gpui::test]
    fn hints_wider_than_the_footer_do_not_overlap(cx: &mut TestAppContext) {
        let state = FooterState {
            primary: Some(hint_of(ActionSlot::Primary, "Safari")),
            hints: vec![
                hint_of(ActionSlot::Copy, "Copy"),
                hint_of(ActionSlot::Reveal, "Reveal in Finder"),
                hint_of(ActionSlot::Delete, "Delete"),
                hint_of(ActionSlot::OpenSettings, "Open settings"),
            ],
        };
        let (_, cx) = torchsnap_ui::test_support::probe(cx, move || {
            div()
                .w(px(420.))
                .child(LauncherFooter::hints(state.clone()))
                .into_any_element()
        });
        let footer = cx
            .debug_bounds("launcher-footer")
            .expect("the footer is drawn");
        let mut hints = vec![
            cx.debug_bounds("footer-hint-primary")
                .expect("primary hint"),
        ];
        for selector in [
            "footer-hint-0",
            "footer-hint-1",
            "footer-hint-2",
            "footer-hint-3",
        ] {
            hints.push(cx.debug_bounds(selector).expect("a secondary hint"));
        }
        for (index, hint) in hints.iter().enumerate() {
            for other in &hints[index + 1..] {
                assert!(!hint.intersects(other), "{hint:?} runs into {other:?}");
            }
            assert!(hint.right() <= footer.right(), "{hint:?} leaves {footer:?}");
        }
    }

    /// The Tauri footer keeps every label whole and grows by a line when
    /// the hints do not fit.
    #[gpui::test]
    fn hints_wider_than_the_footer_grow_it_by_a_line(cx: &mut TestAppContext) {
        let state = FooterState {
            primary: Some(hint_of(ActionSlot::Primary, "Safari")),
            hints: vec![
                hint_of(ActionSlot::Copy, "Copy"),
                hint_of(ActionSlot::Reveal, "Reveal in Finder"),
                hint_of(ActionSlot::OpenSettings, "Open settings"),
            ],
        };
        let (footer, _) = torchsnap_ui::test_support::probe(cx, move || {
            div()
                .w(px(420.))
                .child(LauncherFooter::hints(state.clone()))
                .into_any_element()
        });
        let height = f32::from(footer.size.height);
        assert!(
            height > LauncherFooter::HEIGHT && height <= LauncherFooter::MAX_HEIGHT,
            "{height} is not between one and two lines"
        );
    }

    #[gpui::test]
    fn a_label_of_any_length_stays_within_the_tallest_footer(cx: &mut TestAppContext) {
        let long = "Open the selected document in the editor that was used last".repeat(3);
        let state = FooterState {
            primary: Some(hint_of(ActionSlot::Primary, &long)),
            hints: vec![hint_of(ActionSlot::Copy, &long)],
        };
        let height = laid_out_height(cx, move || {
            div()
                .w(px(420.))
                .child(LauncherFooter::hints(state.clone()))
                .into_any_element()
        });
        assert!(height <= LauncherFooter::MAX_HEIGHT, "{height}");
    }

    #[gpui::test]
    fn a_footer_without_primary_hint_has_the_same_height(cx: &mut TestAppContext) {
        let state = FooterState::for_entry(&[Action::unlabeled(ActionSlot::Copy)], "Safari");
        let height = laid_out_height(cx, move || {
            LauncherFooter::hints(state.clone()).into_any_element()
        });
        assert_eq!(height, LauncherFooter::HEIGHT);
    }

    #[gpui::test]
    fn the_error_line_shows_its_full_text_as_a_tooltip_on_hover(cx: &mut TestAppContext) {
        let (bounds, cx) = torchsnap_ui::test_support::probe(cx, || {
            LauncherFooter::error("Safari failed: no such file or directory").into_any_element()
        });
        assert!(cx.debug_bounds("tooltip").is_none());

        cx.simulate_mouse_move(bounds.center(), None, gpui::Modifiers::none());
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
        assert!(cx.debug_bounds("tooltip").is_some(), "no tooltip on hover");
    }

    fn hint_of(slot: ActionSlot, label: &str) -> Hint {
        Hint {
            combo: crate::shared::launcher_parts::slots::slot_key(slot),
            label: label.to_owned(),
        }
    }

    #[test]
    fn a_hint_is_a_group_that_names_its_key_and_its_action() {
        assert_eq!(
            hint_accessible(&hint_of(ActionSlot::Primary, "Open")),
            Accessible::labelled(Role::Group, "Return, Open")
        );
        assert_eq!(
            hint_accessible(&hint_of(ActionSlot::Copy, "Copy")),
            Accessible::labelled(Role::Group, "Command C, Copy")
        );
    }

    #[test]
    fn the_hints_footer_is_a_status_that_lists_every_hint() {
        let state = FooterState {
            primary: Some(hint_of(ActionSlot::Primary, "Open")),
            hints: vec![hint_of(ActionSlot::Copy, "Copy")],
        };
        assert_eq!(
            hints_accessible(&state),
            Accessible::labelled(Role::Status, "Return, Open. Command C, Copy")
        );
    }

    #[test]
    fn the_error_line_is_an_alert_that_carries_the_whole_message() {
        let message: SharedString = "Safari failed: no such file or directory".into();
        assert_eq!(
            error_accessible(&message),
            Accessible::labelled(Role::Alert, message)
        );
    }

    #[gpui::test]
    fn the_error_footer_has_the_same_height(cx: &mut TestAppContext) {
        let height = laid_out_height(cx, || {
            LauncherFooter::error("Safari failed: no such file").into_any_element()
        });
        assert_eq!(height, LauncherFooter::HEIGHT);
    }
}
