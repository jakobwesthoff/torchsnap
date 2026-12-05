// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The inline view: the one gadget-drawn view above the rows (ADR 0120).
//!
//! The frame is as tall as its content, between 56 and 140 points, and
//! clips what does not fit. Text wraps at the frame's width; the gadget
//! limits a text with `max_lines` if it wants to. The launcher reads the
//! frame's laid-out height back (`on_measure`) for its page arithmetic,
//! since a wrapped text's height is only known once GPUI laid it out.
//!
//! Every fixed size comes from the model crate's layout table
//! (`ui::layout::HOST`), which a test pins to the theme's metrics, and
//! every text size from the theme's metrics.
//!
//! For assistive technology the frame is one option of the results list,
//! named by its title and caption. The nodes inside are hidden from the
//! tree, as a row's title and subtitle are.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, HighlightStyle, Hsla, ImageSource,
    MouseMoveEvent, RenderImage, SharedString, StyledText, Window, canvas, div, img, prelude::*,
    px, relative, svg,
};
use torchsnap_gadget_ui::ui::layout::{HOST, INLINE_MAX_HEIGHT, INLINE_MIN_HEIGHT};
use torchsnap_gadget_ui::ui::{
    Align, Axis, FactValue, IconSize, TextStyle, TimeStyle, Tone, ValidKind, ValidNode,
};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::controls::badge::{Badge, Tone as BadgeTone};
use torchsnap_ui::controls::time_label::{self, TimeLabel, TimeSource};
use torchsnap_ui::text::highlight::highlight_ranges;
use torchsnap_ui::theme::{Metrics, Palette, TextSize, Theme};
use torchsnap_ui::traits::Selectable as _;

use crate::ports::launcher::{EntryIcon, InlineContent, InlineView};

/// The id of the frame, and the selector tests find it by.
pub(super) const FRAME_ID: &str = "inline-view";
/// The same for the box that holds the content inside the frame.
pub(super) const CONTENT_ID: &str = "inline-content";

/// Room left and right of the content, and the selection border's width.
const PADDING_X: f32 = 16.0;
const BORDER: f32 = 2.0;
/// The gap between a fact's label and its value.
const FACT_GAP: f32 = 8.0;

// =========================================================
// What the frame says
// =========================================================

/// The frame's name for assistive technology: the title, and after a
/// comma the caption, the first muted text of the content. A calculator's
/// answer reads "4, 2+2".
pub(super) fn label(view: &InlineView) -> String {
    match caption(&view.content) {
        Some(caption) => format!("{}, {caption}", view.title),
        None => view.title.clone(),
    }
}

fn caption(node: &InlineContent) -> Option<&str> {
    match &node.kind {
        ValidKind::Stack { children, .. } => children.iter().find_map(caption),
        ValidKind::Text {
            content,
            tone: Tone::Muted,
            ..
        } => Some(content),
        _ => None,
    }
}

/// The frame as an option of the results list. A stale frame, the view
/// of the previous query, is no option: it cannot be selected and leaves
/// the tree until its search answers.
pub(super) fn accessible(view: &InlineView, selected: bool, stale: bool) -> Accessible {
    let accessible = Accessible::labelled(Role::ListBoxOption, label(view)).selected(selected);
    if stale {
        accessible.hidden()
    } else {
        accessible
    }
}

/// The key the query field names the frame by as its active option. The
/// leading NUL keeps it apart from every row's `<source>/<id>`, which a
/// gadget can spell like anything else.
pub(super) fn option_key(view: &InlineView) -> String {
    format!("\u{0}inline/{}/{}", view.owner, view.key)
}

// =========================================================
// Sizes and colours
// =========================================================

/// The side of an icon node's box in points.
pub(super) fn icon_points(size: IconSize) -> f32 {
    match size {
        IconSize::Small => HOST.icon_small,
        IconSize::Regular => HOST.icon_regular,
    }
}

/// The theme's text size for a text style. The line heights are the
/// model's (`HOST`), which a test keeps equal to these.
fn text_size(style: TextStyle, metrics: &Metrics) -> TextSize {
    match style {
        TextStyle::Display => metrics.text_display,
        TextStyle::Title => metrics.text_base,
        TextStyle::Body | TextStyle::Mono => metrics.text_sm,
        TextStyle::Caption => metrics.text_xs,
    }
}

fn tone_colour(tone: Tone, palette: &Palette) -> Hsla {
    match tone {
        Tone::Normal => palette.text_primary,
        Tone::Muted => palette.text_secondary,
        Tone::Accent => palette.accent,
        Tone::Success => palette.success,
        Tone::Warning => palette.warning,
        Tone::Danger => palette.error,
    }
}

fn badge_tone(tone: Tone) -> BadgeTone {
    match tone {
        Tone::Normal | Tone::Muted => BadgeTone::Neutral,
        Tone::Accent => BadgeTone::Accent,
        Tone::Success => BadgeTone::Success,
        Tone::Warning => BadgeTone::Warning,
        Tone::Danger => BadgeTone::Error,
    }
}

fn time_style(style: TimeStyle) -> time_label::TimeStyle {
    match style {
        TimeStyle::Relative => time_label::TimeStyle::Relative,
        TimeStyle::Date => time_label::TimeStyle::Date,
        TimeStyle::DateTime => time_label::TimeStyle::DateTime,
    }
}

// =========================================================
// Icons
// =========================================================

/// An icon of the view, as the launcher's icon cache has it.
#[derive(Clone)]
pub(super) enum InlineIcon {
    /// The path of a Heroicon's SVG.
    Hero(SharedString),
    Emoji(SharedString),
    Image(Arc<RenderImage>),
    /// Decoding, or failed: the box stays empty.
    Empty,
}

/// Every icon of `node` with the size it is drawn at, depth first.
pub(super) fn icons(node: &InlineContent) -> Vec<(&EntryIcon, IconSize)> {
    let mut found = Vec::new();
    collect_icons(node, &mut found);
    found
}

fn collect_icons<'a>(node: &'a InlineContent, found: &mut Vec<(&'a EntryIcon, IconSize)>) {
    match &node.kind {
        ValidKind::Stack { children, .. } => {
            for child in children {
                collect_icons(child, found);
            }
        }
        ValidKind::Icon {
            icon: Some(icon),
            size,
            ..
        } => found.push((icon, *size)),
        _ => {}
    }
}

// =========================================================
// The frame
// =========================================================

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MouseMoveHandler = Box<dyn Fn(&MouseMoveEvent, &mut Window, &mut App)>;
type MeasureHandler = Box<dyn Fn(f32, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub(super) struct InlineFrame {
    view: Arc<InlineView>,
    selected: bool,
    stale: bool,
    icons: HashMap<EntryIcon, InlineIcon>,
    time_source: Arc<dyn TimeSource>,
    on_click: Option<ClickHandler>,
    on_mouse_move: Option<MouseMoveHandler>,
    on_measure: Option<MeasureHandler>,
}

impl InlineFrame {
    pub(super) fn new(
        view: Arc<InlineView>,
        icons: HashMap<EntryIcon, InlineIcon>,
        time_source: Arc<dyn TimeSource>,
    ) -> Self {
        Self {
            view,
            selected: false,
            stale: false,
            icons,
            time_source,
            on_click: None,
            on_mouse_move: None,
            on_measure: None,
        }
    }

    #[must_use]
    pub(super) fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    #[must_use]
    pub(super) fn stale(mut self, stale: bool) -> Self {
        self.stale = stale;
        self
    }

    #[must_use]
    pub(super) fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    #[must_use]
    pub(super) fn on_mouse_move(
        mut self,
        handler: impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_mouse_move = Some(Box::new(handler));
        self
    }

    /// Runs with the frame's height each time it is laid out.
    #[must_use]
    pub(super) fn on_measure(
        mut self,
        handler: impl Fn(f32, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_measure = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for InlineFrame {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(cx);
        let accessible = accessible(&self.view, self.selected, self.stale);
        let drawer = Drawer {
            palette: theme.colors,
            metrics: theme.metrics,
            mono: theme.fonts.mono,
            icons: &self.icons,
            time_source: &self.time_source,
        };
        let content = drawer.node(&self.view.content, Axis::Vertical, window, cx);
        let measure = self.on_measure;

        accessible
            .apply(div().id(FRAME_ID))
            .debug_selector(|| FRAME_ID.into())
            .relative()
            .w_full()
            .min_h(px(INLINE_MIN_HEIGHT))
            .max_h(px(INLINE_MAX_HEIGHT))
            .overflow_hidden()
            .flex()
            .flex_col()
            .pl(px(PADDING_X - BORDER))
            .pr(px(PADDING_X))
            .py(px(HOST.frame_padding_y))
            .border_l(px(BORDER))
            .border_color(if self.selected {
                theme.colors.accent
            } else {
                gpui::transparent_black()
            })
            .when(self.selected, |frame| frame.bg(theme.colors.selection))
            .when_some(self.on_mouse_move, |frame, handler| {
                frame.on_mouse_move(handler)
            })
            .when_some(self.on_click, |frame, handler| frame.on_click(handler))
            .child(
                // The frame speaks for its content, so the nodes inside
                // stay out of the tree.
                Accessible::new(Role::Group)
                    .hidden()
                    .apply(div().id(CONTENT_ID))
                    .debug_selector(|| CONTENT_ID.into())
                    .w_full()
                    // The box keeps its content's height, which the frame
                    // clips; a shrunk box would let its text spill out.
                    .flex_shrink_0()
                    // Centres content shorter than the frame's minimum.
                    // Auto margins give way to content that overflows, so
                    // taller content starts at the top and the clip takes
                    // its end.
                    .my_auto()
                    .child(content),
            )
            .child(
                canvas(
                    move |bounds, window, cx| {
                        if let Some(measure) = &measure {
                            measure(f32::from(bounds.size.height), window, cx);
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .size_full(),
            )
    }
}

/// Draws the nodes of one frame.
struct Drawer<'a> {
    palette: Palette,
    metrics: Metrics,
    mono: &'static str,
    icons: &'a HashMap<EntryIcon, InlineIcon>,
    time_source: &'a Arc<dyn TimeSource>,
}

impl Drawer<'_> {
    /// `node` as an element, inside a stack laid out along `parent_axis`.
    fn node(
        &self,
        node: &InlineContent,
        parent_axis: Axis,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        match &node.kind {
            ValidKind::Stack {
                axis,
                gap,
                align,
                children,
            } => {
                let children: Vec<AnyElement> = children
                    .iter()
                    .map(|child| self.node(child, *axis, window, cx))
                    .collect();
                let stack = div()
                    .flex()
                    .min_w_0()
                    .gap(px(gap.points()))
                    .children(children);
                let stack = match axis {
                    Axis::Vertical => stack.flex_col().w_full(),
                    Axis::Horizontal => stack.flex_row(),
                };
                match align {
                    Align::Start => stack.items_start(),
                    Align::Center => stack.items_center(),
                    Align::End => stack.items_end(),
                }
                .into_any_element()
            }
            ValidKind::Divider => match parent_axis {
                Axis::Vertical => div().w_full().h(px(HOST.divider)),
                Axis::Horizontal => div().w(px(HOST.divider)).h(px(HOST.text_body)),
            }
            .flex_none()
            .bg(self.palette.border)
            .into_any_element(),
            ValidKind::Spacer => div().flex_1().into_any_element(),
            ValidKind::Text {
                content,
                style,
                tone,
                highlights,
                max_lines,
            } => self.text(content, *style, *tone, highlights, *max_lines),
            ValidKind::Icon { icon, size, tone } => self.icon(icon.as_ref(), *size, *tone),
            ValidKind::Badge { label, tone } => Badge::new(child_id(node, "badge"), label.clone())
                .tone(badge_tone(*tone))
                .into_any_element(),
            ValidKind::Facts { facts } => self.facts(node, facts, window, cx),
            ValidKind::Progress { label, fraction } => self.progress(label, *fraction),
            ValidKind::Time {
                unix_seconds,
                style,
            } => self.time(node, "time", *unix_seconds, *style, window, cx),
            // A kind of a later vocabulary level that this launcher does
            // not draw: the validator already refused it for an inline.
            _ => div().into_any_element(),
        }
    }

    fn text(
        &self,
        content: &str,
        style: TextStyle,
        tone: Tone,
        highlights: &[u32],
        max_lines: Option<u32>,
    ) -> AnyElement {
        let size = text_size(style, &self.metrics);
        let positions: Vec<usize> = highlights.iter().map(|index| *index as usize).collect();
        let highlight = HighlightStyle {
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        let text = StyledText::new(SharedString::from(content.to_owned()))
            .with_highlights(highlight_ranges(content, &positions, highlight));
        div()
            .min_w_0()
            .text_size(size.size)
            .line_height(size.line_height)
            .text_color(tone_colour(tone, &self.palette))
            .when(style == TextStyle::Mono, |text| text.font_family(self.mono))
            .when(style == TextStyle::Display, |text| {
                text.font_weight(FontWeight::SEMIBOLD)
            })
            .when_some(max_lines, |text, lines| {
                text.line_clamp(usize::try_from(lines).unwrap_or(usize::MAX))
            })
            .child(text)
            .into_any_element()
    }

    fn icon(&self, icon: Option<&EntryIcon>, size: IconSize, tone: Tone) -> AnyElement {
        let side = px(icon_points(size));
        let inner = match icon.and_then(|icon| self.icons.get(icon)) {
            Some(InlineIcon::Hero(path)) => svg()
                .path(path.clone())
                .size(side)
                .text_color(tone_colour(tone, &self.palette))
                .into_any_element(),
            Some(InlineIcon::Emoji(emoji)) => div()
                .text_size(side)
                .line_height(side)
                .child(emoji.clone())
                .into_any_element(),
            Some(InlineIcon::Image(image)) => img(ImageSource::Render(image.clone()))
                .size(side)
                .into_any_element(),
            Some(InlineIcon::Empty) | None => div().into_any_element(),
        };
        div()
            .size(side)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(inner)
            .into_any_element()
    }

    fn facts(
        &self,
        node: &InlineContent,
        facts: &[(String, FactValue)],
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let body = text_size(TextStyle::Body, &self.metrics);
        let rows: Vec<AnyElement> = facts
            .iter()
            .enumerate()
            .map(|(index, (label, value))| {
                let value = match value {
                    FactValue::Text(text) => div()
                        .min_w_0()
                        .truncate()
                        .child(SharedString::from(text.clone()))
                        .into_any_element(),
                    FactValue::Time {
                        unix_seconds,
                        style,
                    } => self.time(
                        node,
                        &format!("fact-{index}"),
                        *unix_seconds,
                        *style,
                        window,
                        cx,
                    ),
                };
                div()
                    .h(px(HOST.fact_row))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(FACT_GAP))
                    .text_size(body.size)
                    .line_height(body.line_height)
                    .child(
                        div()
                            .flex_none()
                            .text_color(self.palette.text_secondary)
                            .child(SharedString::from(label.clone())),
                    )
                    .child(value.into_any_element())
                    .text_color(self.palette.text_primary)
                    .into_any_element()
            })
            .collect();
        div()
            .w_full()
            .flex()
            .flex_col()
            .children(rows)
            .into_any_element()
    }

    fn progress(&self, label: &str, fraction: Option<f64>) -> AnyElement {
        let caption = text_size(TextStyle::Caption, &self.metrics);
        // An indeterminate bar shows its track alone.
        let fill = fraction.map(|fraction| {
            div()
                .h_full()
                .w(relative(fraction.clamp(0.0, 1.0) as f32))
                .rounded_full()
                .bg(self.palette.accent)
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(HOST.progress_gap))
            .child(
                div()
                    .h(px(HOST.progress_label))
                    .text_size(caption.size)
                    .line_height(caption.line_height)
                    .text_color(self.palette.text_secondary)
                    .truncate()
                    .child(SharedString::from(label.to_owned())),
            )
            .child(
                div()
                    .h(px(HOST.progress_bar))
                    .w_full()
                    .rounded_full()
                    .bg(self.palette.border)
                    .children(fill),
            )
            .into_any_element()
    }

    /// A time as a label that redraws while it is relative. The label is
    /// kept across frames by the node's path and its value, so a new time
    /// at the same place is a new label.
    fn time(
        &self,
        node: &InlineContent,
        part: &str,
        unix_seconds: i64,
        style: TimeStyle,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let id: ElementId = SharedString::from(format!(
            "inline-time:{}:{part}:{unix_seconds}:{style:?}",
            node.path
        ))
        .into();
        let source = Arc::clone(self.time_source);
        let label_id = id.clone();
        let label = window.use_keyed_state(id, cx, move |_, cx| {
            TimeLabel::new(label_id, unix_seconds, time_style(style), source, cx)
        });
        let body = text_size(TextStyle::Body, &self.metrics);
        div()
            .min_w_0()
            .text_size(body.size)
            .line_height(body.line_height)
            .text_color(self.palette.text_primary)
            .child(label)
            .into_any_element()
    }
}

/// An id for a part of `node` that needs one, unique within the frame.
fn child_id(node: &ValidNode<EntryIcon>, part: &str) -> ElementId {
    SharedString::from(format!("inline:{}:{part}", node.path)).into()
}

#[cfg(test)]
mod tests {
    use torchsnap_gadget_ui::ui::Gap;
    use torchsnap_ui::theme::Colors;

    use super::*;

    fn text(content: &str, tone: Tone) -> InlineContent {
        ValidNode {
            key: None,
            path: "/t".into(),
            kind: ValidKind::Text {
                content: content.into(),
                style: TextStyle::Body,
                tone,
                highlights: Vec::new(),
                max_lines: None,
            },
        }
    }

    fn stack(children: Vec<InlineContent>) -> InlineContent {
        ValidNode {
            key: None,
            path: "/".into(),
            kind: ValidKind::Stack {
                axis: Axis::Vertical,
                gap: Gap::Medium,
                align: Align::Start,
                children,
            },
        }
    }

    fn view(content: InlineContent) -> InlineView {
        InlineView {
            owner: "calculator".into(),
            key: "result".into(),
            serial: 1,
            title: "4".into(),
            score: 1000,
            actions: Vec::new(),
            content,
            refreshed: false,
        }
    }

    #[test]
    fn the_label_is_the_title_and_the_first_muted_text() {
        let answer = view(stack(vec![
            text("4", Tone::Accent),
            text("2+2", Tone::Muted),
            text("later", Tone::Muted),
        ]));
        assert_eq!(label(&answer), "4, 2+2");
        let bare = view(stack(vec![text("4", Tone::Normal)]));
        assert_eq!(label(&bare), "4");
    }

    #[test]
    fn the_frame_is_a_selectable_option_and_a_stale_one_leaves_the_tree() {
        let answer = view(stack(vec![text("2+2", Tone::Muted)]));
        assert_eq!(
            accessible(&answer, true, false),
            Accessible::labelled(Role::ListBoxOption, "4, 2+2").selected(true)
        );
        assert_eq!(
            accessible(&answer, false, true),
            Accessible::labelled(Role::ListBoxOption, "4, 2+2")
                .selected(false)
                .hidden()
        );
    }

    #[test]
    fn the_option_key_cannot_be_a_rows_key() {
        let answer = view(stack(Vec::new()));
        assert_eq!(option_key(&answer), "\u{0}inline/calculator/result");
        // A row's key is `<source>/<id>`, and neither part can start with
        // the NUL the inline's key starts with.
        assert!(!"calculator/\u{0}inline/calculator/result".starts_with('\u{0}'));
    }

    #[test]
    fn tones_map_to_the_palette() {
        let palette = Colors::light();
        assert_eq!(tone_colour(Tone::Normal, &palette), palette.text_primary);
        assert_eq!(tone_colour(Tone::Muted, &palette), palette.text_secondary);
        assert_eq!(tone_colour(Tone::Accent, &palette), palette.accent);
        assert_eq!(tone_colour(Tone::Success, &palette), palette.success);
        assert_eq!(tone_colour(Tone::Warning, &palette), palette.warning);
        assert_eq!(tone_colour(Tone::Danger, &palette), palette.error);
        assert_eq!(badge_tone(Tone::Danger), BadgeTone::Error);
        assert_eq!(badge_tone(Tone::Muted), BadgeTone::Neutral);
    }

    #[test]
    fn each_text_style_has_the_line_height_of_the_layout_table() {
        let metrics = Metrics::standard();
        for style in [
            TextStyle::Display,
            TextStyle::Title,
            TextStyle::Body,
            TextStyle::Mono,
            TextStyle::Caption,
        ] {
            assert_eq!(
                f32::from(text_size(style, &metrics).line_height),
                HOST.line_height(style),
                "{style:?}"
            );
        }
    }

    #[test]
    fn icons_are_found_depth_first_with_their_size() {
        let icon = |name: &str, size| ValidNode {
            key: None,
            path: format!("/{name}"),
            kind: ValidKind::Icon {
                icon: Some(EntryIcon::HeroIcon(name.into())),
                size,
                tone: Tone::Normal,
            },
        };
        let dropped = ValidNode {
            key: None,
            path: "/gone".into(),
            kind: ValidKind::Icon {
                icon: None,
                size: IconSize::Small,
                tone: Tone::Normal,
            },
        };
        let content = stack(vec![
            icon("a", IconSize::Small),
            stack(vec![icon("b", IconSize::Regular), dropped]),
        ]);
        let found: Vec<(String, f32)> = icons(&content)
            .into_iter()
            .map(|(icon, size)| (format!("{icon:?}"), icon_points(size)))
            .collect();
        assert_eq!(
            found,
            [
                (format!("{:?}", EntryIcon::HeroIcon("a".into())), 16.0),
                (format!("{:?}", EntryIcon::HeroIcon("b".into())), 20.0),
            ]
        );
    }
}
