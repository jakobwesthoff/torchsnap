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

use gpui::{
    AnyElement, App, ElementId, FontStyle, FontWeight, InteractiveElement, InteractiveText,
    IntoElement, ParentElement, RenderOnce, SharedString, Styled, StyledText, TextRun, TextStyle,
    UnderlineStyle, Window, div, px,
};

use super::parse::{Block, Document, Inline};
use crate::theme::{Colors, Metrics, TextSize, Theme};

/// What a click on a link calls: the URL, which the parser has already
/// restricted to `http` and `https`.
pub type OpenLink = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Width of the marker column of a list item. Nested lists indent by it.
const MARKER_WIDTH: f32 = 20.0;

/// The flattened text of a run of inlines with the runs that style it
/// and the byte range of each link.
#[derive(Debug)]
pub(crate) struct StyledInlines {
    pub text: String,
    pub runs: Vec<TextRun>,
    pub links: Vec<(Range<usize>, String)>,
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
    document: Rc<Document>,
    on_open: OpenLink,
}

impl MarkdownView {
    pub fn new(
        id: impl Into<ElementId>,
        document: Rc<Document>,
        on_open: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            document,
            on_open: Rc::new(on_open),
        }
    }
}

/// What every block needs while it is built.
struct Build {
    id: ElementId,
    theme: Theme,
    base: TextStyle,
    on_open: OpenLink,
    /// Numbers the text elements, whose click state needs distinct ids.
    next: Cell<usize>,
}

impl Build {
    fn blocks(&self, blocks: &[Block]) -> Vec<AnyElement> {
        blocks.iter().map(|block| self.block(block)).collect()
    }

    fn block(&self, block: &Block) -> AnyElement {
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
                div()
                    .debug_selector(|| "markdown-heading".into())
                    .child(self.text(inlines, size, base))
                    .into_any_element()
            }
            Block::Paragraph(inlines) => div()
                .debug_selector(|| "markdown-paragraph".into())
                .child(self.text(inlines, metrics.text_sm, self.base.clone()))
                .into_any_element(),
            Block::List { start, items } => div()
                .flex()
                .flex_col()
                .gap(Metrics::space(1.))
                .children(items.iter().enumerate().map(|(index, item)| {
                    div()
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
                                .children(self.blocks(item)),
                        )
                }))
                .into_any_element(),
            Block::CodeBlock(code) => div()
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
    fn text(&self, inlines: &[Inline], size: TextSize, mut base: TextStyle) -> AnyElement {
        base.font_size = size.size.into();
        base.line_height = size.line_height.into();
        let styled = style_inlines(inlines, &base, self.theme.fonts.mono, &self.theme.colors);
        let StyledInlines { text, runs, links } = styled;
        let element = StyledText::new(SharedString::from(text)).with_runs(runs);
        let body = if links.is_empty() {
            element.into_any_element()
        } else {
            let n = self.next.get();
            self.next.set(n + 1);
            let (ranges, urls): (Vec<_>, Vec<_>) = links.into_iter().unzip();
            let on_open = self.on_open.clone();
            InteractiveText::new((self.id.clone(), format!("text-{n}")), element)
                .on_click(ranges, move |index, window, cx| {
                    on_open(&urls[index], window, cx);
                })
                .into_any_element()
        };
        div()
            .text_size(size.size)
            .line_height(size.line_height)
            .child(body)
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
            id: self.id,
            theme,
            base,
            on_open: self.on_open,
            next: Cell::new(0),
        };
        div()
            .flex()
            .flex_col()
            .gap(Metrics::space(2.))
            .text_color(theme.colors.text_primary)
            .font_family(theme.fonts.sans)
            .children(build.blocks(&self.document.blocks))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{
        FontStyle, FontWeight, Modifiers, TestAppContext, TextStyle, UnderlineStyle, point, px,
    };

    use super::*;
    use crate::markdown::parse::parse;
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
        style_inlines(inlines, &TextStyle::default(), "Menlo", &Colors::light())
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
        assert_eq!(out.runs[2].font.family.as_ref(), "Menlo");
        assert_eq!(
            out.runs[2].background_color,
            Some(Colors::light().surface_inset)
        );
    }

    #[test]
    fn list_markers_bullet_or_count_from_the_start_number() {
        assert_eq!(list_marker(None, 0), "\u{2022}");
        assert_eq!(list_marker(None, 5), "\u{2022}");
        assert_eq!(list_marker(Some(1), 0), "1.");
        assert_eq!(list_marker(Some(3), 2), "5.");
    }

    fn view_of(markdown: &str, opened: Rc<RefCell<Vec<String>>>) -> impl Fn() -> gpui::AnyElement {
        let document = Rc::new(parse(markdown));
        move || {
            let opened = opened.clone();
            MarkdownView::new("notes", document.clone(), move |url, _, _| {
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
}
