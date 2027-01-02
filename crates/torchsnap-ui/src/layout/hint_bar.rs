// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `HintBar`: a strip of key hints, each a combination of key caps
//! and the action it runs, or one error line in their place. Both forms
//! have the same height.
//!
//! The hints of [`HintBar::new`] stand on one line. The ones that do not
//! fit are left out, and a "… N more" hint opens a list of them. Which hints
//! fit follows from this frame's width, so a canvas decides it in its
//! prepaint, where the bar's width is known, and lays the line out there.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;

use crate::flex::h_flex;
use crate::scroll::ScrollView;
use crate::scroll::scrollbar::ScrollbarVisibility;
use crate::text::label::ScaleStyled;
use gpui::{
    Action, AnyElement, App, AvailableSpace, Bounds, Div, ElementId, InteractiveElement,
    IntoElement, OperatingSystem, ParentElement, RenderOnce, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, canvas, div, point, px, size, svg,
};
use torchsnap_ui_kit::tokens::TextSize;

use crate::a11y::{Accessible, Role};
use crate::controls::ShortcutKeys;
use crate::keys::{Combo, key_system};
use crate::overlay::popover::Popover;
use crate::overlay::tooltip::Tooltip;
use crate::theme::{self, Colors, Metrics};

/// The lines of hints a flowing bar holds.
const MAX_LINES: usize = 2;
/// Space between two lines of hints.
const LINE_GAP: f32 = 4.0;

/// The GPUI action a click on a hint runs: the one its keys are bound to,
/// so the click does what the key does.
pub struct HintAction(Box<dyn Action>);

impl HintAction {
    pub fn new(action: impl Action) -> Self {
        Self(Box::new(action))
    }

    /// Dispatches the action on the focused element, as a key bound to it
    /// would.
    pub fn dispatch(&self, window: &mut Window, cx: &mut App) {
        window.dispatch_action(self.0.boxed_clone(), cx);
    }
}

impl Clone for HintAction {
    fn clone(&self) -> Self {
        Self(self.0.boxed_clone())
    }
}

impl PartialEq for HintAction {
    fn eq(&self, other: &Self) -> bool {
        self.0.partial_eq(other.0.as_ref())
    }
}

impl Eq for HintAction {}

impl std::fmt::Debug for HintAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("HintAction").field(&self.0.name()).finish()
    }
}

/// One hint: the keys that run an action and the action's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintItem {
    /// The key combinations that run the action, drawn one after the
    /// other: "⌃D ⌃U Scroll".
    pub combos: Vec<Combo>,
    pub label: SharedString,
    /// What a click on the hint runs. A hint without one is only shown.
    pub action: Option<HintAction>,
    /// What names the hint's element and debug selector below the bar's
    /// id, in place of its position, so a hint keeps its name while others
    /// come and go.
    slot: Option<usize>,
}

impl HintItem {
    pub fn new(combo: Combo, label: impl Into<SharedString>) -> Self {
        Self::keys(vec![combo], label)
    }

    /// A hint with several key combinations.
    pub fn keys(combos: Vec<Combo>, label: impl Into<SharedString>) -> Self {
        Self {
            combos,
            label: label.into(),
            action: None,
            slot: None,
        }
    }

    /// Makes the hint clickable where the bar lists it as hidden.
    #[must_use]
    pub fn runs(mut self, action: HintAction) -> Self {
        self.action = Some(action);
        self
    }

    /// A second key that runs the action's counterpart, drawn after the
    /// first.
    #[must_use]
    pub fn also(mut self, combo: Combo) -> Self {
        self.combos.push(combo);
        self
    }

    /// Names the hint's element `<bar id>-<slot>`.
    #[must_use]
    pub fn slot(mut self, slot: usize) -> Self {
        self.slot = Some(slot);
        self
    }

    /// The keys and the label are drawn text no reader sees, so the group
    /// spells out both in the words of `os`: "Return, Open".
    pub fn accessible(&self, os: OperatingSystem) -> Accessible {
        Accessible::labelled(Role::Group, self.spoken(os))
    }

    fn spoken(&self, os: OperatingSystem) -> String {
        let keys: Vec<String> = self.combos.iter().map(|combo| combo.spoken(os)).collect();
        format!("{}, {}", keys.join(" and "), self.label)
    }
}

/// The whole bar as a status, so the hints of a newly selected entry are
/// announced when the selection moves.
pub fn hints_accessible<'a>(
    items: impl IntoIterator<Item = &'a HintItem>,
    os: OperatingSystem,
) -> Accessible {
    let label = items
        .into_iter()
        .map(|item| item.accessible(os).label.unwrap_or_default())
        .collect::<Vec<_>>()
        .join(". ");
    Accessible::labelled(Role::Status, label)
}

#[derive(IntoElement)]
pub struct HintBar {
    id: SharedString,
    content: Content,
    scrollbars: ScrollbarVisibility,
}

enum Content {
    Hints {
        primary: Option<HintItem>,
        others: Vec<HintItem>,
    },
    Flow(Vec<HintItem>),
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

    /// The height of a flowing bar: a border, 8 pt of padding and
    /// [`MAX_LINES`] lines of key caps.
    pub const FLOW_HEIGHT: f32 = 1.0
        + 8.0
        + MAX_LINES as f32 * ShortcutKeys::HEIGHT
        + (MAX_LINES - 1) as f32 * LINE_GAP
        + 8.0;

    /// The primary hint on the left, the other hints on the right, on one
    /// line. A hint that does not fit is left out and listed under "… N
    /// more". `id` names the bar (and the selector tests find it by) and
    /// prefixes the ids of its hints, so it must be unique in the window.
    /// The caller leaves out a bar with no hint at all.
    pub fn new(
        id: impl Into<SharedString>,
        primary: Option<HintItem>,
        others: Vec<HintItem>,
    ) -> Self {
        Self {
            id: id.into(),
            content: Content::Hints { primary, others },
            scrollbars: ScrollbarVisibility::default(),
        }
    }

    /// When the list under "… N more" shows its scrollbar.
    #[must_use]
    pub fn scrollbars(mut self, visibility: ScrollbarVisibility) -> Self {
        self.scrollbars = visibility;
        self
    }

    /// The hints in one flow from the left, which wraps onto a second line
    /// when the bar is narrow. The bar is [`HintBar::FLOW_HEIGHT`] high
    /// whatever the hints, so what sits above it does not move when hints
    /// come and go.
    pub fn flow(id: impl Into<SharedString>, items: Vec<HintItem>) -> Self {
        Self {
            id: id.into(),
            content: Content::Flow(items),
            scrollbars: ScrollbarVisibility::default(),
        }
    }

    /// One red line, cut to the bar's width, with the whole message as a
    /// tooltip.
    pub fn error(id: impl Into<SharedString>, message: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            content: Content::Line(LineLevel::Error, message.into()),
            scrollbars: ScrollbarVisibility::default(),
        }
    }

    /// One line with an amber warning icon, cut to the bar's width, with
    /// the whole message as a tooltip.
    pub fn warning(id: impl Into<SharedString>, message: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            content: Content::Line(LineLevel::Warning, message.into()),
            scrollbars: ScrollbarVisibility::default(),
        }
    }
}

impl RenderOnce for HintBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let metrics = theme::metrics(cx);
        let os = key_system(cx);
        match self.content {
            Content::Hints { primary, others } => hints_bar(
                &self.id,
                primary,
                others,
                self.scrollbars,
                os,
                &palette,
                &metrics,
            )
            .into_any_element(),
            Content::Flow(items) => {
                flow_bar(&self.id, items, os, &palette, &metrics).into_any_element()
            }
            Content::Line(level, message) => {
                line_bar(&self.id, level, message, &palette, &metrics).into_any_element()
            }
        }
    }
}

/// Primary hint left, the other hints right, on one line of the bar's
/// width.
///
/// The canvas decides in its prepaint, where this frame's width is known,
/// which hints fit: it lays out the line for each count of other hints, the
/// most first, on copies without ids, and keeps the first that is no wider
/// than the bar. The line it then builds for real is laid out in place and
/// painted. A resize or a change of the hints is right in the same frame.
fn hints_bar(
    id: &SharedString,
    primary: Option<HintItem>,
    mut others: Vec<HintItem>,
    scrollbars: ScrollbarVisibility,
    os: OperatingSystem,
    palette: &Colors,
    metrics: &Metrics,
) -> Stateful<Div> {
    let selector = id.to_string();
    let (bar_id, palette, metrics) = (id.clone(), *palette, *metrics);
    hints_accessible(primary.iter().chain(&others), os)
        .apply(div().id(ElementId::from(id.clone())))
        .debug_selector(move || selector)
        .border_t(px(1.))
        .border_color(palette.border)
        .px(px(20.))
        .py(px(10.))
        .child(
            canvas(
                move |bounds, window, cx| {
                    let total = others.len();
                    let shown = most_that_fit(total, |shown| {
                        let mut probe = line(
                            primary.as_ref().map(|item| {
                                hint_body(Face::of(item, os), &palette, &metrics, Label::Cut)
                                    .into_any_element()
                            }),
                            others[..shown]
                                .iter()
                                .map(|item| {
                                    hint_body(Face::of(item, os), &palette, &metrics, Label::Cut)
                                        .into_any_element()
                                })
                                .collect(),
                            (shown < total).then(|| {
                                hint_body(more_item(total - shown), &palette, &metrics, Label::Cut)
                                    .into_any_element()
                            }),
                        )
                        .into_any_element();
                        let natural = probe.layout_as_root(
                            size(
                                AvailableSpace::MaxContent,
                                AvailableSpace::Definite(bounds.size.height),
                            ),
                            window,
                            cx,
                        );
                        natural.width <= bounds.size.width
                    });
                    let hidden = others.split_off(shown);
                    let more = (!hidden.is_empty())
                        .then(|| more_hint(&bar_id, hidden, scrollbars, os, window, cx));
                    let mut drawn = line(
                        primary.map(|item| {
                            hint(
                                format!("{bar_id}-primary").into(),
                                item,
                                os,
                                &palette,
                                &metrics,
                                Label::Cut,
                            )
                            .into_any_element()
                        }),
                        others
                            .into_iter()
                            .enumerate()
                            .map(|(index, item)| {
                                hint(
                                    format!("{bar_id}-{index}").into(),
                                    item,
                                    os,
                                    &palette,
                                    &metrics,
                                    Label::Cut,
                                )
                                .into_any_element()
                            })
                            .collect(),
                        more,
                    )
                    .into_any_element();
                    drawn.prepaint_as_root(
                        bounds.origin,
                        size(
                            AvailableSpace::Definite(bounds.size.width),
                            AvailableSpace::Definite(bounds.size.height),
                        ),
                        window,
                        cx,
                    );
                    drawn
                },
                |_, mut drawn, window, cx| drawn.paint(window, cx),
            )
            .w_full()
            .h(px(ShortcutKeys::HEIGHT)),
        )
}

/// The most hints of `count` that fit, found by asking `fits` from all of
/// them downwards: the most that still leaves room for the primary hint and
/// the "more" hint, or none.
fn most_that_fit(count: usize, mut fits: impl FnMut(usize) -> bool) -> usize {
    (0..=count).rev().find(|&shown| fits(shown)).unwrap_or(0)
}

/// The line: the primary hint on the left, the group of the other hints and
/// the "more" hint on the right. The primary hint is the one that is cut
/// when the bar is too narrow even for it.
fn line(primary: Option<AnyElement>, others: Vec<AnyElement>, more: Option<AnyElement>) -> Div {
    let group = others.into_iter().chain(more).collect::<Vec<_>>();
    h_flex()
        .w_full()
        .items_center()
        .gap_x(px(16.))
        .children(primary.map(|primary| h_flex().min_w_0().child(primary)))
        // `ml_auto` keeps the group on the right, also when there is no
        // primary hint.
        .when(!group.is_empty(), |line| {
            line.child(
                h_flex()
                    .flex_none()
                    .ml_auto()
                    .items_center()
                    .gap_x(px(16.))
                    .children(group),
            )
        })
}

/// "… N more", the hint that stands for the hints left out.
fn more_item(hidden: usize) -> Face {
    Face {
        caps: vec![vec!["…".to_owned()]],
        label: format!("{hidden} more").into(),
    }
}

/// What a reader hears for the "more" hint.
fn more_label(hidden: usize) -> String {
    match hidden {
        1 => "1 more hint".to_owned(),
        count => format!("{count} more hints"),
    }
}

/// The "more" hint with the list of the hidden hints under it. The list
/// opens when the pointer comes onto the hint or the hint is clicked, and
/// closes when the pointer leaves hint and list, on a click outside and
/// on a click on one of its rows. Whether it is open lives in keyed state
/// that exists only while the hint is drawn.
///
/// The list may reach beyond the card the bar stands in, as far as the
/// window's edges (ADR 11). With the window as its area, it ends at the
/// hint when the hint stands in the window's right half.
fn more_hint(
    id: &SharedString,
    hidden: Vec<HintItem>,
    scrollbars: ScrollbarVisibility,
    os: OperatingSystem,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (palette, metrics) = (theme::palette(cx), theme::metrics(cx));
    let count = hidden.len();
    let part = |name: &str| ElementId::from(SharedString::from(format!("{id}-more-{name}")));
    let open_state = window.use_keyed_state(part("open"), cx, |_, _| false);
    let open = *open_state.read(cx);
    let set = {
        let open_state = open_state.clone();
        move |open: bool, cx: &mut App| {
            open_state.update(cx, |state, cx| {
                if *state != open {
                    *state = open;
                    cx.notify();
                }
            });
        }
    };
    let close: Rc<dyn Fn(&mut App)> = {
        let set = set.clone();
        Rc::new(move |cx| set(false, cx))
    };

    let selector = format!("{id}-more");
    let (hover, click) = (set.clone(), set);
    let trigger = Accessible::labelled(Role::Button, more_label(count))
        .apply(
            hint_body(more_item(count), &palette, &metrics, Label::Cut)
                .id(ElementId::from(SharedString::from(selector.clone()))),
        )
        .aria_expanded(open)
        .debug_selector(move || selector)
        .cursor_pointer()
        .on_hover(move |hovered, _, cx| {
            if *hovered {
                hover(true, cx);
            }
        })
        .on_click(move |_, _, cx| click(true, cx));

    let dismiss = Rc::clone(&close);
    let leave = Rc::clone(&close);
    let whole_window = Bounds::new(point(px(0.), px(0.)), window.viewport_size());
    Popover::new(part("popover"))
        .open(open)
        .within(whole_window)
        .on_dismiss(move |_, cx| dismiss(cx))
        .on_leave(move |_, cx| leave(cx))
        .trigger(trigger)
        .child(hidden_list(
            id, hidden, scrollbars, os, &close, &palette, &metrics,
        ))
        .into_any_element()
}

/// The list of the hidden hints: a panel of rows, each the hint as the bar
/// draws it. A row runs its hint's action and closes the list; a row of a
/// hint without an action only shows. The list scrolls in the height the
/// popover leaves.
fn hidden_list(
    id: &SharedString,
    hidden: Vec<HintItem>,
    scrollbars: ScrollbarVisibility,
    os: OperatingSystem,
    close: &Rc<dyn Fn(&mut App)>,
    palette: &Colors,
    metrics: &Metrics,
) -> impl IntoElement {
    let rows = hidden.into_iter().enumerate().map(|(index, item)| {
        let row_id = format!("{id}-hidden-{index}");
        let selector = row_id.clone();
        let row = Accessible::labelled(Role::Button, item.spoken(os))
            .apply(div().id(ElementId::from(SharedString::from(row_id))))
            .debug_selector(move || selector)
            .flex()
            .items_center()
            .px(px(8.))
            .py(px(4.))
            .rounded(metrics.radius_md)
            .child(hint_body(Face::of(&item, os), palette, metrics, Label::Cut));
        match item.action {
            Some(action) => {
                let close = Rc::clone(close);
                let selection = palette.selection;
                row.cursor_pointer()
                    .hover(move |row| row.bg(selection))
                    .on_click(move |_, window, cx| {
                        close(cx);
                        action.dispatch(window, cx);
                    })
            }
            None => row,
        }
    });
    let part = |name: &str| ElementId::from(SharedString::from(format!("{id}-more-{name}")));
    Accessible::labelled(Role::Group, "More hints")
        .apply(div().id(part("list")))
        .flex()
        .flex_col()
        .min_h_0()
        .p(px(4.))
        .rounded(metrics.radius_lg)
        .border(px(1.))
        .border_color(palette.border)
        .bg(palette.surface)
        .shadow_md()
        .child(
            ScrollView::new(part("scroll"))
                .scrollbars(scrollbars)
                .children(rows),
        )
}

/// The hints in one wrapping flow, in a bar of a fixed height.
fn flow_bar(
    id: &SharedString,
    items: Vec<HintItem>,
    os: OperatingSystem,
    palette: &Colors,
    metrics: &Metrics,
) -> Stateful<Div> {
    let selector = id.to_string();
    hints_accessible(&items, os)
        .apply(div().id(ElementId::from(id.clone())))
        .debug_selector(move || selector)
        .flex()
        .flex_wrap()
        .flex_none()
        .items_center()
        .content_center()
        .gap_x(px(16.))
        .gap_y(px(LINE_GAP))
        .h(px(HintBar::FLOW_HEIGHT))
        .overflow_hidden()
        .px(px(12.))
        .border_t_1()
        .border_color(palette.border)
        .children(items.into_iter().enumerate().map(|(index, item)| {
            let slot = item.slot.unwrap_or(index);
            hint(
                format!("{id}-{slot}").into(),
                item,
                os,
                palette,
                metrics,
                Label::Plain,
            )
        }))
}

/// How a hint's label sits next to its key caps.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Label {
    /// On a line of the type scale, and cut when wider than the whole bar.
    Cut,
    /// As the text of the flowing bar draws it: in the size of the scale
    /// on the line height the surroundings give, and never cut.
    Plain,
}

/// A hint's key caps, one list per combination, and its label.
struct Face {
    caps: Vec<Vec<String>>,
    label: SharedString,
}

impl Face {
    fn of(item: &HintItem, os: OperatingSystem) -> Self {
        Self {
            caps: item.combos.iter().map(|combo| combo.caps(os)).collect(),
            label: item.label.clone(),
        }
    }
}

/// A hint as it is drawn, without an id, a selector or a role. The bar
/// measures its copies of it to decide which hints fit, and the list of the
/// hidden hints draws its rows with it.
fn hint_body(face: Face, palette: &Colors, metrics: &Metrics, label: Label) -> Div {
    let row = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_color(palette.text_muted)
        .max_w_full()
        .children(
            face.caps
                .into_iter()
                .map(|caps| div().flex_none().child(ShortcutKeys::new(caps))),
        );
    match label {
        // A label wider than the whole bar is the one case that is cut.
        Label::Cut => row
            .text_scale(TextSize::Sm, metrics)
            .child(div().min_w_0().truncate().child(face.label)),
        Label::Plain => row.text_scale_size(TextSize::Sm, metrics).child(face.label),
    }
}

/// [`hint_body`] named by `id`, with the role and label of its item.
fn hint(
    id: SharedString,
    item: HintItem,
    os: OperatingSystem,
    palette: &Colors,
    metrics: &Metrics,
    label: Label,
) -> impl IntoElement {
    let selector = id.to_string();
    item.accessible(os)
        .apply(hint_body(Face::of(&item, os), palette, metrics, label).id(ElementId::from(id)))
        .debug_selector(move || selector)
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
fn line_colours(level: LineLevel, palette: &Colors) -> (gpui::Hsla, gpui::Hsla) {
    match level {
        LineLevel::Error => (palette.danger_text, palette.danger_text),
        LineLevel::Warning => (palette.warning, palette.text),
    }
}

/// A border and padding around one 20 pt line, as high as the key caps.
fn line_bar(
    id: &SharedString,
    level: LineLevel,
    message: SharedString,
    palette: &Colors,
    metrics: &Metrics,
) -> Div {
    let (icon, text) = line_colours(level, palette);
    let part = match level {
        LineLevel::Error => "error",
        LineLevel::Warning => "warning",
    };
    h_flex()
        .items_center()
        .gap(px(6.))
        .border_t(px(1.))
        .border_color(palette.border)
        .px(px(20.))
        .py(px(10.))
        .text_scale_size(TextSize::Sm, metrics)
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
#[path = "hint_bar_tests.rs"]
mod tests;
