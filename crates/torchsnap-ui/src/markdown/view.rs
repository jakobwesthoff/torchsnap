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
use crate::theme::{Colors, Metrics, TextSize, Theme};

/// What a click on a link calls: the link's place among the document's
/// links, counted from 0 in reading order, and its URL, which the parser
/// has already restricted to `http` and `https`. Two links to one URL
/// keep apart by their place.
pub type OpenLink = Rc<dyn Fn(usize, &str, &mut Window, &mut App)>;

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
            run.background_color = Some(colors.surface_inset);
        }
        if let Some(url) = &inline.link {
            run.color = colors.accent;
            run.underline = Some(UnderlineStyle {
                thickness: px(1.),
                color: Some(colors.accent),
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
    on_focus: Option<OpenLink>,
    label: Option<SharedString>,
    scroll: Option<ScrollHandle>,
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
            on_focus: None,
            label: None,
            scroll: None,
        }
    }

    /// Runs with the place and the target of the link that has focus, in
    /// every frame while one has it, so the owner can say where it goes.
    #[must_use]
    pub fn on_link_focus(
        mut self,
        on_focus: impl Fn(usize, &str, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_focus = Some(Rc::new(on_focus));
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
    run.background_color = Some(colors.accent.opacity(0.2));
    run.underline = Some(UnderlineStyle {
        thickness: px(2.),
        color: Some(colors.accent),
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
    on_focus: Option<OpenLink>,
    scroll: Option<ScrollHandle>,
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
                    1 | 2 => metrics.text_lg,
                    3 => metrics.text_base,
                    _ => metrics.text_sm,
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
                    metrics.text_sm,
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
                                .text_size(metrics.text_sm.size)
                                .line_height(metrics.text_sm.line_height)
                                .text_color(self.theme.colors.text_secondary)
                                .child(list_marker(*start, index)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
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
                .bg(self.theme.colors.surface_inset)
                .font_family(self.theme.fonts.mono)
                .text_size(metrics.text_xs.size)
                .line_height(metrics.text_xs.line_height)
                .child(SharedString::from(code.clone()))
                .into_any_element(),
        }
    }

    /// One wrapped text element. It becomes interactive only when the
    /// text holds a link, so plain paragraphs carry no click handling.
    ///
    /// A link is clicked with the pointer through the text itself. For the
    /// keyboard each link also gets a focusable node, in reading order, that
    /// opens it on Enter or Space. The node has no size in the layout and
    /// takes the box of the link's text for assistive technology. The text
    /// shows which link has focus. `expose` makes a run of plain text a
    /// node of its own; a heading passes false as its own node already
    /// names the text.
    fn text(
        &self,
        inlines: &[Inline],
        size: TextSize,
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
        if let (Some(index), Some(on_focus)) = (focused_any, &self.on_focus) {
            on_focus(first_link + index, &links[index].1, window, cx);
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
                    .track_focus(&handle.clone().tab_stop(true))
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
        base.color = theme.colors.text_primary;
        let build = Build {
            id: self.id.clone(),
            theme,
            base,
            on_open: self.on_open,
            on_focus: self.on_focus,
            scroll: self.scroll,
            next: Cell::new(0),
            next_link: Cell::new(0),
        };
        let blocks = build.blocks(&self.document.blocks, window, cx);
        let document = div()
            .id(self.id)
            .flex()
            .flex_col()
            .gap(Metrics::space(2.))
            .text_color(theme.colors.text_primary)
            .font_family(theme.fonts.sans);
        let document = match &self.label {
            Some(label) => Accessible::labelled(Role::Document, label.clone()).apply(document),
            None => document,
        };
        document.children(blocks)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{
        FontStyle, FontWeight, Modifiers, TestAppContext, TextStyle, UnderlineStyle, point, px,
    };
    use torchsnap_markdown::parse;

    use super::*;
    use crate::test_support::probe;

    fn plain(text: &str) -> Inline {
        Inline {
            text: text.to_string(),
            ..Inline::default()
        }
    }

    fn linked(text: &str, url: &str) -> Inline {
        Inline {
            text: text.to_string(),
            link: Some(url.to_string()),
            ..Inline::default()
        }
    }

    fn styled(inlines: &[Inline]) -> StyledInlines {
        style_inlines(
            inlines,
            &TextStyle::default(),
            crate::assets::MONO_FONT_FAMILY,
            &Colors::light(),
        )
    }

    #[test]
    fn runs_cover_the_text_exactly_and_links_know_their_byte_range() {
        let inlines = [
            plain("see "),
            linked("dokümente", "https://example.com/d"),
            plain(" now"),
        ];
        let out = styled(&inlines);
        assert_eq!(out.text, "see dokümente now");
        assert_eq!(
            out.runs.iter().map(|r| r.len).sum::<usize>(),
            out.text.len()
        );
        assert_eq!(out.links.len(), 1);
        let (range, url) = &out.links[0];
        assert_eq!(&out.text[range.clone()], "dokümente");
        assert_eq!(url, "https://example.com/d");
    }

    #[test]
    fn a_link_is_underlined_in_the_accent_colour_and_plain_text_is_not() {
        let out = styled(&[plain("a"), linked("b", "https://example.com")]);
        assert!(out.runs[0].underline.is_none());
        assert_eq!(out.runs[1].color, Colors::light().accent);
        assert!(matches!(
            out.runs[1].underline,
            Some(UnderlineStyle { thickness, .. }) if thickness > px(0.)
        ));
    }

    #[test]
    fn bold_italic_and_code_change_the_font() {
        let run = |bold, italic, code| Inline {
            text: "x".into(),
            bold,
            italic,
            code,
            link: None,
        };
        let out = styled(&[
            run(true, false, false),
            run(false, true, false),
            run(false, false, true),
        ]);
        assert_eq!(out.runs[0].font.weight, FontWeight::SEMIBOLD);
        assert_eq!(out.runs[1].font.style, FontStyle::Italic);
        assert_eq!(
            out.runs[2].font.family.as_ref(),
            crate::assets::MONO_FONT_FAMILY
        );
        assert_eq!(
            out.runs[2].background_color,
            Some(Colors::light().surface_inset)
        );
    }

    #[test]
    fn plain_text_is_a_label_valued_with_the_text_and_code_is_named_by_its_source() {
        assert_eq!(
            plain_text_accessible("Fixes a crash."),
            Accessible::new(Role::Label).valued("Fixes a crash.")
        );
        assert_eq!(
            code_accessible("cargo test"),
            Accessible::labelled(Role::Code, "cargo test")
        );
    }

    #[test]
    fn the_flat_text_of_a_heading_drops_the_styling() {
        let bold = Inline {
            text: "now".into(),
            bold: true,
            ..Inline::default()
        };
        assert_eq!(flat_text(&[plain("Ships "), bold]), "Ships now");
    }

    #[test]
    fn list_markers_bullet_or_count_from_the_start_number() {
        assert_eq!(list_marker(None, 0), "\u{2022}");
        assert_eq!(list_marker(None, 5), "\u{2022}");
        assert_eq!(list_marker(Some(1), 0), "1.");
        assert_eq!(list_marker(Some(3), 2), "5.");
    }

    fn view_of(markdown: &str, opened: Rc<RefCell<Vec<String>>>) -> impl Fn() -> gpui::AnyElement {
        let document = Arc::new(parse(markdown));
        move || {
            let opened = opened.clone();
            MarkdownView::new("notes", document.clone(), move |_, url, _, _| {
                opened.borrow_mut().push(url.to_string());
            })
            .into_any_element()
        }
    }

    #[gpui::test]
    fn every_block_kind_is_drawn(cx: &mut TestAppContext) {
        let markdown = "# Title\n\nSome text\n\n- item\n\n```\ncode\n```\n";
        let (_, cx) = probe(cx, view_of(markdown, Rc::default()));
        for selector in [
            "markdown-heading",
            "markdown-paragraph",
            "markdown-list-marker",
            "markdown-code-block",
        ] {
            assert!(cx.debug_bounds(selector).is_some(), "{selector} missing");
        }
    }

    #[gpui::test]
    fn an_empty_document_takes_no_height(cx: &mut TestAppContext) {
        let (bounds, _) = probe(cx, view_of("", Rc::default()));
        assert_eq!(f32::from(bounds.size.height), 0.0);
    }

    /// Clicks the top-left corner of the first paragraph, where the
    /// tests below put the text they care about.
    fn click_start_of_paragraph(cx: &mut gpui::VisualTestContext) {
        let bounds = cx
            .debug_bounds("markdown-paragraph")
            .expect("the paragraph was laid out");
        cx.simulate_click(bounds.origin + point(px(3.), px(4.)), Modifiers::default());
    }

    #[gpui::test]
    fn clicking_a_link_calls_on_open_with_its_url(cx: &mut TestAppContext) {
        let opened = Rc::new(RefCell::new(Vec::new()));
        let markdown = "[go](https://example.com/x) after";
        let (_, cx) = probe(cx, view_of(markdown, opened.clone()));
        click_start_of_paragraph(cx);
        assert_eq!(*opened.borrow(), vec!["https://example.com/x".to_string()]);
    }

    #[gpui::test]
    fn clicking_plain_text_opens_nothing(cx: &mut TestAppContext) {
        let opened = Rc::new(RefCell::new(Vec::new()));
        let markdown = "before [go](https://example.com/x)";
        let (_, cx) = probe(cx, view_of(markdown, opened.clone()));
        click_start_of_paragraph(cx);
        assert!(opened.borrow().is_empty());
    }

    #[gpui::test]
    fn a_link_the_parser_rejected_cannot_be_clicked(cx: &mut TestAppContext) {
        let opened = Rc::new(RefCell::new(Vec::new()));
        let markdown = "[go](javascript:alert(1)) after";
        let (_, cx) = probe(cx, view_of(markdown, opened.clone()));
        click_start_of_paragraph(cx);
        assert!(opened.borrow().is_empty());
    }

    // ---- keyboard ----

    use crate::controls::testing::{
        focus_first_tab_stop, focus_tab_stop, paints_background, press,
    };

    #[gpui::test]
    fn a_link_is_a_tab_stop_and_enter_opens_it(cx: &mut TestAppContext) {
        let opened = Rc::new(RefCell::new(Vec::new()));
        let markdown = "[go](https://example.com/x) after";
        let (_, cx) = probe(cx, view_of(markdown, opened.clone()));
        focus_first_tab_stop(cx);
        press(cx, "enter");
        assert_eq!(*opened.borrow(), vec!["https://example.com/x".to_string()]);
    }

    #[gpui::test]
    fn links_are_tab_stops_in_reading_order_across_paragraphs(cx: &mut TestAppContext) {
        let opened = Rc::new(RefCell::new(Vec::new()));
        let markdown = "[one](https://example.com/1) and [two](https://example.com/2)\n\n\
                        [three](https://example.com/3)";
        let (_, cx) = probe(cx, view_of(markdown, opened.clone()));
        focus_tab_stop(cx, 2);
        press(cx, "enter");
        cx.update(|window, cx| window.focus_next(cx));
        press(cx, "space");
        assert_eq!(
            *opened.borrow(),
            vec![
                "https://example.com/2".to_string(),
                "https://example.com/3".to_string()
            ]
        );
    }

    #[gpui::test]
    fn each_link_opens_with_its_place_in_the_whole_document(cx: &mut TestAppContext) {
        // The host addresses a link by this place (`#link<n>`), so two links
        // to one URL stay apart and a link in a list counts after the
        // paragraph before it.
        let opened = Rc::new(RefCell::new(Vec::new()));
        let markdown = "# [Top](https://example.com/top)\n\n\
                        [same](https://example.com/s) and [same](https://example.com/s)\n\n\
                        - [item](https://example.com/i)";
        let into = opened.clone();
        let document = Arc::new(parse(markdown));
        let (_, cx) = probe(cx, move || {
            let into = into.clone();
            MarkdownView::new("notes", document.clone(), move |index, url, _, _| {
                into.borrow_mut().push((index, url.to_string()));
            })
            .into_any_element()
        });
        focus_first_tab_stop(cx);
        for _ in 0..4 {
            press(cx, "enter");
            cx.update(|window, cx| window.focus_next(cx));
        }
        assert_eq!(
            *opened.borrow(),
            vec![
                (0, "https://example.com/top".to_string()),
                (1, "https://example.com/s".to_string()),
                (2, "https://example.com/s".to_string()),
                (3, "https://example.com/i".to_string()),
            ]
        );
    }

    #[gpui::test]
    fn text_without_a_link_has_no_tab_stop(cx: &mut TestAppContext) {
        let opened = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = probe(cx, view_of("plain\n\n- list", opened.clone()));
        focus_first_tab_stop(cx);
        press(cx, "enter");
        assert!(opened.borrow().is_empty());
    }

    #[gpui::test]
    fn the_focused_link_is_drawn_with_a_tinted_background(cx: &mut TestAppContext) {
        let markdown = "[go](https://example.com/x) after";
        let (_, cx) = probe(cx, view_of(markdown, Rc::default()));
        let tint = Colors::light().accent.opacity(0.2);
        assert!(!paints_background(cx, tint));
        focus_first_tab_stop(cx);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(paints_background(cx, tint), "no mark on the focused link");
    }

    #[test]
    fn highlighting_tints_only_the_run_of_the_focused_link() {
        let mut out = styled(&[
            linked("a", "https://example.com/a"),
            plain(" "),
            linked("b", "https://example.com/b"),
        ]);
        highlight_link(&mut out, 1, &Colors::light());
        assert_eq!(out.runs[0].background_color, None);
        assert_eq!(out.runs[1].background_color, None);
        assert_eq!(
            out.runs[2].background_color,
            Some(Colors::light().accent.opacity(0.2))
        );
    }

    #[test]
    fn a_link_node_is_named_by_its_text_and_a_document_by_its_label() {
        assert_eq!(
            link_accessible("release notes"),
            Accessible::labelled(Role::Link, "release notes")
        );
    }

    #[gpui::test]
    fn a_link_that_takes_focus_scrolls_into_view_of_its_scroll_view(cx: &mut TestAppContext) {
        use crate::scroll::ScrollView;
        let handle = ScrollHandle::new();
        let document = Arc::new(parse(&format!(
            "{}[last](https://example.com/last)",
            "filler line\n\n".repeat(30)
        )));
        let tracked = handle.clone();
        let (_, cx) = probe(cx, move || {
            gpui::div()
                .h(px(100.))
                .child(ScrollView::new("notes-scroll").track(&tracked).child(
                    MarkdownView::new("notes", document.clone(), |_, _, _, _| {}).scroll(&tracked),
                ))
                .into_any_element()
        });
        assert_eq!(f32::from(handle.offset().y), 0.0);
        focus_first_tab_stop(cx);
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        assert!(
            f32::from(handle.offset().y) < -100.0,
            "the offset is {:?}",
            handle.offset()
        );
    }

    /// Draws `markdown` in a `ScrollView` 100 px high, as the update
    /// window does, and returns the handle that scrolls it.
    fn scrolled_notes<'a>(
        cx: &'a mut TestAppContext,
        markdown: &str,
    ) -> (ScrollHandle, &'a mut gpui::VisualTestContext) {
        use crate::scroll::ScrollView;
        let handle = ScrollHandle::new();
        let document = Arc::new(parse(markdown));
        let tracked = handle.clone();
        let (_, cx) = probe(cx, move || {
            gpui::div()
                .h(px(100.))
                .child(ScrollView::new("notes-scroll").track(&tracked).child(
                    MarkdownView::new("notes", document.clone(), |_, _, _, _| {}).scroll(&tracked),
                ))
                .into_any_element()
        });
        (handle, cx)
    }

    /// Lets the scroll that a focus asks for happen: it is set on the
    /// frame after the focus and clamped on the one after that.
    fn settle(cx: &mut gpui::VisualTestContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| window.simulate_next_frame(cx));
        }
    }

    #[gpui::test]
    fn focusing_a_link_scrolls_its_line_not_its_paragraph(cx: &mut TestAppContext) {
        // One paragraph, taller than the viewport, whose link is on the
        // last line. The paragraph already sits at the top of the view.
        let markdown = format!("{}[last](https://example.com/last)", "word ".repeat(600));
        let (handle, cx) = scrolled_notes(cx, &markdown);
        assert!(
            f32::from(handle.max_offset().y) > 100.,
            "the paragraph must be taller than the viewport"
        );
        focus_first_tab_stop(cx);
        settle(cx);
        assert!(
            f32::from(handle.offset().y) < -100.0,
            "the offset is {:?}",
            handle.offset()
        );
    }

    fn filler_then_link() -> String {
        format!(
            "{}[last](https://example.com/last)",
            "filler line\n\n".repeat(30)
        )
    }

    #[gpui::test]
    fn a_link_focused_without_the_keyboard_still_scrolls(cx: &mut TestAppContext) {
        let (handle, cx) = scrolled_notes(cx, &filler_then_link());
        // Assistive technology focuses through `Window::focus`, which
        // leaves the input modality where the last event put it.
        cx.simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::default());
        cx.run_until_parked();
        cx.update(|window, cx| window.focus_next(cx));
        settle(cx);
        assert!(
            f32::from(handle.offset().y) < -100.0,
            "the offset is {:?}",
            handle.offset()
        );
    }

    #[gpui::test]
    fn a_focused_link_that_is_in_view_does_not_scroll(cx: &mut TestAppContext) {
        let markdown = format!(
            "[first](https://example.com/first)\n\n{}",
            "filler line\n\n".repeat(30)
        );
        let (handle, cx) = scrolled_notes(cx, &markdown);
        cx.simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::default());
        cx.run_until_parked();
        cx.update(|window, cx| window.focus_next(cx));
        settle(cx);
        assert_eq!(f32::from(handle.offset().y), 0.0);
    }
}
