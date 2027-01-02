// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Modifiers, MouseButton, MouseDownEvent, TestAppContext};
use torchsnap_ui::test_support::probe;

use super::*;
use crate::test_support::mascot_set::dir_store;
use crate::windows::launcher::parts::mascot::{self, MascotMode};

/// Where the card's top left corner sits in the test box. The mascot's
/// box reaches above that corner, so the corner lies below the window's
/// top edge to keep the whole mascot clickable.
const CARD_CORNER_Y: f32 = 250.0;

/// What a test needs of a mascot standing in a card-sized box: the
/// double clicks it reports, the clicks that reach the box's own
/// handler (the stand-in for the launcher root), and where a frame
/// pixel lands in the window.
struct Fixture {
    infos: Rc<Cell<u32>>,
    root_hits: Rc<Cell<u32>>,
    frame: Arc<RenderImage>,
    origin: gpui::Point<gpui::Pixels>,
    size: f32,
}

impl Fixture {
    /// The window position of the middle of frame pixel (`x`, `y`).
    fn position_of(&self, x: u32, y: u32) -> gpui::Point<gpui::Pixels> {
        let frame_size = self.frame.size(0);
        let scale = self.size / frame_size.width.0 as f32;
        self.origin + gpui::point(px((x as f32 + 0.5) * scale), px((y as f32 + 0.5) * scale))
    }

    /// A pixel with this alpha, the closest to the frame's middle, so
    /// it lies inside the window however the mascot is placed.
    fn pixel_with(&self, wanted: impl Fn(u8) -> bool) -> (u32, u32) {
        let frame_size = self.frame.size(0);
        let (width, height) = (frame_size.width.0 as u32, frame_size.height.0 as u32);
        let bytes = self.frame.as_bytes(0).expect("the frame exists");
        let middle = (width as i64 / 2, height as i64 / 2);
        (0..width)
            .flat_map(|x| (0..height).map(move |y| (x, y)))
            .filter(|&(x, y)| wanted(bytes[((y * width + x) * 4 + 3) as usize]))
            .min_by_key(|&(x, y)| (x as i64 - middle.0).pow(2) + (y as i64 - middle.1).pow(2))
            .expect("the mascot has such a pixel")
    }

    fn opaque(&self) -> gpui::Point<gpui::Pixels> {
        let (x, y) = self.pixel_with(|alpha| alpha == 255);
        self.position_of(x, y)
    }

    /// The transparent pixel nearest to the frame's bottom left
    /// corner, which a mascot's silhouette never reaches.
    fn transparent_corner(&self) -> gpui::Point<gpui::Pixels> {
        let frame_size = self.frame.size(0);
        let bytes = self.frame.as_bytes(0).expect("the frame exists");
        let width = frame_size.width.0 as u32;
        let y = frame_size.height.0 as u32 - 1;
        assert_eq!(bytes[((y * width) * 4 + 3) as usize], 0);
        self.position_of(0, y)
    }
}

fn mascot_in_box(cx: &mut TestAppContext) -> (Fixture, &mut gpui::VisualTestContext) {
    let image = mascot::decode(&dir_store(), &mascot::image_name("original", 96), false)
        .expect("the export has the file");
    let infos = Rc::new(Cell::new(0));
    let root_hits = Rc::new(Cell::new(0));
    let placement = mascot::place(MascotMode::Center, None, 680.0);
    let (counted, hit, shown) = (infos.clone(), root_hits.clone(), image.clone());
    let (bounds, cx) =
        probe(cx, move || {
            let counted = counted.clone();
            let hit = hit.clone();
            div()
                .relative()
                .w(px(680.))
                .h(px(CARD_CORNER_Y + 100.))
                .on_mouse_down(MouseButton::Left, move |_, _, _| hit.set(hit.get() + 1))
                .child(div().absolute().top(px(CARD_CORNER_Y)).left(px(0.)).child(
                    LauncherMascot::new(
                        shown.clone(),
                        placement,
                        "Snappy waves a flag",
                        move |_, _| counted.set(counted.get() + 1),
                    ),
                ))
                .into_any_element()
        });
    let fixture = Fixture {
        infos,
        root_hits,
        frame: image,
        origin: bounds.origin + gpui::point(px(placement.left), px(CARD_CORNER_Y + placement.top)),
        size: placement.size,
    };
    (fixture, cx)
}

fn press(
    position: gpui::Point<gpui::Pixels>,
    click_count: usize,
    cx: &mut gpui::VisualTestContext,
) {
    cx.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::none(),
        click_count,
        first_mouse: false,
    });
}

#[gpui::test]
fn a_double_click_reports_info_and_a_single_click_does_not(cx: &mut TestAppContext) {
    let (mascot, cx) = mascot_in_box(cx);
    let opaque = mascot.opaque();
    press(opaque, 1, cx);
    assert_eq!(mascot.infos.get(), 0);
    press(opaque, 2, cx);
    assert_eq!(mascot.infos.get(), 1);
}

#[gpui::test]
fn a_click_on_an_opaque_pixel_does_not_reach_the_root(cx: &mut TestAppContext) {
    let (mascot, cx) = mascot_in_box(cx);
    press(mascot.opaque(), 1, cx);
    assert_eq!(mascot.root_hits.get(), 0);
}

#[gpui::test]
fn a_click_on_a_transparent_pixel_reaches_the_root(cx: &mut TestAppContext) {
    let (mascot, cx) = mascot_in_box(cx);
    press(mascot.transparent_corner(), 1, cx);
    assert_eq!(mascot.root_hits.get(), 1);
}

#[gpui::test]
fn a_double_click_on_a_transparent_pixel_opens_no_info(cx: &mut TestAppContext) {
    let (mascot, cx) = mascot_in_box(cx);
    press(mascot.transparent_corner(), 2, cx);
    assert_eq!(mascot.infos.get(), 0);
}

/// A 2x2 frame whose pixels have the given alphas, row by row, shown in
/// a 100 x 100 box at (10, 10): each pixel covers 50 x 50 points.
fn visible_in_two_by_two(alphas: [u8; 4], x: f32, y: f32) -> bool {
    let mut rgba = image::RgbaImage::new(2, 2);
    for (pixel, alpha) in rgba.pixels_mut().zip(alphas) {
        *pixel = image::Rgba([255, 255, 255, alpha]);
    }
    let frame = torchsnap_ui::image::render_image_from_rgba(rgba);
    let bounds = Bounds::new(
        gpui::point(px(10.), px(10.)),
        gpui::size(px(100.), px(100.)),
    );
    is_visible_at(&frame, bounds, gpui::point(px(x), px(y)))
}

#[test]
fn a_position_maps_into_the_frame_whatever_its_pixel_size() {
    let alphas = [255, 0, 0, 255];
    assert!(visible_in_two_by_two(alphas, 20., 20.));
    assert!(!visible_in_two_by_two(alphas, 100., 20.));
    assert!(!visible_in_two_by_two(alphas, 20., 100.));
    assert!(visible_in_two_by_two(alphas, 100., 100.));
}

#[test]
fn only_an_alpha_from_the_threshold_up_is_visible() {
    let at = |alpha| visible_in_two_by_two([alpha, 0, 0, 0], 20., 20.);
    assert!(!at(MIN_VISIBLE_ALPHA - 1));
    assert!(at(MIN_VISIBLE_ALPHA));
}

#[test]
fn a_position_outside_the_box_is_not_visible() {
    for (x, y) in [(5., 20.), (20., 5.), (110., 20.), (20., 110.)] {
        assert!(!visible_in_two_by_two([255; 4], x, y), "({x}, {y})");
    }
}

#[test]
fn the_mascot_is_an_image_named_by_its_alt_text() {
    assert_eq!(
        accessible("Snappy waves a flag"),
        Accessible::labelled(Role::Image, "Snappy waves a flag")
    );
}

#[test]
fn a_mascot_without_alt_text_stays_out_of_the_tree() {
    assert_eq!(accessible(""), Accessible::new(Role::Image).hidden());
}
