// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
fn a_link_is_underlined_in_the_accent_text_colour_and_plain_text_is_not() {
    let out = styled(&[plain("a"), linked("b", "https://example.com")]);
    assert!(out.runs[0].underline.is_none());
    assert_eq!(out.runs[1].color, Colors::light().accent_text);
    assert!(matches!(
        out.runs[1].underline,
        Some(UnderlineStyle { thickness, color, .. })
            if thickness > px(0.) && color == Some(Colors::light().accent_text)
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
        Some(Colors::light().surface_subtle)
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

use crate::controls::testing::{focus_first_tab_stop, focus_tab_stop, paints_background, press};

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
            .child(
                ScrollView::new("notes-scroll")
                    .track(&tracked)
                    .size_full()
                    .child(
                        MarkdownView::new("notes", document.clone(), |_, _, _, _| {})
                            .scroll(&tracked),
                    ),
            )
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
            .child(
                ScrollView::new("notes-scroll")
                    .track(&tracked)
                    .size_full()
                    .child(
                        MarkdownView::new("notes", document.clone(), |_, _, _, _| {})
                            .scroll(&tracked),
                    ),
            )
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
