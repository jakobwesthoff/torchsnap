// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The display nodes of a gadget's tree as elements: stacks, texts,
//! icons, badges, facts, progress and times.
//!
//! Every fixed size comes from the model crate's layout table
//! (`ui::layout::HOST`), which a test pins to the theme's metrics, and
//! every text size from the theme's metrics.
//!
//! Inside an inline frame the frame speaks for its content, so the nodes
//! stay out of the accessibility tree. Elsewhere in a view each node says
//! what it is: a title text is a heading, other texts, badges and times
//! are static text, a fact is its label and value, a progress its label
//! and fraction; icons, dividers and spacers are left out.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, ElementId, FontWeight, HighlightStyle, Hsla, ImageSource, ObjectFit,
    RenderImage, SharedString, StyledText, Window, canvas, div, img, prelude::*, px, relative, svg,
};
use torchsnap_gadget_ui::model::{ImageSource as ModelImageSource, ValidKind, ValidNode};
use torchsnap_gadget_ui::ui::layout::HOST;
use torchsnap_gadget_ui::ui::{
    Align, Axis, FactValue, Gap, IconSize, ImageFit, TextStyle, TimeStyle, Tone,
};
use torchsnap_ui::image::Fit;

use super::{ImageRequest, ShownImage};
use torchsnap_markdown::Document;
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::a11y_text;
use torchsnap_ui::controls::badge::{Badge, Tone as BadgeTone};
use torchsnap_ui::controls::time_label::{self, TimeLabel, TimeSource};
use torchsnap_ui::layout::section::Section;
use torchsnap_ui::loading::Loading;
use torchsnap_ui::markdown::view::MarkdownView;
use torchsnap_ui::scroll::{ScrollView, VirtualList};
use torchsnap_ui::text::code_view::{CODE_LINE_HEIGHT, CodeView, code_list};
use torchsnap_ui::text::highlight::highlight_ranges;
use torchsnap_ui::theme::{Metrics, Palette, TextSize, Theme};

/// The widest an image of a row is, however wide the row.
const ROW_IMAGE_MAX_WIDTH: f32 = 240.0;

/// Whether `node` is an image or has one somewhere below it, through stacks
/// and groups.
fn holds_image<I>(node: &ValidNode<I>) -> bool {
    match node.kind() {
        ValidKind::Image { .. } => true,
        ValidKind::Stack { children, .. } | ValidKind::Group { children, .. } => {
            children.iter().any(holds_image)
        }
        _ => false,
    }
}

/// Whether `node` holds a picture, a code block or a scroll area, which
/// give way when the view's list needs the height.
pub(super) fn holds_shrinkable<I>(node: &ValidNode<I>) -> bool {
    match node.kind() {
        ValidKind::Image { .. } | ValidKind::Code { .. } | ValidKind::Scroll { .. } => true,
        ValidKind::Stack { children, .. } | ValidKind::Group { children, .. } => {
            children.iter().any(holds_shrinkable)
        }
        _ => false,
    }
}

/// Whether a child of a row that holds an image shares the width the images
/// leave, instead of keeping the size of its own content.
fn takes_the_rest<I>(node: &ValidNode<I>) -> bool {
    !matches!(
        node.kind(),
        ValidKind::Icon { .. }
            | ValidKind::Badge { .. }
            | ValidKind::Divider { .. }
            | ValidKind::Spacer { .. }
            | ValidKind::Time { .. }
    )
}

/// What bounds the height of an image, a code block or a scroll area
/// beyond its content.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Cap {
    /// The height of the parent: a percentage that resolves where the
    /// parents up to a box of the layout's own height have one, and caps
    /// nothing where they take their content's height.
    Parent,
    /// A height in points, for a frame whose own height is its content's.
    Points(f32),
}

/// A detail's content as its pane lays it out, see [`Drawer::detail_parts`].
pub(super) struct DetailParts {
    pub(super) children: Vec<AnyElement>,
    /// The gap and alignment of the stack the children came from; `None`
    /// for content that was no stack.
    pub(super) layout: Option<(Gap, Align)>,
    pub(super) tail: Option<AnyElement>,
}

/// `element` laid out as a stack along `axis` with `gap` between its
/// children and `align` across. A row that holds an image is as wide as its
/// parent, as the third of a row needs its width to be definite.
pub(super) fn stack_layout<E: Styled>(
    element: E,
    axis: Axis,
    gap: Gap,
    align: Align,
    row_with_image: bool,
) -> E {
    let stack = element.flex().min_w_0().gap(px(gap.points()));
    let stack = match axis {
        Axis::Vertical => stack.flex_col().w_full(),
        Axis::Horizontal if row_with_image => stack.flex_row().w_full(),
        _ => stack.flex_row(),
    };
    match align {
        Align::Start => stack.items_start(),
        Align::Center => stack.items_center(),
        Align::End => stack.items_end(),
        Align::Stretch => stack.items_stretch(),
        _ => stack.items_start(),
    }
}

/// The width of an image's box over its height.
const IMAGE_ASPECT_RATIO: f32 = 4.0 / 3.0;

impl Cap {
    /// `element`, a box of 4:3 as wide as its column, kept within the cap.
    /// With a height in points the box is as wide as that height allows at
    /// 4:3, so a box the cap limits is narrower than its column as a real
    /// width and the stack's align places it. Under a percentage the width
    /// follows the capped height.
    fn image_box<E: Styled>(self, element: E) -> E {
        match self {
            Cap::Parent => element.max_h_full(),
            Cap::Points(points) => element
                .max_w(px(points * IMAGE_ASPECT_RATIO))
                .max_h(px(points)),
        }
    }

    /// `element` at most as tall as the cap. Under the parent it gives way
    /// to the height its flex parent has.
    fn height<E: Styled>(self, element: E) -> E {
        match self {
            Cap::Parent => element.min_h_0().flex_shrink(1.0),
            Cap::Points(points) => element.max_h(px(points)),
        }
    }

    /// `view` as tall as its content up to the cap, scrolling the rest.
    fn scroll_view(self, view: ScrollView) -> ScrollView {
        match self {
            Cap::Parent => view.natural_height(),
            Cap::Points(points) => view.fit_content(points),
        }
    }
}

/// The gap between a fact's label and its value.
const FACT_GAP: f32 = 8.0;

/// The width of one fact in the facts area of a detail pane.
pub const FACT_CELL_WIDTH: f32 = 128.0;
/// The space between two facts of a row.
pub const FACT_COLUMN_GAP: f32 = 24.0;
/// The space between two rows of facts.
pub const FACT_ROW_GAP: f32 = 12.0;
/// The space between a fact's label and its value.
pub const FACT_CELL_GAP: f32 = 2.0;

/// The height a wrapped code block in the detail column keeps when
/// something else takes the pane's height: three lines.
const WRAPPED_CODE_FLOOR: f32 = 3.0 * CODE_LINE_HEIGHT;

/// The height a scroll area in the detail column keeps when something else
/// takes the pane's height.
const SCROLL_FLOOR: f32 = 3.0 * CODE_LINE_HEIGHT;

// =========================================================
// Sizes and colours
// =========================================================

/// The side of an icon node's box in points.
pub fn icon_points(size: IconSize) -> f32 {
    match size {
        IconSize::Small => HOST.icon_small,
        IconSize::Regular => HOST.icon_regular,
        // A size the host does not know yet draws at the regular one.
        _ => HOST.icon_regular,
    }
}

/// The theme's text size for a text style. The line heights are the
/// model's (`HOST`), which a test keeps equal to these.
pub(super) fn text_size(style: TextStyle, metrics: &Metrics) -> TextSize {
    match style {
        TextStyle::Display => metrics.text_display,
        TextStyle::Title => metrics.text_base,
        TextStyle::Body | TextStyle::Mono => metrics.text_sm,
        TextStyle::Caption => metrics.text_xs,
        // A style the host does not know yet reads as body text.
        _ => metrics.text_sm,
    }
}

/// The colour of text in `tone`. Warning text reads in the primary text
/// colour: the amber reaches 2.13:1 on the light surface, too little for
/// text, so only a warning icon carries it, as in the footer's warning
/// line.
pub(super) fn text_colour(tone: Tone, palette: &Palette) -> Hsla {
    match tone {
        Tone::Warning => palette.text_primary,
        other => tone_colour(other, palette),
    }
}

/// The colour of an icon in `tone`.
pub(super) fn tone_colour(tone: Tone, palette: &Palette) -> Hsla {
    match tone {
        Tone::Normal => palette.text_primary,
        Tone::Muted => palette.text_secondary,
        Tone::Accent => palette.accent,
        Tone::Success => palette.success,
        Tone::Warning => palette.warning,
        Tone::Danger => palette.error,
        // A tone the host does not know yet reads as normal text.
        _ => palette.text_primary,
    }
}

pub(super) fn badge_tone(tone: Tone) -> BadgeTone {
    match tone {
        Tone::Normal | Tone::Muted => BadgeTone::Neutral,
        Tone::Accent => BadgeTone::Accent,
        Tone::Success => BadgeTone::Success,
        Tone::Warning => BadgeTone::Warning,
        Tone::Danger => BadgeTone::Error,
        // A tone the host does not know yet reads as a neutral badge.
        _ => BadgeTone::Neutral,
    }
}

pub(super) fn time_style(style: TimeStyle) -> time_label::TimeStyle {
    match style {
        TimeStyle::Relative => time_label::TimeStyle::Relative,
        TimeStyle::Date => time_label::TimeStyle::Date,
        TimeStyle::DateTime => time_label::TimeStyle::DateTime,
        // A style the host does not know yet reads as a relative time.
        _ => time_label::TimeStyle::Relative,
    }
}

// =========================================================
// Icons
// =========================================================

/// An icon of a view, as the window's icon cache has it.
#[derive(Clone)]
pub enum InlineIcon {
    /// The path of a Heroicon's SVG.
    Hero(SharedString),
    Emoji(SharedString),
    Image(Arc<RenderImage>),
    /// Decoding, or failed: the box stays empty.
    Empty,
}

/// Every icon of `node` with the size it is drawn at, depth first.
pub fn node_icons<I>(node: &ValidNode<I>) -> Vec<(&I, IconSize)> {
    let mut found = Vec::new();
    collect_icons(node, &mut found);
    found
}

pub(super) fn collect_icons<'a, I>(node: &'a ValidNode<I>, found: &mut Vec<(&'a I, IconSize)>) {
    match node.kind() {
        ValidKind::Stack { children, .. } | ValidKind::Group { children, .. } => {
            for child in children {
                collect_icons(child, found);
            }
        }
        ValidKind::Scroll { child, .. } => collect_icons(child, found),
        ValidKind::Icon {
            icon: Some(icon),
            size,
            ..
        } => found.push((icon, *size)),
        _ => {}
    }
}

/// The first muted text of `node`: the caption that names an inline
/// after its title, as "4, 2+2" names a calculator's answer.
pub fn caption<I>(node: &ValidNode<I>) -> Option<&str> {
    match node.kind() {
        ValidKind::Stack { children, .. } => children.iter().find_map(caption),
        ValidKind::Text {
            content,
            tone: Tone::Muted,
            ..
        } => Some(content),
        _ => None,
    }
}

// =========================================================
// What a node says
// =========================================================

/// What a display node outside an inline tells assistive technology.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Speech {
    /// A title: a heading of level 2.
    Heading(String),
    /// Static text.
    Text(String),
    /// One fact's label and value, each fact a node of its own.
    Facts(Vec<String>),
    /// A progress bar: its label, and its fraction while known.
    Progress {
        label: String,
        fraction: Option<f64>,
    },
    /// A stack: its children speak.
    Children,
    /// An icon that carries meaning: an image named by its label.
    Image(String),
    /// Icons, dividers and spacers repeat or decorate.
    Hidden,
}

/// The speech of `node`. A time says the text it shows, as of `now`.
pub(super) fn speech<I>(node: &ValidNode<I>, now: time_label::Now) -> Speech {
    match node.kind() {
        // A group's section names itself by its title, and code and scroll
        // areas are nodes of their own.
        ValidKind::Stack { .. }
        | ValidKind::Group { .. }
        | ValidKind::Code { .. }
        | ValidKind::Scroll { .. }
        | ValidKind::Markdown { .. } => Speech::Children,
        // An image without alt text is decorative.
        ValidKind::Image { alt: Some(alt), .. } => Speech::Image(alt.clone()),
        ValidKind::Icon {
            label: Some(label), ..
        } => Speech::Image(label.clone()),
        ValidKind::Text {
            content,
            style: TextStyle::Title,
            ..
        } => Speech::Heading(content.clone()),
        ValidKind::Text { content, .. } => Speech::Text(content.clone()),
        ValidKind::Badge { label, .. } => Speech::Text(label.clone()),
        ValidKind::Time {
            unix_seconds,
            style,
            ..
        } => Speech::Text(time_label::format_time(
            time_style(*style),
            *unix_seconds,
            now,
        )),
        ValidKind::Facts { facts, .. } => Speech::Facts(
            facts
                .iter()
                .map(|(label, value)| {
                    let value = match value {
                        FactValue::Text(text) => text.clone(),
                        FactValue::Time {
                            unix_seconds,
                            style,
                        } => time_label::format_time(time_style(*style), *unix_seconds, now),
                        // A fact of a kind the host does not know yet is
                        // not read out.
                        _ => String::new(),
                    };
                    format!("{label}, {value}")
                })
                .collect(),
        ),
        ValidKind::Progress {
            label, fraction, ..
        } => Speech::Progress {
            label: label.clone(),
            fraction: *fraction,
        },
        _ => Speech::Hidden,
    }
}

// =========================================================
// The drawer
// =========================================================

/// Scrolls `scroll` for an unmodified Up or Down by a line and Page Up or
/// Page Down by its height, as a detail pane does. Whether `keystroke` was
/// one of these.
pub(super) fn scroll_by_key(scroll: &gpui::ScrollHandle, keystroke: &gpui::Keystroke) -> bool {
    if keystroke.modifiers.modified() {
        return false;
    }
    let page = f32::from(scroll.bounds().size.height);
    let distance = match keystroke.key.as_str() {
        "up" => -torchsnap_ui::layout::detail_pane::LINE_STEP,
        "down" => torchsnap_ui::layout::detail_pane::LINE_STEP,
        "pageup" => -page,
        "pagedown" => page,
        _ => return false,
    };
    torchsnap_ui::layout::detail_pane::scroll_by(scroll, distance);
    true
}

/// What a drawer draws the nodes from, the same for a view and for an inline
/// frame.
pub(super) struct Content<'a, I> {
    pub(super) icons: &'a HashMap<I, InlineIcon>,
    pub(super) time_source: &'a Arc<dyn TimeSource>,
    pub(super) markdown: &'a HashMap<String, Arc<Document>>,
    pub(super) on_link: Option<LinkHandler>,
    pub(super) link_focus: Option<super::LinkFocus>,
    pub(super) images: &'a HashMap<ImageRequest, ShownImage>,
    pub(super) requests: &'a RefCell<Vec<ImageRequest>>,
}

/// How a drawer sets its nodes up: see the fields of [`Drawer`].
pub(super) struct Mode {
    pub(super) spoken: bool,
    pub(super) stops: bool,
    pub(super) state: SharedString,
    pub(super) cap: Cap,
    pub(super) fits_parent: bool,
}

/// Draws display nodes. `spoken` gives each node its own place in the
/// accessibility tree; without it the caller speaks for the nodes.
pub(super) struct Drawer<'a, I> {
    pub(super) palette: Palette,
    pub(super) metrics: Metrics,
    pub(super) mono: &'static str,
    pub(super) icons: &'a HashMap<I, InlineIcon>,
    pub(super) time_source: &'a Arc<dyn TimeSource>,
    pub(super) spoken: bool,
    /// Code and scroll areas are stops of Tab and scroll with the keys
    /// while focused; in an inline frame they are not.
    pub(super) stops: bool,
    /// What the state the drawer keeps for a node is keyed under, before
    /// the node's key path: the session, so another session of the same
    /// view starts fresh.
    pub(super) state: SharedString,
    /// What a code or scroll area and an image grow to at most.
    pub(super) cap: Cap,
    /// Whether the nodes drawn are in the detail pane's column of vertical
    /// stacks, where wrapped code and scroll areas fill the height the
    /// pane leaves.
    pub(super) in_detail_column: bool,
    /// Whether what the nodes draw gives way to the height its parent has,
    /// so a picture, a code block or a scroll area in a nested stack takes a
    /// percentage of a height the layout knows: the view's column. The
    /// detail's column scrolls instead.
    pub(super) fits_parent: bool,
    /// The host's parse of each markdown node, by node path.
    pub(super) markdown: &'a HashMap<String, Arc<Document>>,
    /// Opens a markdown link by its address, `<node path>#link<n>`; without
    /// one the links draw and open nothing.
    pub(super) on_link: Option<LinkHandler>,
    /// Where the host of the link that has focus goes, for the footer.
    pub(super) link_focus: Option<super::LinkFocus>,
    /// The pictures the launcher decoded, by what they were decoded for.
    pub(super) images: &'a HashMap<ImageRequest, ShownImage>,
    /// Collects the pictures this frame draws, in tree order.
    pub(super) requests: &'a RefCell<Vec<ImageRequest>>,
    /// Collects the scrolling lists of code nodes this drawer draws, for a
    /// pane whose owner scrolls its detail from outside. `None` collects
    /// nothing.
    pub(super) code_lists: Option<&'a RefCell<Vec<gpui::Entity<VirtualList>>>>,
    /// Draws facts as cells of a label over a value that wrap into rows,
    /// as the facts area of a detail pane has them, in place of one line
    /// per fact.
    pub(super) fact_cells: bool,
}

/// What a markdown link's click or key press runs, with the link's address.
pub(super) type LinkHandler = Rc<dyn Fn(String, &mut Window, &mut App)>;

impl<'a, I: Eq + Hash> Drawer<'a, I> {
    /// A drawer of `content` in the theme's colours and sizes, set up as
    /// `mode` says. It starts outside the detail column and collects no
    /// code lists.
    pub(super) fn new(theme: &Theme, content: Content<'a, I>, mode: Mode) -> Self {
        Drawer {
            palette: theme.colors,
            metrics: theme.metrics,
            mono: theme.fonts.mono,
            icons: content.icons,
            time_source: content.time_source,
            spoken: mode.spoken,
            stops: mode.stops,
            state: mode.state,
            cap: mode.cap,
            in_detail_column: false,
            fits_parent: mode.fits_parent,
            markdown: content.markdown,
            on_link: content.on_link,
            link_focus: content.link_focus,
            images: content.images,
            requests: content.requests,
            code_lists: None,
            fact_cells: false,
        }
    }

    /// The same drawer keeping its nodes' state under `state`, such as the
    /// detail of one item, whose scroll areas start fresh for another.
    pub(super) fn keyed(&self, state: SharedString) -> Drawer<'a, I> {
        Drawer {
            palette: self.palette,
            metrics: self.metrics,
            mono: self.mono,
            icons: self.icons,
            time_source: self.time_source,
            spoken: self.spoken,
            stops: self.stops,
            state,
            cap: self.cap,
            in_detail_column: self.in_detail_column,
            fits_parent: self.fits_parent,
            markdown: self.markdown,
            on_link: self.on_link.clone(),
            link_focus: self.link_focus.clone(),
            images: self.images,
            requests: self.requests,
            code_lists: self.code_lists,
            fact_cells: self.fact_cells,
        }
    }

    /// The same drawer capping by `cap`.
    pub(super) fn with_cap(&self, cap: Cap) -> Drawer<'a, I> {
        let mut drawer = self.keyed(self.state.clone());
        drawer.cap = cap;
        drawer
    }

    /// The same drawer for nodes in the detail column or, with `false`,
    /// outside it, see [`Drawer::in_detail_column`].
    pub(super) fn in_detail_column(&self, inside: bool) -> Drawer<'a, I> {
        let mut drawer = self.keyed(self.state.clone());
        drawer.in_detail_column = inside;
        drawer
    }

    /// The same drawer drawing facts as cells, see [`Drawer::fact_cells`].
    pub(super) fn with_fact_cells(&self) -> Drawer<'a, I> {
        let mut drawer = self.keyed(self.state.clone());
        drawer.fact_cells = true;
        drawer
    }

    /// The same drawer handing the lists of the code it draws to `sink`.
    pub(super) fn collecting_code(
        &self,
        sink: &'a RefCell<Vec<gpui::Entity<VirtualList>>>,
    ) -> Drawer<'a, I> {
        let mut drawer = self.keyed(self.state.clone());
        drawer.code_lists = Some(sink);
        drawer
    }
}

impl<I: Eq + Hash> Drawer<'_, I> {
    /// `node` as an element, inside a stack laid out along `parent_axis`.
    pub(super) fn node(
        &self,
        node: &ValidNode<I>,
        parent_axis: Axis,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let drawn = self.draw(node, parent_axis, window, cx);
        if !self.spoken {
            return drawn;
        }
        let id = child_id(node, "speech");
        // An image's box spans its column up to what the cap's height
        // allows at 4:3, so the node around it spans the same: a stack that
        // aligns its children to the start gives a node only the width of
        // its content, which an image has none of, and a node wider than the
        // box would keep the box from following the stack's align.
        let spans = matches!(node.kind(), ValidKind::Image { .. });
        let spanned = |element: gpui::Stateful<gpui::Div>| {
            self.cap
                .image_box(element.w_full().aspect_ratio(IMAGE_ASPECT_RATIO))
        };
        match speech(node, self.time_source.now()) {
            Speech::Children => drawn,
            Speech::Heading(title) => a11y_text::heading_node(id, 2, title)
                .min_w_0()
                .child(drawn)
                .into_any_element(),
            Speech::Text(text) => Accessible::labelled(Role::Label, text)
                .apply(div().id(id))
                .min_w_0()
                .child(drawn)
                .into_any_element(),
            Speech::Facts(_) => drawn,
            Speech::Image(label) => Accessible::labelled(Role::Image, label)
                .apply(div().id(id))
                .flex_none()
                .when(spans, spanned)
                .child(drawn)
                .into_any_element(),
            Speech::Progress { label, fraction } => {
                let accessible = Accessible::labelled(Role::ProgressIndicator, label);
                let accessible = match fraction {
                    Some(fraction) => {
                        accessible.valued(format!("{:.0}%", fraction.clamp(0.0, 1.0) * 100.0))
                    }
                    None => accessible,
                };
                accessible
                    .apply(div().id(id))
                    .w_full()
                    .child(drawn)
                    .into_any_element()
            }
            Speech::Hidden => Accessible::new(Role::Group)
                .hidden()
                .apply(div().id(id))
                .flex_none()
                .when(spans, spanned)
                .child(drawn)
                .into_any_element(),
        }
    }

    fn draw(
        &self,
        node: &ValidNode<I>,
        parent_axis: Axis,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        match node.kind() {
            ValidKind::Stack {
                axis,
                gap,
                align,
                children,
                ..
            } => self.stack(*axis, *gap, *align, children, window, cx),
            ValidKind::Group {
                title, children, ..
            } => {
                // The section pads its children, so they are not the
                // column's.
                let inside = self.in_detail_column(false);
                Section::new(child_id(node, "group"))
                    .title(title.clone())
                    .children(
                        children
                            .iter()
                            .map(|child| inside.node(child, Axis::Vertical, window, cx)),
                    )
                    .into_any_element()
            }
            ValidKind::Divider { .. } => match parent_axis {
                Axis::Vertical => div().w_full().h(px(HOST.divider)),
                _ => div().w(px(HOST.divider)).h(px(HOST.text_body)),
            }
            .debug_selector({
                let path = node.path().to_owned();
                move || format!("view-divider:{path}")
            })
            .flex_none()
            .bg(self.palette.border)
            .into_any_element(),
            ValidKind::Spacer { .. } => div().flex_1().into_any_element(),
            ValidKind::Text {
                content,
                style,
                tone,
                highlights,
                max_lines,
                ..
            } => {
                let path = node.path().to_owned();
                self.text(content, *style, *tone, highlights, *max_lines)
                    .debug_selector(move || format!("view-text:{path}"))
                    .into_any_element()
            }
            ValidKind::Icon {
                icon, size, tone, ..
            } => self.icon(icon.as_ref(), *size, *tone),
            ValidKind::Badge { label, tone, .. } => {
                Badge::new(child_id(node, "badge"), label.clone())
                    .tone(badge_tone(*tone))
                    .into_any_element()
            }
            ValidKind::Facts { facts, .. } => self.facts(node, facts, window, cx),
            ValidKind::Progress {
                label, fraction, ..
            } => self.progress(label, *fraction),
            ValidKind::Time {
                unix_seconds,
                style,
                ..
            } => self.time(node, "time", *unix_seconds, *style, window, cx),
            ValidKind::Scroll { child, .. } => self.scroll(node, child, window, cx),
            ValidKind::Code { text, wrap, .. } => self.code(node, text, *wrap, window, cx),
            ValidKind::Markdown { .. } => self.markdown(node),
            ValidKind::Image { source, fit, .. } => {
                self.image(node, source.as_ref(), *fit, window, cx)
            }
            // A kind of a later vocabulary level, or one the validator
            // keeps out of display content, takes no room.
            _ => div().into_any_element(),
        }
    }

    /// A stack of `children` along `axis`.
    fn stack(
        &self,
        axis: Axis,
        gap: Gap,
        align: Align,
        children: &[ValidNode<I>],
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let drawn = self.stack_children(axis, children, window, cx);
        // In the detail column a stack grows into the height the pane
        // leaves, which a wrapped code block in it fills.
        stack_layout(div(), axis, gap, align, children.iter().any(holds_image))
            .when(axis == Axis::Vertical && self.in_detail_column, |stack| {
                stack.flex_grow(1.0)
            })
            .when(axis == Axis::Vertical && self.fits_parent, |stack| {
                stack.flex_shrink(1.0).min_h_0()
            })
            .children(drawn)
            .into_any_element()
    }

    /// The children of a stack along `axis`, drawn for its layout.
    fn stack_children(
        &self,
        axis: Axis,
        children: &[ValidNode<I>],
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        // A row that holds an image somewhere below it shares its width
        // among its children: the ones on an image's path take a third each
        // and the others the rest, so the text beside a picture wraps in
        // what is left instead of running down a sliver.
        let row_with_image = axis == Axis::Horizontal && children.iter().any(holds_image);
        // Only a vertical stack keeps its children in the detail column.
        let row;
        let this = if axis == Axis::Vertical {
            self
        } else {
            row = self.in_detail_column(false);
            &row
        };
        children
            .iter()
            .map(|child| {
                let drawn = this.node(child, axis, window, cx);
                if !row_with_image {
                    drawn
                } else if holds_image(child) {
                    // At most a third of the row and 240 points, shrinking
                    // when several share a row, and at the top whatever the
                    // stack aligns: the image's box keeps its 4:3 shape.
                    div()
                        .w(relative(1.0 / 3.0))
                        .max_w(px(ROW_IMAGE_MAX_WIDTH))
                        .min_w_0()
                        .self_start()
                        .child(drawn)
                        .into_any_element()
                } else if takes_the_rest(child) {
                    div().flex_1().min_w_0().child(drawn).into_any_element()
                } else {
                    drawn
                }
            })
            .collect()
    }

    /// What `node` is drawn as inside a detail's scrolled area: the
    /// children of its vertical stack before `body_end`, one element each
    /// so the area lays them out, with the stack's gap and alignment, and
    /// from `tail_start` on the tail drawn by `tail_drawer` as one stack.
    /// Another node is its own only child. The stack has no node of its own
    /// in the accessibility tree, so nothing is lost by drawing it in two
    /// parts.
    pub(super) fn detail_parts(
        &self,
        node: &ValidNode<I>,
        split: Option<(&Drawer<'_, I>, usize, usize)>,
        window: &mut Window,
        cx: &mut App,
    ) -> DetailParts {
        let ValidKind::Stack {
            axis: Axis::Vertical,
            gap,
            align,
            children,
            ..
        } = node.kind()
        else {
            return DetailParts {
                children: vec![self.node(node, Axis::Vertical, window, cx)],
                layout: None,
                tail: None,
            };
        };
        let (body_end, tail) = match split {
            Some((tail_drawer, body_end, tail_start)) => {
                let tail = &children[tail_start.min(children.len())..];
                (
                    body_end.min(children.len()),
                    Some(tail_drawer.stack(Axis::Vertical, *gap, *align, tail, window, cx)),
                )
            }
            None => (children.len(), None),
        };
        let body = &children[..body_end];
        DetailParts {
            children: self.stack_children(Axis::Vertical, body, window, cx),
            layout: Some((*gap, *align)),
            tail,
        }
    }

    fn text(
        &self,
        content: &str,
        style: TextStyle,
        tone: Tone,
        highlights: &[u32],
        max_lines: Option<u32>,
    ) -> gpui::Div {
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
            .text_color(text_colour(tone, &self.palette))
            .when(style == TextStyle::Mono, |text| text.font_family(self.mono))
            .when(style == TextStyle::Display, |text| {
                text.font_weight(FontWeight::SEMIBOLD)
            })
            .when_some(max_lines, |text, lines| {
                text.line_clamp(usize::try_from(lines).unwrap_or(usize::MAX))
            })
            .child(text)
    }

    /// The key the state of `node` is kept under: the session's, then the
    /// node's key path. A node whose key path an earlier node took keeps
    /// its state by its place in the tree.
    fn state_id(&self, kind: &str, node: &ValidNode<I>) -> SharedString {
        let key = node.state_key().unwrap_or(node.path());
        SharedString::from(format!("view-{kind}:{}:{key}", self.state))
    }

    /// A scroll area. In the detail column it fills the height the pane
    /// leaves, as wrapped code does, and scrolls what is taller. Elsewhere
    /// it is as tall as its child up to the cap and scrolls the rest; under
    /// a parent that takes its content's height it shows the child whole.
    fn scroll(
        &self,
        node: &ValidNode<I>,
        child: &ValidNode<I>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        // What a scroll area holds is as tall as it is, so code in it does
        // not fill the pane.
        let drawn = self
            .in_detail_column(false)
            .node(child, Axis::Vertical, window, cx);
        let view = ScrollView::new(ElementId::from(self.state_id("scroll", node))).child(drawn);
        let path = node.path().to_owned();
        let area = div()
            .id(ElementId::from(self.state_id("scroll-area", node)))
            .debug_selector(move || format!("view-scroll:{path}"))
            .w_full();
        let fills = self.in_detail_column;
        let (area, view) = if fills {
            // Basis 0, so a long child does not make the detail taller than
            // its pane; the list is laid over the box as the code's is, see
            // [`Drawer::code`].
            (
                area.relative().flex_1().min_h(px(SCROLL_FLOOR)),
                view.absolute().top_0().left_0().size_full(),
            )
        } else {
            (
                area.flex().flex_col().flex_shrink(1.0).min_h_0(),
                self.cap.scroll_view(view),
            )
        };
        if !self.stops {
            return area.child(view).into_any_element();
        }
        // Focused, the area scrolls with the keys as a detail pane does.
        let (focus, scroll) = self.focus_and_scroll("scroll", node, window, cx);
        let view = view.track(&scroll);
        // The focus border lies over the area, so the area keeps its size
        // and its content its place whether it has focus or not.
        let ring = focus.is_focused(window).then(|| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .border_1()
                .border_color(self.palette.accent)
        });
        area.relative()
            .track_focus(&focus)
            .on_key_down(move |event, _, cx| {
                if scroll_by_key(&scroll, &event.keystroke) {
                    cx.stop_propagation();
                    cx.refresh_windows();
                }
            })
            .child(view)
            .children(ring)
            .into_any_element()
    }

    /// Code: as tall as its lines up to the cap. Wrapped code in the
    /// detail column grows into the height the pane leaves instead: the
    /// rows its text wraps into are known only for the rows in view, and a
    /// text that takes a few of them would sit in a strip of the pane with
    /// the rest empty. A short text then has room below it; a long one
    /// scrolls inside the pane's height, whatever that is, as it comes
    /// from the layout and not from a number worked out beforehand. Only
    /// the lines in view are laid out; the list of lines is kept across
    /// frames while the text stays the same.
    fn code(
        &self,
        node: &ValidNode<I>,
        text: &str,
        wrap: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let mut hasher = std::hash::DefaultHasher::new();
        text.hash(&mut hasher);
        wrap.hash(&mut hasher);
        let id = SharedString::from(format!(
            "{}:{:x}",
            self.state_id("code", node),
            std::hash::Hasher::finish(&hasher)
        ));
        let list = window.use_keyed_state(ElementId::from(id.clone()), cx, {
            let text = text.to_owned();
            move |_, _| code_list(id, &text, wrap)
        });
        let lines = list.read(cx).row_count();
        let path = node.path().to_owned();
        let area = div()
            .debug_selector(move || format!("view-code:{path}"))
            .w_full();
        let fills = wrap && self.in_detail_column;
        let area = if fills {
            // Basis 0, so a long text does not make the detail taller than
            // its pane; the stacks around it grow, see
            // [`Drawer::stack`]. The floor keeps a text readable under a
            // picture that takes the pane's height.
            area.relative().flex_1().min_h(px(WRAPPED_CODE_FLOOR))
        } else {
            self.cap.height(area.h(px(lines as f32 * CODE_LINE_HEIGHT)))
        };
        if self.stops
            && let Some(sink) = self.code_lists
        {
            sink.borrow_mut().push(list.clone());
        }
        let view = CodeView::new(list, cx);
        let view = if self.stops {
            let (focus, _) = self.focus_and_scroll("code", node, window, cx);
            view.focusable(&focus)
        } else {
            view
        };
        if fills {
            // The height of a grown box is no height to a percentage of its
            // child, so the list is laid over the box, which it then fills.
            return area
                .child(div().absolute().top_0().left_0().size_full().child(view))
                .into_any_element();
        }
        area.child(view).into_any_element()
    }

    /// The focus and scroll handles a node keeps by its key path, so a
    /// focused node keeps focus through the next tree.
    fn focus_and_scroll(
        &self,
        kind: &str,
        node: &ValidNode<I>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::FocusHandle, gpui::ScrollHandle) {
        let focus = window
            .use_keyed_state(
                ElementId::from(self.state_id(&format!("{kind}-focus"), node)),
                cx,
                |_, cx| cx.focus_handle().tab_stop(true),
            )
            .read(cx)
            .clone();
        let scroll = window
            .use_keyed_state(
                ElementId::from(self.state_id(&format!("{kind}-scroll"), node)),
                cx,
                |_, _| gpui::ScrollHandle::new(),
            )
            .read(cx)
            .clone();
        (focus, scroll)
    }

    /// A markdown node as the host parsed it. The host parses every one
    /// it passes, so a node without a document has nothing to draw. A link
    /// opens by its place in the document, the address the host's table
    /// holds it under.
    fn markdown(&self, node: &ValidNode<I>) -> AnyElement {
        let Some(document) = self.markdown.get(node.path()) else {
            return div().into_any_element();
        };
        let path = node.path().to_owned();
        let on_link = self.on_link.clone();
        let link_path = path.clone();
        let view = MarkdownView::new(
            ElementId::from(self.state_id("markdown", node)),
            Arc::clone(document),
            move |index, _url, window, cx| {
                if let Some(on_link) = &on_link {
                    on_link(format!("{link_path}#link{index}"), window, cx);
                    // The click was the link's: a frame around it, such as
                    // an inline view's, runs no action of its own.
                    cx.stop_propagation();
                }
            },
        );
        let view = match self.link_focus.clone() {
            Some(link_focus) => view.on_link_focus(move |_, url, _, _| {
                // The host of a link the host's parse passed; a target it
                // refused opens nothing and names no host.
                link_focus.borrow_mut().now = torchsnap_gadget_ui::link::parse(url)
                    .ok()
                    .map(|link| link.host().to_owned());
            }),
            None => view,
        };
        div()
            .debug_selector(move || format!("view-markdown:{path}"))
            .w_full()
            .child(view)
            .into_any_element()
    }

    /// An image: a box across the width at 4:3, at most as high as its parent lets it be,
    /// with the decoded picture fitted into it. While the picture is on its
    /// way the box is the loading state, which shows after the debounce; a
    /// picture that is missing or refused leaves a tinted placeholder.
    ///
    /// The decode needs the box in device pixels, which only the layout
    /// knows. The box measured in the last frame is kept for the node, so
    /// the first frame draws the loading state and asks for nothing, and the
    /// frame the box is known in asks for the decode.
    fn image(
        &self,
        node: &ValidNode<I>,
        source: Option<&ModelImageSource>,
        fit: ImageFit,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let measured =
            window.use_keyed_state(ElementId::from(self.state_id("image", node)), cx, |_, _| {
                None::<(u32, u32)>
            });
        let fit = match fit {
            ImageFit::Cover => Fit::Cover,
            // A fit of a later level draws the whole picture.
            _ => Fit::Contain,
        };
        let request = source
            .zip(*measured.read(cx))
            .map(|(source, box_px)| ImageRequest {
                source: source.clone(),
                box_px,
                fit,
            });
        let shown = request
            .as_ref()
            .and_then(|request| self.images.get(request));
        if let Some(request) = request.clone() {
            self.requests.borrow_mut().push(request);
        }
        let path = node.path().to_owned();
        let ready = matches!(shown, Some(ShownImage::Ready(_)));
        let picture = match shown {
            Some(ShownImage::Ready(picture)) => {
                let path = path.clone();
                // The picture's element is the box itself. Under the box's
                // aspect-ratio height a percentage size is indefinite, and
                // `img` then takes the shape of the picture, which for a
                // picture that is not 4:3 is not the box; an absolute child
                // has the box's definite size.
                img(ImageSource::Render(Arc::clone(picture)))
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .size_full()
                    .object_fit(match fit {
                        Fit::Cover => ObjectFit::Cover,
                        Fit::Contain => ObjectFit::Contain,
                    })
                    .debug_selector(move || format!("view-image-picture:{path}"))
                    .into_any_element()
            }
            // The picture is on its way: the box shimmers once the wait has
            // lasted the debounce, so a quick decode shows no flash.
            None if source.is_some() => {
                let path = path.clone();
                div()
                    .size_full()
                    .debug_selector(move || format!("view-image-loading:{path}"))
                    .child(Loading::block(ElementId::from(
                        self.state_id("image-loading", node),
                    )))
                    .into_any_element()
            }
            // Refused by the decode, or never in the tree: there is nothing
            // to wait for, so the tinted box stands still at once.
            Some(ShownImage::Failed) | None => {
                let path = path.clone();
                div()
                    .size_full()
                    .bg(self.palette.surface_inset)
                    .debug_selector(move || format!("view-image-placeholder:{path}"))
                    .into_any_element()
            }
        };
        let tracker = canvas(
            move |bounds, window, cx| {
                let scale = window.scale_factor();
                let box_px = (
                    (f32::from(bounds.size.width) * scale).ceil() as u32,
                    (f32::from(bounds.size.height) * scale).ceil() as u32,
                );
                if *measured.read(cx) != Some(box_px) {
                    measured.update(cx, |measured, _| *measured = Some(box_px));
                    // The box is known now; one more frame asks for the
                    // decode at it. A refresh while the frame draws would
                    // be lost, so the next frame is asked for.
                    window.request_animation_frame();
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full();
        self.cap
            .image_box(
                div()
                    .debug_selector(move || format!("view-image:{path}"))
                    .relative()
                    .w_full()
                    .aspect_ratio(IMAGE_ASPECT_RATIO),
            )
            .overflow_hidden()
            // The margins of a picture that does not fill its box.
            .when(ready, |image_box| image_box.bg(self.palette.surface_inset))
            .child(picture)
            .child(tracker)
            .into_any_element()
    }

    pub(super) fn icon(&self, icon: Option<&I>, size: IconSize, tone: Tone) -> AnyElement {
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
        node: &ValidNode<I>,
        facts: &[(String, FactValue)],
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        if self.fact_cells {
            return self.fact_cells_area(node, facts, window, cx);
        }
        let body = text_size(TextStyle::Body, &self.metrics);
        let spoken = match speech(node, self.time_source.now()) {
            Speech::Facts(spoken) if self.spoken => spoken,
            _ => Vec::new(),
        };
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
                    // A fact of a kind the host does not know yet draws
                    // nothing.
                    _ => div().into_any_element(),
                };
                let row = div()
                    .id(child_id(node, &format!("fact-row-{index}")))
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
                    .text_color(self.palette.text_primary);
                // A spoken fact is one node with its label and value; the
                // texts inside are not read again.
                match spoken.get(index) {
                    Some(said) => Accessible::labelled(Role::Label, said.clone())
                        .apply(row)
                        .into_any_element(),
                    None => row.into_any_element(),
                }
            })
            .collect();
        let path = node.path().to_owned();
        div()
            .debug_selector(move || format!("view-facts:{path}"))
            .w_full()
            .flex()
            .flex_col()
            .children(rows)
            .into_any_element()
    }

    /// The facts of a detail pane: each a small label over its value in a
    /// cell of a fixed width, the cells side by side and wrapping into
    /// rows when they do not fit the width.
    fn fact_cells_area(
        &self,
        node: &ValidNode<I>,
        facts: &[(String, FactValue)],
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let body = text_size(TextStyle::Body, &self.metrics);
        let caption = text_size(TextStyle::Caption, &self.metrics);
        let spoken = match speech(node, self.time_source.now()) {
            Speech::Facts(spoken) if self.spoken => spoken,
            _ => Vec::new(),
        };
        let path = node.path().to_owned();
        let cells: Vec<AnyElement> = facts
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
                    // A fact of a kind the host does not know yet draws
                    // nothing.
                    _ => div().into_any_element(),
                };
                let path = path.clone();
                let cell = div()
                    .id(child_id(node, &format!("fact-row-{index}")))
                    .debug_selector(move || format!("view-fact:{path}:{index}"))
                    .w(px(FACT_CELL_WIDTH))
                    .max_w_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(FACT_CELL_GAP))
                    .child(
                        div()
                            .h(caption.line_height)
                            .text_size(caption.size)
                            .line_height(caption.line_height)
                            .text_color(self.palette.text_secondary)
                            .truncate()
                            .child(SharedString::from(label.clone())),
                    )
                    .child(
                        div()
                            .h(body.line_height)
                            .text_size(body.size)
                            .line_height(body.line_height)
                            .text_color(self.palette.text_primary)
                            .child(value),
                    );
                // A spoken fact is one node with its label and value; the
                // texts inside are not read again.
                match spoken.get(index) {
                    Some(said) => Accessible::labelled(Role::Label, said.clone())
                        .apply(cell)
                        .into_any_element(),
                    None => cell.into_any_element(),
                }
            })
            .collect();
        let path = node.path().to_owned();
        div()
            .debug_selector(move || format!("view-facts:{path}"))
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap_x(px(FACT_COLUMN_GAP))
            .gap_y(px(FACT_ROW_GAP))
            .children(cells)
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
    pub(super) fn time(
        &self,
        node: &ValidNode<I>,
        part: &str,
        unix_seconds: i64,
        style: TimeStyle,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let id: ElementId = SharedString::from(format!(
            "inline-time:{}:{part}:{unix_seconds}:{style:?}",
            node.path()
        ))
        .into();
        let body = text_size(TextStyle::Body, &self.metrics);
        div()
            .min_w_0()
            .text_size(body.size)
            .line_height(body.line_height)
            .text_color(self.palette.text_primary)
            .child(time_label_entity(
                id,
                unix_seconds,
                style,
                self.time_source,
                window,
                cx,
            ))
            .into_any_element()
    }
}

/// The time label at `id`, kept across frames.
pub(super) fn time_label_entity(
    id: ElementId,
    unix_seconds: i64,
    style: TimeStyle,
    time_source: &Arc<dyn TimeSource>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Entity<TimeLabel> {
    let source = Arc::clone(time_source);
    let label_id = id.clone();
    window.use_keyed_state(id, cx, move |_, cx| {
        TimeLabel::new(label_id, unix_seconds, time_style(style), source, cx)
    })
}

/// An id for a part of `node` that needs one, unique within the view.
pub(super) fn child_id<I>(node: &ValidNode<I>, part: &str) -> ElementId {
    SharedString::from(format!("inline:{}:{part}", node.path())).into()
}
