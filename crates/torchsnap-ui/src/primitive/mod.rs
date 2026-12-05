// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The GPUI backend of the layout primitives: [`GpuiUi`] builds each
//! primitive of `torchsnap_ui_kit` as GPUI elements, with the look taken
//! from the theme.
//!
//! A backend builds a tree from its leaves up, but a primitive's look
//! depends on the state of the nearest actionable above it, which is known
//! only once that actionable is built. So a node is deferred: [`Built`]
//! holds a function that makes the element once its parent hands it the
//! [`Scope`] it stands in.
//!
//! What only the owner of the tree knows comes from a [`TreeOwner`]:
//! running a command, which entries are selected, the pixels of an image,
//! the time.

mod collection;
pub mod style;

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnimationExt, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement,
    RenderImage, RenderOnce, SharedString, StatefulInteractiveElement, Styled, StyledImage,
    StyledText, Window, div, img, px, svg,
};
use torchsnap_ui_kit::primitives::{
    ActionableProps, AnimateProps, DivProps, IconProps, ImageProps, ImageSource, MarkdownProps,
    OverlayProps, TabgroupProps, TextProps, TimeProps, VirtualGridProps, VirtualListProps,
};
use torchsnap_ui_kit::tokens::{Animation, Look, OverflowMode, States, Style, TimeStyle, Tone};
use torchsnap_ui_kit::{Icon, Size, Ui};

use crate::assets::{HeroIconAssets, hero_icon_path};
use crate::controls::time_label::{self, Now};
use crate::theme::Theme;

// =========================================================
// Deferred nodes and their scope
// =========================================================

/// What a primitive's look depends on: the state of the nearest
/// actionable above it.
#[derive(Debug, Clone, Default)]
pub struct Scope {
    /// The GPUI group of that actionable, which its hover and pressed
    /// looks key on: GPUI tracks the pointer, so they are no flag here.
    group: Option<SharedString>,
    state: ActionableState,
    /// Set inside an `animate` that spins: the icon below turns, keyed by
    /// the animation's element id. GPUI rotates only SVG, so the icon
    /// applies it, not the `animate`.
    spin: Option<ElementId>,
}

/// One cycle of a `pulse` and of a `slide`, as long as a sweep of the
/// loading shimmer.
const PULSE_PERIOD: Duration = Duration::from_millis(1400);

/// One turn of a spinning icon.
const SPIN_PERIOD: Duration = Duration::from_millis(1000);

/// The part of its parent's width a sliding child starts left of the
/// parent at, so it enters from outside.
const SLIDE_LEAD: f32 = 0.4;

/// The state of an actionable that its owner decides.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ActionableState {
    pub selected: bool,
    pub focused: bool,
    pub disabled: bool,
}

type Make = Rc<dyn Fn(&Scope, &mut Window, &mut App) -> AnyElement>;

/// A primitive built by [`GpuiUi`], made into its element by its parent.
/// A tree's root is an element itself and stands in no actionable. It can
/// be made more than once, as a virtual list's placeholder is for every
/// row it stands in for.
#[derive(IntoElement, Clone)]
pub struct Built(Make);

impl RenderOnce for Built {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.element(&Scope::default(), window, cx)
    }
}

impl Built {
    fn new(make: impl Fn(&Scope, &mut Window, &mut App) -> AnyElement + 'static) -> Self {
        Self(Rc::new(make))
    }

    fn element(&self, scope: &Scope, window: &mut Window, cx: &mut App) -> AnyElement {
        (self.0)(scope, window, cx)
    }
}

fn elements(nodes: &[Built], scope: &Scope, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    nodes
        .iter()
        .map(|node| node.element(scope, window, cx))
        .collect()
}

// =========================================================
// The owner's side
// =========================================================

/// What the owner of a tree provides to its primitives.
pub trait TreeOwner<A> {
    /// Runs the command of an actionable or of a closed overlay.
    fn run(&self, command: &A, window: &mut Window, cx: &mut App);

    /// The state of the actionable keyed `key`.
    fn actionable_state(&self, key: &str) -> ActionableState;

    /// The pixels of an image, once they are loaded.
    fn image(&self, source: &ImageSource) -> Option<Arc<RenderImage>>;

    /// The pixels of an icon that is a picture rather than a Heroicon or
    /// an emoji, once they are loaded.
    fn icon_image(&self, icon: &Icon) -> Option<Arc<RenderImage>>;

    /// Opens the target of a link in a `markdown`.
    fn open_link(&self, url: &str, window: &mut Window, cx: &mut App);

    /// The present, for a `time`.
    fn now(&self) -> Now;
}

/// The GPUI backend of [`Ui`].
pub struct GpuiUi<A> {
    owner: Rc<dyn TreeOwner<A>>,
    /// Names the elements of primitives without a key, in build order, so
    /// each one is unique within the tree.
    next_id: usize,
}

impl<A> GpuiUi<A> {
    pub fn new(owner: Rc<dyn TreeOwner<A>>) -> Self {
        Self { owner, next_id: 0 }
    }

    fn unique_id(&mut self, kind: &'static str) -> ElementId {
        self.next_id += 1;
        ElementId::NamedInteger(kind.into(), self.next_id as u64)
    }
}

// =========================================================
// State-dependent looks
// =========================================================

/// The base value and, for each state the scope is in, its replacement.
/// Disabled goes before selected and focused, and pressed and hover come
/// from GPUI's pointer tracking on top.
fn in_state<T: Copy>(base: T, states: &States<T>, scope: &Scope) -> T {
    let state = scope.state;
    let pick = |on: bool, value: Option<T>| value.filter(|_| on);
    pick(state.disabled, states.disabled)
        .or(pick(state.focused, states.focused))
        .or(pick(state.selected, states.selected))
        .unwrap_or(base)
}

/// `deviation` on top of `base`: what the deviation sets replaces, the
/// rest of the base stays, as GPUI's hover and active styles refine.
fn merged(base: Style, deviation: Style) -> Style {
    let (base_border, border) = (base.border, deviation.border);
    Style {
        fill: deviation.fill.or(base.fill),
        border: torchsnap_ui_kit::Edges {
            top: border.top.or(base_border.top),
            right: border.right.or(base_border.right),
            bottom: border.bottom.or(base_border.bottom),
            left: border.left.or(base_border.left),
        },
        radius: deviation.radius.or(base.radius),
    }
}

/// A `div`'s look in the owner's state: the base with the selected, then
/// the focused, then the disabled deviation on top, so disabled wins.
fn look_in(look: &Look, state: ActionableState) -> Style {
    [
        (state.selected, look.selected),
        (state.focused, look.focused),
        (state.disabled, look.disabled),
    ]
    .into_iter()
    .filter_map(|(on, deviation)| deviation.filter(|_| on))
    .fold(look.base, merged)
}

/// The style refinement of `deviation` on top of what an element has, for
/// GPUI's hover and active styles.
fn refinement(
    deviation: Style,
    theme: &Theme,
) -> impl FnOnce(gpui::StyleRefinement) -> gpui::StyleRefinement + use<> {
    let palette = theme.colors;
    let metrics = theme.metrics;
    move |refinement| {
        let mut target = div();
        *target.style() = refinement;
        let mut target = style::apply_style(target, &deviation, &palette, &metrics);
        target.style().clone()
    }
}

/// A `div`'s look in the scope's state, with the hover look keyed to the
/// scope's group. The pressed look needs a stateful element, see
/// [`apply_pressed`].
fn apply_look(element: Div, look: &Look, scope: &Scope, theme: &Theme) -> Div {
    let style = look_in(look, scope.state);
    let element = style::apply_style(element, &style, &theme.colors, &theme.metrics);
    match (&scope.group, look.hover) {
        (Some(group), Some(hover)) => element.group_hover(group.clone(), refinement(hover, theme)),
        _ => element,
    }
}

/// The pressed look of a `div`, keyed to the scope's group.
fn apply_pressed(
    element: gpui::Stateful<Div>,
    look: &Look,
    scope: &Scope,
    theme: &Theme,
) -> gpui::Stateful<Div> {
    match (&scope.group, look.pressed) {
        (Some(group), Some(pressed)) => {
            element.group_active(group.clone(), refinement(pressed, theme))
        }
        _ => element,
    }
}

fn tone_in(tone: Tone, tones: &States<Tone>, scope: &Scope) -> Tone {
    in_state(tone, tones, scope)
}

// =========================================================
// The primitives
// =========================================================

impl<A: Clone + 'static> Ui for GpuiUi<A> {
    type Node = Built;
    type Action = A;

    fn div(&mut self, props: DivProps<Built>) -> Built {
        let id: ElementId = match &props.key {
            Some(key) => ElementId::Name(key.clone().into()),
            None => self.unique_id("div"),
        };
        Built::new(move |scope, window, cx| {
            let props = props.clone();
            let id = id.clone();
            let theme = Theme::of(cx);
            let element = style::apply_layout(div(), &props.layout);
            let element = style::apply_sizing(element, &props.sizing);
            let mut element = apply_look(element, &props.look, scope, &theme);
            if let Some(key) = &props.key {
                let key = key.clone();
                element = element.debug_selector(move || key);
            }
            let overflow = props.overflow;
            let clip_x = overflow.x == OverflowMode::Clip;
            let clip_y = overflow.y == OverflowMode::Clip;
            let element = match (clip_x, clip_y) {
                (true, true) => element.overflow_hidden(),
                (true, false) => element.overflow_x_hidden(),
                (false, true) => element.overflow_y_hidden(),
                (false, false) => element,
            };
            let stateful =
                overflow.scrolls() || (scope.group.is_some() && props.look.pressed.is_some());
            if !stateful {
                let children = elements(&props.children, scope, window, cx);
                return element.children(children).into_any_element();
            }
            if !overflow.scrolls() {
                let element = apply_pressed(element.id(id), &props.look, scope, &theme);
                let children = elements(&props.children, scope, window, cx);
                return element.children(children).into_any_element();
            }
            // A scroll container may shrink below its content, which is
            // what makes it scroll inside a parent of limited size, unless
            // the author sets a minimum of their own.
            // TODO: the scrollbar of `ScrollView`, and the offset kept by
            // the node's key path (step 1.5 of the plan).
            let mut element = element;
            if props.sizing.min.width == Size::Auto {
                element = element.min_w_0();
            }
            if props.sizing.min.height == Size::Auto {
                element = element.min_h_0();
            }
            let element = apply_pressed(element.id(id), &props.look, scope, &theme);
            let element = match (overflow.x, overflow.y) {
                (OverflowMode::Scroll, OverflowMode::Scroll) => element.overflow_scroll(),
                (OverflowMode::Scroll, _) => element.overflow_x_scroll(),
                _ => element.overflow_y_scroll(),
            };
            let children = elements(&props.children, scope, window, cx);
            element.children(children).into_any_element()
        })
    }

    fn text(&mut self, props: TextProps) -> Built {
        Built::new(move |scope, _, cx| {
            let props = props.clone();
            let theme = Theme::of(cx);
            let tone = tone_in(props.tone, &props.tone_in, scope);
            let colour = style::text_colour(tone, &theme.colors);
            let element = style::text_style(
                div(),
                props.size,
                props.weight,
                props.family,
                colour,
                &theme,
            );
            let element = match props.max_lines {
                Some(lines) => element.line_clamp(usize::from(lines)).text_ellipsis(),
                None => element,
            };
            let text = SharedString::from(props.text);
            if props.highlights.is_empty() {
                return element.child(text).into_any_element();
            }
            // The look of a match in a list row's title.
            let highlight = gpui::HighlightStyle {
                color: Some(Theme::of(cx).colors.accent),
                font_weight: Some(gpui::FontWeight::SEMIBOLD),
                ..Default::default()
            };
            let ranges = highlight_ranges(&text, &props.highlights);
            element
                .child(
                    StyledText::new(text)
                        .with_highlights(ranges.into_iter().map(|range| (range, highlight))),
                )
                .into_any_element()
        })
    }

    fn time(&mut self, props: TimeProps) -> Built {
        let owner = self.owner.clone();
        let id = self.unique_id("time");
        Built::new(move |scope, window, cx| {
            let props = props.clone();
            let owner = owner.clone();
            let theme = Theme::of(cx);
            let tone = tone_in(props.tone, &props.tone_in, scope);
            let colour = style::text_colour(tone, &theme.colors);
            let frame = style::text_style(
                div(),
                props.size,
                props.weight,
                props.family,
                colour,
                &theme,
            );
            let style = match props.style {
                TimeStyle::Relative => time_label::TimeStyle::Relative,
                TimeStyle::Date => time_label::TimeStyle::Date,
                TimeStyle::DateTime => time_label::TimeStyle::DateTime,
            };
            if style != time_label::TimeStyle::Relative {
                let written = time_label::format_time(style, props.unix_seconds, owner.now());
                return frame.child(written).into_any_element();
            }
            // A relative time ages, so it is a view of its own that redraws
            // every minute while it is drawn.
            let now: Rc<dyn Fn() -> Now> = Rc::new(move || owner.now());
            let label =
                window.use_keyed_state(id.clone(), cx, |_, cx| LiveTime::new(now.clone(), cx));
            label.update(cx, |label, _| {
                label.unix_seconds = props.unix_seconds;
                label.now = now;
            });
            frame.child(label).into_any_element()
        })
    }

    fn icon(&mut self, props: IconProps) -> Built {
        let owner = self.owner.clone();
        Built::new(move |scope, _, cx| {
            let props = props.clone();
            let owner = owner.clone();
            let theme = Theme::of(cx);
            let side = px(style::icon_side(props.size));
            let tone = tone_in(props.tone, &props.tone_in, scope);
            let colour = style::tone_colour(tone, &theme.colors);
            let frame = div()
                .flex_none()
                .size(side)
                .flex()
                .items_center()
                .justify_center();
            let picture: AnyElement = match &props.icon {
                Icon::HeroIcon(name) => {
                    let glyph = svg()
                        .path(hero_icon_path(&HeroIconAssets, name))
                        .size(side)
                        .text_color(colour);
                    match scope.spin.clone() {
                        None => glyph.into_any_element(),
                        Some(id) => glyph
                            .with_animation(
                                id,
                                gpui::Animation::new(SPIN_PERIOD).repeat(),
                                |glyph, turn| {
                                    glyph.with_transformation(gpui::Transformation::rotate(
                                        gpui::percentage(turn),
                                    ))
                                },
                            )
                            .into_any_element(),
                    }
                }
                // An emoji takes 80 % of its box, as a list row's does.
                Icon::Emoji(emoji) => div()
                    .text_size(side * 0.8)
                    .child(SharedString::from(emoji.clone()))
                    .into_any_element(),
                other => match owner.icon_image(other) {
                    Some(image) => img(image).size(side).into_any_element(),
                    None => div().size(side).into_any_element(),
                },
            };
            frame.child(picture).into_any_element()
        })
    }

    fn image(&mut self, props: ImageProps) -> Built {
        let owner = self.owner.clone();
        Built::new(move |_, _, _| {
            let props = props.clone();
            let owner = owner.clone();
            let fit = match props.fit {
                torchsnap_ui_kit::tokens::ImageFit::Contain => gpui::ObjectFit::Contain,
                torchsnap_ui_kit::tokens::ImageFit::Cover => gpui::ObjectFit::Cover,
            };
            match owner.image(&props.source) {
                Some(image) => img(image).size_full().object_fit(fit).into_any_element(),
                None => div().size_full().into_any_element(),
            }
        })
    }

    fn markdown(&mut self, props: MarkdownProps) -> Built {
        let owner = self.owner.clone();
        let id = self.unique_id("markdown");
        Built::new(move |_, _, _| {
            let props = props.clone();
            let id = id.clone();
            let owner = owner.clone();
            let document = Arc::new(torchsnap_markdown::parse(&props.source));
            crate::markdown::view::MarkdownView::new(id, document, move |_, url, window, cx| {
                owner.open_link(url, window, cx)
            })
            .into_any_element()
        })
    }

    fn virtual_list(&mut self, props: VirtualListProps<Built>) -> Built {
        Built::new(move |scope, _, _| {
            let props = props.clone();
            collection::Collection {
                total: props.total.unwrap_or(props.rows.len() as u32),
                key: props.key,
                shape: collection::Shape::List {
                    row_height: props.row_height,
                },
                header_height: props.section_height.unwrap_or(props.row_height),
                offset: props.offset,
                items: props.rows,
                sections: props.sections,
                placeholder: props.placeholder,
                scope: scope.clone(),
            }
            .into_any_element()
        })
    }

    fn virtual_grid(&mut self, props: VirtualGridProps<Built>) -> Built {
        Built::new(move |scope, _, _| {
            let props = props.clone();
            collection::Collection {
                total: props.total.unwrap_or(props.cells.len() as u32),
                key: props.key,
                shape: collection::Shape::Grid {
                    min_cell_width: props.min_cell_width,
                    aspect: props.aspect,
                },
                header_height: props.section_height.unwrap_or(props.min_cell_width),
                offset: props.offset,
                items: props.cells,
                sections: props.sections,
                placeholder: props.placeholder,
                scope: scope.clone(),
            }
            .into_any_element()
        })
    }

    fn actionable(&mut self, props: ActionableProps<A, Built>) -> Built {
        let owner = self.owner.clone();
        Built::new(move |_, window, cx| {
            let props = props.clone();
            let owner = owner.clone();
            let mut state = owner.actionable_state(&props.key);
            state.disabled |= props.disabled;
            let group: SharedString = format!("actionable:{}", props.key).into();
            let inner = Scope {
                group: Some(group.clone()),
                state,
                spin: None,
            };
            let child = props.child.element(&inner, window, cx);
            let selector = props.key.clone();
            let mut element = div()
                .group(group)
                .debug_selector(move || selector)
                .id(ElementId::Name(props.key.clone().into()))
                .child(child);
            if let (false, Some(primary)) = (state.disabled, props.actions.primary.clone()) {
                element = element.on_click(move |_, window, cx| {
                    owner.run(&primary.command, window, cx);
                });
            }
            element.into_any_element()
        })
    }

    fn tabgroup(&mut self, props: TabgroupProps<Built>) -> Built {
        // The tab stops are collected from the tree while it is drawn
        // (step 1.6 of the plan); the group draws as its child.
        Built::new(move |scope, window, cx| {
            let props = props.clone();
            props.child.element(scope, window, cx)
        })
    }

    fn overlay(&mut self, props: OverlayProps<A, Built>) -> Built {
        // TODO: focus kept inside and Escape sending `dismiss`, with the
        // tab stops of step 1.6; the dialog frame is a shared component.
        Built::new(move |scope, window, cx| {
            let props = props.clone();
            let scrim = Theme::of(cx).colors.modal_scrim;
            let child = props.child.element(scope, window, cx);
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(scrim)
                .child(child)
                .into_any_element()
        })
    }

    fn animate(&mut self, props: AnimateProps<Built>) -> Built {
        let id = self.unique_id("animate");
        Built::new(move |scope, window, cx| {
            let props = props.clone();
            let id = id.clone();
            let still = Theme::of(cx).reduce_motion;
            match props.animation {
                Animation::Spin => {
                    let inner = Scope {
                        spin: (!still).then_some(id),
                        ..scope.clone()
                    };
                    props.child.element(&inner, window, cx)
                }
                _ if still => props.child.element(scope, window, cx),
                Animation::Pulse => {
                    let child = props.child.element(scope, window, cx);
                    div()
                        .child(child)
                        .with_animation(
                            id,
                            gpui::Animation::new(PULSE_PERIOD)
                                .repeat()
                                .with_easing(gpui::pulsating_between(0.4, 1.0)),
                            |element, opacity| element.opacity(opacity),
                        )
                        .into_any_element()
                }
                Animation::Slide => {
                    let child = props.child.element(scope, window, cx);
                    let mover = div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .child(child)
                        .with_animation(
                            id,
                            gpui::Animation::new(PULSE_PERIOD).repeat(),
                            |element, progress| {
                                element.left(gpui::relative(slide_offset(progress)))
                            },
                        );
                    div()
                        .relative()
                        .size_full()
                        .overflow_hidden()
                        .child(mover)
                        .into_any_element()
                }
            }
        })
    }
}

/// A relative time that redraws every [`TICK`] while it is drawn, read
/// from the host's clock and the value of the latest tree.
struct LiveTime {
    unix_seconds: i64,
    now: Rc<dyn Fn() -> Now>,
    /// Dropped with the label, and the timer with it.
    _tick: gpui::Task<()>,
}

/// How often a relative time redraws: the finest step it writes is a
/// minute.
const TICK: Duration = Duration::from_secs(60);

impl LiveTime {
    fn new(now: Rc<dyn Fn() -> Now>, cx: &mut gpui::Context<Self>) -> Self {
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self {
            unix_seconds: 0,
            now,
            _tick: tick,
        }
    }
}

impl LiveTime {
    fn text(&self) -> String {
        time_label::format_time(
            time_label::TimeStyle::Relative,
            self.unix_seconds,
            (self.now)(),
        )
    }
}

impl gpui::Render for LiveTime {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        self.text()
    }
}

/// Where a sliding child's left edge stands at `progress` of a cycle, as
/// a share of its parent's width: from [`SLIDE_LEAD`] left of the parent
/// to its right edge.
fn slide_offset(progress: f32) -> f32 {
    -SLIDE_LEAD + (1.0 + SLIDE_LEAD) * progress
}

/// The byte ranges of `text` that the UTF-16 code unit offsets
/// `highlights` fall in, one range per highlighted character.
fn highlight_ranges(text: &str, highlights: &[u32]) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut unit = 0u32;
    for (start, character) in text.char_indices() {
        let width = character.len_utf16() as u32;
        if highlights
            .iter()
            .any(|offset| (unit..unit + width).contains(offset))
        {
            ranges.push(start..start + character.len_utf8());
        }
        unit += width;
    }
    ranges
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
