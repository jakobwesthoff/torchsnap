// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A text limited to one line (`max_lines: Some(1)`) in a row: drawn
//! whole when the row leaves it its width, even at exactly that width, and
//! cut with an ellipsis on its one line when the row is too narrow. The
//! test platform's glyphs have made-up metrics without kerning, so the
//! pictures come from the real text system and the headless renderer.

use gpui::{HeadlessAppContext, IntoElement, ParentElement, WindowHandle};
use torchsnap_ui_kit::components::{badge, spacer};
use torchsnap_ui_kit::tokens::{Align, Weight};

use super::*;
use crate::test_support::screenshot::{Scene, capture};

/// A window 20 points of the card's colour around `tree`.
struct Drawn {
    tree: Primitive<String>,
}

impl gpui::Render for Drawn {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let owner = Rc::new(TestHost::default()) as Rc<dyn TreeOwner<String>>;
        gpui::div()
            .size_full()
            .p(px(20.0))
            .bg(crate::theme::palette(cx).surface)
            .child(TreeElement::new("test", Arc::new(self.tree.clone()), owner))
    }
}

/// The pixels of `tree` in a window of `width` by `height` points.
fn picture(width: f32, height: f32, tree: Primitive<String>) -> ::image::RgbaImage {
    capture(Scene::new(
        gpui::size(px(width), px(height)),
        gpui::WindowAppearance::Light,
        |_: &mut App| {},
        move |_: &mut Window, cx: &mut App| cx.new(|_| Drawn { tree }),
        |_: &mut HeadlessAppContext, _: &WindowHandle<Drawn>| {},
    ))
}

fn text(
    content: &str,
    size: TextSize,
    weight: Weight,
    max_lines: Option<u16>,
) -> Primitive<String> {
    Primitive::from(TextProps {
        text: torchsnap_ui_kit::text::Block::sanitized(content),
        size,
        weight,
        max_lines,
        ..TextProps::default()
    })
}

// =========================================================
// Room enough
// =========================================================

/// The calendar gadget's banner in a 680 point card: the date, a spacer
/// and two badges in a row 48 points high, the date with `max_lines`.
/// The spacer leaves the date the width of its line and no more.
fn banner(max_lines: Option<u16>) -> Primitive<String> {
    let date = text(
        "Wednesday, 9 December 2026",
        TextSize::Lg,
        Weight::Semibold,
        max_lines,
    );
    Primitive::from(DivProps {
        layout: Layout {
            align: Align::Center,
            gap: torchsnap_ui_kit::Space::Points(8.0),
            ..Layout::default()
        },
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(680.0),
                height: Size::Points(48.0),
            },
            ..Sizing::default()
        },
        children: vec![
            date,
            spacer(),
            badge("CW 50", Scale::Accent),
            badge("Day 343", Scale::Neutral),
        ],
        ..DivProps::default()
    })
}

/// A text without a line limit is never cut, so the one-line date has to
/// look exactly like it.
#[test]
fn a_one_line_text_beside_a_spacer_is_drawn_whole() {
    let one_line = picture(720.0, 88.0, banner(Some(1)));
    let unlimited = picture(720.0, 88.0, banner(None));
    assert!(
        one_line == unlimited,
        "the one-line date differs from the date without a line limit"
    );
}

// =========================================================
// Too little room
// =========================================================

#[gpui::test]
fn a_one_line_text_in_a_row_shrinks_to_the_room_its_neighbours_leave(cx: &mut TestAppContext) {
    let one_line = text(LONG_SENTENCE, TextSize::Base, Weight::Regular, Some(1));
    let laid_out = width_before_a_box(cx, one_line);
    assert_eq!(
        laid_out, 200.0,
        "the row's 240 points less the 40 point box"
    );
}

/// The rows of `image` from the first to the last that hold a pixel of
/// dark ink, the text on the light card.
fn inked_rows(image: &::image::RgbaImage) -> u32 {
    let dark = |x, y| image.get_pixel(x, y).0[..3].iter().all(|c| *c < 128);
    let inked: Vec<u32> = (0..image.height())
        .filter(|y| (0..image.width()).any(|x| dark(x, *y)))
        .collect();
    match (inked.first(), inked.last()) {
        (Some(first), Some(last)) => last - first + 1,
        _ => 0,
    }
}

#[test]
fn a_one_line_text_too_long_for_its_row_stays_on_one_line() {
    let row = |max_lines| {
        let box_after = Primitive::from(DivProps {
            sizing: Sizing {
                shrink: 0.0,
                ..width(40.0)
            },
            ..DivProps::default()
        });
        Primitive::from(DivProps {
            layout: Layout {
                align: Align::Start,
                ..Layout::default()
            },
            sizing: Sizing {
                size: Dimensions {
                    width: Size::Points(240.0),
                    height: Size::Auto,
                },
                ..Sizing::default()
            },
            children: vec![
                text(LONG_SENTENCE, TextSize::Base, Weight::Regular, max_lines),
                box_after,
            ],
            ..DivProps::default()
        })
    };
    // The window's scale factor is 2, so a line is twice its points high
    // in pixels.
    let line = 2.0 * f32::from(Metrics::standard().text_base.line_height);
    let wrapped = inked_rows(&picture(280.0, 120.0, row(None)));
    assert!(
        wrapped as f32 > line,
        "without a limit the sentence wraps: {wrapped} rows of ink"
    );
    let cut = inked_rows(&picture(280.0, 120.0, row(Some(1))));
    assert!(
        cut as f32 <= line,
        "the one-line sentence takes {cut} rows of ink, more than a line's {line}"
    );
}
