// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `MarkdownView`: the block model as text elements.
//!
//! The view does not scroll and offers no text selection. The owner puts
//! it inside a `ScrollView` and, where the text should be copyable, next
//! to a `CopyButton`. A link calls the `on_open` callback the owner
//! passes in, so that the view stays free of the platform crate: the app
//! wires the callback to the platform `Opener`.

use crate::flex::v_flex;
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, ElementId, FocusHandle, FontStyle, FontWeight, InteractiveElement,
    InteractiveText, IntoElement, ParentElement, RenderOnce, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, StyledText, TextRun, TextStyle, UnderlineStyle, Window,
    div, px,
};
use torchsnap_markdown::{Block, Document, Inline};

use super::link_box::{link_box, scrolled_to, write_link_bounds};
use crate::a11y::{Accessible, Role};
use crate::a11y_text;
use crate::primitive::{CONTENT_FOCUS, style};
use crate::theme::{Colors, Metrics, TextMetrics, Theme};

/// What a click on a link calls: the link's place among the document's
/// links, counted from 0 in reading order, and its URL, which the parser
/// has already restricted to `http` and `https`. Two links to one URL
/// keep apart by their place.
pub type OpenLink = Rc<dyn Fn(usize, &str, &mut Window, &mut App)>;

/// Told the first link's index and the focus handles of one text element's
/// links.
type LinkHandles = Rc<dyn Fn(usize, &[FocusHandle])>;

/// Width of the marker column of a list item. Nested lists indent by it.
const MARKER_WIDTH: f32 = 20.0;

/// The flattened text of a run of inlines with the runs that style it
/// and the byte range of each link.
#[derive(Debug)]
pub(crate) struct StyledInlines {
    pub text: String,
    pub runs: Vec<TextRun>,
    pub links: Vec<(Range<usize>, String)>,
    /// The index in `runs` of each link's run.
    pub link_runs: Vec<usize>,
}

/// Joins `inlines` into one string and styles each part on top of `base`.
/// Inter ships only Regular and SemiBold, so bold maps to SemiBold.
pub(crate) fn style_inlines(
    inlines: &[Inline],
    base: &TextStyle,
    mono_family: &'static str,
    colors: &Colors,
) -> StyledInlines {
    let mut out = StyledInlines {
        text: String::new(),
        runs: Vec::new(),
        links: Vec::new(),
        link_runs: Vec::new(),
    };
    for inline in inlines {
        let mut run = base.to_run(inline.text.len());
        if inline.bold {
            run.font.weight = FontWeight::SEMIBOLD;
        }
        if inline.italic {
            run.font.style = FontStyle::Italic;
        }
        if inline.code {
            run.font.family = mono_family.into();
            run.background_color = Some(colors.surface_subtle);
        }
        if let Some(url) = &inline.link {
            run.color = colors.accent_text;
            run.underline = Some(UnderlineStyle {
                thickness: px(1.),
                color: Some(colors.accent_text),
                wavy: false,
            });
            let start = out.text.len();
            out.links
                .push((start..start + inline.text.len(), url.clone()));
            out.link_runs.push(out.runs.len());
        }
        out.text.push_str(&inline.text);
        out.runs.push(run);
    }
    out
}

/// The marker in front of list item `index` (counted from 0).
pub(crate) fn list_marker(start: Option<u64>, index: usize) -> String {
    match start {
        Some(start) => format!("{}.", start + index as u64),
        None => "\u{2022}".to_string(),
    }
}

#[derive(IntoElement)]
pub struct MarkdownView {
    id: ElementId,
    document: Arc<Document>,
    on_open: OpenLink,
    on_handles: Option<LinkHandles>,
    label: Option<SharedString>,
    scroll: Option<ScrollHandle>,
    link_stops: bool,
}

impl MarkdownView {
    pub fn new(
        id: impl Into<ElementId>,
        document: Arc<Document>,
        on_open: impl Fn(usize, &str, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            document,
            on_open: Rc::new(on_open),
            on_handles: None,
            label: None,
            scroll: None,
            link_stops: true,
        }
    }

    /// Whether Tab stops at the links, as it does by default. Without, a
    /// link is opened by a click or by assistive technology only, such as
    /// a link in a row of a list, whose list is the stop.
    #[must_use]
    pub fn link_stops(mut self, stops: bool) -> Self {
        self.link_stops = stops;
        self
    }

    /// Runs for every text element that holds links, in every frame, with
    /// the index in reading order of its first link and the focus handles
    /// of its links, so the owner can ask which of them has focus.
    #[must_use]
    pub fn on_link_handles(mut self, on_handles: impl Fn(usize, &[FocusHandle]) + 'static) -> Self {
        self.on_handles = Some(Rc::new(on_handles));
        self
    }

    /// Makes the text a document named `label` for assistive technology,
    /// such as the version the notes are for.
    #[must_use]
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The scroll handle of the `ScrollView` the text sits in. A link that
    /// takes focus and is not fully in view scrolls its line to the top
    /// through it.
    #[must_use]
    pub fn scroll(mut self, handle: &ScrollHandle) -> Self {
        self.scroll = Some(handle.clone());
        self
    }
}

/// A link is a link node named by its text.
fn link_accessible(text: &str) -> Accessible {
    Accessible::labelled(Role::Link, text.to_owned())
}

/// Marks link `index` of `styled` as the one that has keyboard focus,
/// with a tint and a thicker underline. The focus ring of other controls
/// is a box, which a link that wraps over two lines cannot have.
fn highlight_link(styled: &mut StyledInlines, index: usize, colors: &Colors) {
    let run = &mut styled.runs[styled.link_runs[index]];
    run.background_color = Some(style::tint(colors.accent, 0.2));
    run.underline = Some(UnderlineStyle {
        thickness: px(2.),
        color: Some(colors.accent_text),
        wavy: false,
    });
}

/// The text of `inlines` without styling, as a reader says it.
fn flat_text(inlines: &[Inline]) -> String {
    inlines.iter().map(|inline| inline.text.as_str()).collect()
}

/// A run of text without a link. GPUI's `StyledText` carries no node, so
/// the wrapper holds the text as the value of a label, as `gpui::Text`
/// does for unstyled strings.
fn plain_text_accessible(text: &str) -> Accessible {
    Accessible::new(Role::Label).valued(text.to_owned())
}

/// A code block is one node named by its source.
fn code_accessible(code: &str) -> Accessible {
    Accessible::labelled(Role::Code, code.to_owned())
}

/// What the links of one text element keep between frames.
#[derive(Default)]
struct LinkStops {
    /// One focus handle per link, in reading order.
    handles: Vec<FocusHandle>,
    /// The link that had focus in the last frame.
    focused: Option<usize>,
}

/// What every block needs while it is built.
struct Build {
    id: ElementId,
    theme: Theme,
    base: TextStyle,
    on_open: OpenLink,
    on_handles: Option<LinkHandles>,
    scroll: Option<ScrollHandle>,
    link_stops: bool,
    /// Numbers every element that needs an id of its own, so that ids stay
    /// unique within one view.
    next: Cell<usize>,
    /// The place of the next link in the document, in reading order.
    next_link: Cell<usize>,
}

impl Build {
    fn number(&self) -> usize {
        let n = self.next.get();
        self.next.set(n + 1);
        n
    }

    fn node_id(&self, kind: &str) -> ElementId {
        (self.id.clone(), format!("{kind}-{}", self.number())).into()
    }

    fn blocks(&self, blocks: &[Block], window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        blocks
            .iter()
            .map(|block| self.block(block, window, cx))
            .collect()
    }

    fn block(&self, block: &Block, window: &mut Window, cx: &mut App) -> AnyElement {
        let metrics = &self.theme.metrics;
        match block {
            Block::Heading { level, inlines } => {
                let size = match level {
                    1 | 2 => metrics.text_xl,
                    3 => metrics.text_lg,
                    _ => metrics.text_base,
                };
                let mut base = self.base.clone();
                base.font_weight = FontWeight::SEMIBOLD;
                a11y_text::heading_node(
                    self.node_id("heading"),
                    usize::from(*level),
                    flat_text(inlines),
                )
                .debug_selector(|| "markdown-heading".into())
                .child(self.text(inlines, size, base, false, window, cx))
                .into_any_element()
            }
            Block::Paragraph(inlines) => div()
                .debug_selector(|| "markdown-paragraph".into())
                .child(self.text(
                    inlines,
                    metrics.text_base,
                    self.base.clone(),
                    true,
                    window,
                    cx,
                ))
                .into_any_element(),
            Block::List { start, items } => Accessible::new(Role::List)
                .apply(div().id(self.node_id("list")))
                .flex()
                .flex_col()
                .gap(Metrics::space(1.))
                .children(items.iter().enumerate().map(|(index, item)| {
                    Accessible::new(Role::ListItem)
                        .apply(div().id(self.node_id("item")))
                        .flex()
                        .items_start()
                        .child(
                            div()
                                .debug_selector(|| "markdown-list-marker".into())
                                .w(px(MARKER_WIDTH))
                                .flex_none()
                                .text_size(metrics.text_base.size)
                                .line_height(metrics.text_base.line_height)
                                .text_color(self.theme.colors.text_secondary)
                                .child(list_marker(*start, index)),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(Metrics::space(1.))
                                .children(self.blocks(item, window, cx)),
                        )
                }))
                .into_any_element(),
            Block::CodeBlock(code) => code_accessible(code)
                .apply(div().id(self.node_id("code")))
                .debug_selector(|| "markdown-code-block".into())
                .p(Metrics::space(2.))
                .rounded(metrics.radius_md)
                .bg(self.theme.colors.surface_subtle)
                .font_family(self.theme.fonts.mono)
                .text_size(metrics.text_sm.size)
                .line_height(metrics.text_sm.line_height)
                .child(SharedString::from(code.clone()))
                .into_any_element(),
        }
    }

    /// One wrapped text element. It becomes interactive only when the
    /// text holds a link, so plain paragraphs carry no click handling.
    ///
    /// A link is clicked with the pointer through the text itself. For the
    /// keyboard each link also gets a focusable node, in reading order, that
    /// opens it on Enter or Space and that Tab stops at unless the view
    /// takes no link stops. The node has no size in the layout and
    /// takes the box of the link's text for assistive technology. The text
    /// shows which link has focus. `expose` makes a run of plain text a
    /// node of its own; a heading passes false as its own node already
    /// names the text.
    fn text(
        &self,
        inlines: &[Inline],
        size: TextMetrics,
        mut base: TextStyle,
        expose: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        base.font_size = size.size.into();
        base.line_height = size.line_height.into();
        let mut styled = style_inlines(inlines, &base, self.theme.fonts.mono, &self.theme.colors);
        if styled.links.is_empty() {
            let StyledInlines { text, runs, .. } = styled;
            let plain = div()
                .text_size(size.size)
                .line_height(size.line_height)
                .child(StyledText::new(SharedString::from(text.clone())).with_runs(runs));
            if !expose {
                return plain.into_any_element();
            }
            return plain_text_accessible(&text)
                .apply(plain.id(self.node_id("plain")))
                .into_any_element();
        }

        let n = self.number();
        // Blocks are built in reading order, so the links of this text
        // follow every link built before it.
        let first_link = self.next_link.get();
        self.next_link.set(first_link + styled.links.len());
        let stops = window.use_keyed_state((self.id.clone(), format!("links-{n}")), cx, |_, _| {
            LinkStops::default()
        });
        let handles = stops.update(cx, |stops, cx| {
            while stops.handles.len() < styled.links.len() {
                stops.handles.push(cx.focus_handle());
            }
            stops.handles[..styled.links.len()].to_vec()
        });

        // A click or a tap that focuses a link needs no mark: the pointer
        // shows where it is. Only keyboard focus is shown.
        let focused_any = handles.iter().position(|handle| handle.is_focused(window));
        let focused = focused_any.filter(|_| window.last_input_was_keyboard());
        // Assistive technology focuses a link without a key press, so the
        // scroll follows every change of focus, whatever the input was.
        let arrived = stops.update(cx, |stops, _| {
            focused_any.is_some()
                && std::mem::replace(&mut stops.focused, focused_any) != focused_any
        });
        if let Some(index) = focused {
            highlight_link(&mut styled, index, &self.theme.colors);
        }
        if focused_any.is_none() {
            stops.update(cx, |stops, _| stops.focused = None);
        }

        let StyledInlines {
            text, runs, links, ..
        } = styled;
        if let Some(on_handles) = &self.on_handles {
            on_handles(first_link, &handles);
        }
        let text = SharedString::from(text);
        let styled_text = StyledText::new(text.clone()).with_runs(runs);
        // The layout is shared with the text element, which fills it while
        // the frame is prepainted: the nodes below read it after that, and
        // so does the scroll that runs after the frame.
        let layout = styled_text.layout().clone();
        if let (Some(index), true, Some(scroll)) = (focused_any, arrived, self.scroll.clone()) {
            let (layout, text, range) = (layout.clone(), text.clone(), links[index].0.clone());
            window.on_next_frame(move |_, _| {
                if let Some(link) = link_box(&layout, &text, &range) {
                    scroll.set_offset(scrolled_to(scroll.offset(), scroll.bounds(), link));
                }
            });
        }
        let scale = window.scale_factor();
        let nodes: Vec<_> = links
            .iter()
            .zip(&handles)
            .enumerate()
            .map(|(index, ((range, url), handle))| {
                let (on_open, url) = (self.on_open.clone(), url.clone());
                let (layout, text, range) = (layout.clone(), text.clone(), range.clone());
                let node_text = text[range.clone()].to_owned();
                let (on_action, action_url) = (on_open.clone(), url.clone());
                // The node has no size in the layout. Assistive technology
                // gets the box of the link's text instead, and a click it
                // sends opens the link, as the layout bounds would aim at
                // the block's top left corner.
                link_accessible(&node_text)
                    .apply_with_children(
                        div().id((self.id.clone(), format!("link-{n}-{index}"))),
                        move |builder| {
                            write_link_bounds(builder.parent_node(), &layout, &text, &range, scale);
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_0()
                    .track_focus(&handle.clone().tab_stop(self.link_stops))
                    .key_context(CONTENT_FOCUS)
                    .focusable()
                    .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                        on_action(first_link + index, &action_url, window, cx);
                    })
                    .on_click(move |_, window, cx| on_open(first_link + index, &url, window, cx))
            })
            .collect();
        let (ranges, urls): (Vec<_>, Vec<_>) = links.into_iter().unzip();
        let on_open = self.on_open.clone();
        let body = InteractiveText::new((self.id.clone(), format!("text-{n}")), styled_text)
            .on_click(ranges, move |index, window, cx| {
                on_open(first_link + index, &urls[index], window, cx);
            });
        div()
            .id((self.id.clone(), format!("block-{n}")))
            .text_size(size.size)
            .line_height(size.line_height)
            .relative()
            .child(body)
            .children(nodes)
            .into_any_element()
    }
}

impl RenderOnce for MarkdownView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(cx);
        let mut base = window.text_style();
        base.font_family = theme.fonts.sans.into();
        base.color = theme.colors.text;
        let build = Build {
            id: self.id.clone(),
            theme,
            base,
            on_open: self.on_open,
            on_handles: self.on_handles,
            scroll: self.scroll,
            link_stops: self.link_stops,
            next: Cell::new(0),
            next_link: Cell::new(0),
        };
        let blocks = build.blocks(&self.document.blocks, window, cx);
        let document = div()
            .id(self.id)
            .flex()
            .flex_col()
            .gap(Metrics::space(2.))
            .text_color(theme.colors.text)
            .font_family(theme.fonts.sans);
        let document = match &self.label {
            Some(label) => Accessible::labelled(Role::Document, label.clone()).apply(document),
            None => document,
        };
        document.children(blocks)
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
