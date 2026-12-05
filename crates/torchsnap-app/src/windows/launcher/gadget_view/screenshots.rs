// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Screenshots of pictures in a view's image box, in both appearances. A
//! test picture has a red frame on blue, so a picture that is cropped,
//! stretched or off centre shows in the frame's position.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use torchsnap_gadget_ui_host::model;

use gpui::{
    App, AppContext as _, Context, HeadlessAppContext, ParentElement as _, Render, Styled as _,
    Window, WindowAppearance, WindowHandle, px, size,
};
use image::{Rgba, RgbaImage};
use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui_host::model::ValidView;
use torchsnap_ui::controls::time_label::SystemClock;
use torchsnap_ui::test_support::screenshot::{Scene, Tolerance, assert_matches_reference, capture};
use torchsnap_ui::theme::{self, Theme};

use super::{ImageRequest, ShownImage, ViewSurface};
use torchsnap_gadget_ui_host::ValidateView as _;

/// The window's width in points; the image box is 528 points wide in it,
/// 16 points in from each side.
const WIDTH: f32 = 560.0;
const BOX_WIDTH: f32 = WIDTH - 32.0;
const BOX_HEIGHT: f32 = BOX_WIDTH * 3.0 / 4.0;
/// The test picture's frame, in the picture's own pixels.
const FRAME: u32 = 12;
const RED: Rgba<u8> = Rgba([255, 0, 0, 255]);

fn references() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/references")
}

/// A PNG of `width` by `height` pixels: a red frame around blue.
fn framed_png(width: u32, height: u32) -> Vec<u8> {
    let picture = RgbaImage::from_fn(width, height, |x, y| {
        if x < FRAME || y < FRAME || x >= width - FRAME || y >= height - FRAME {
            RED
        } else {
            Rgba([0, 0, 255, 255])
        }
    });
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(picture)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("encoding to memory cannot fail");
    bytes
}

struct Picture {
    view: Arc<ValidView<String>>,
    viewport: f32,
    shown: Rc<RefCell<HashMap<ImageRequest, ShownImage>>>,
    asked: Rc<RefCell<Vec<ImageRequest>>>,
}

impl Render for Picture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let asked = Rc::clone(&self.asked);
        // The view stands in an area of `viewport` points, as the launcher
        // gives it one.
        theme::window_root(cx).bg(theme::palette(cx).surface).child(
            gpui::div().h(gpui::px(self.viewport)).child(
                ViewSurface::new(
                    Arc::clone(&self.view),
                    HashMap::new(),
                    Arc::new(SystemClock),
                    self.viewport,
                )
                .session(1)
                .images(Arc::new(self.shown.borrow().clone()))
                .on_images(move |requests, _, _| asked.borrow_mut().extend(requests)),
            ),
        )
    }
}

/// `node` drawn in a viewport `viewport` points high with the pictures `sources` names (by image key, with their
/// pixel size and the PNG they decode from), decoded as the host decodes
/// them for the boxes the frames ask for. Without `decoded` the pictures are
/// pending and the clock passes 750 ms, so the loading shimmer is mid-sweep.
fn view_scene(
    appearance: WindowAppearance,
    node: ui::Node<String>,
    sources: &'static [(&'static str, (u32, u32))],
    png: fn(u32, u32) -> Vec<u8>,
    decoded: bool,
    height: f32,
    viewport: f32,
) -> RgbaImage {
    let view = Arc::new(
        node.validate_view_with(|message| Ok(message.clone()))
            .expect("a valid view")
            .value
            .map_icons(&mut |_| None),
    );
    let shown: Rc<RefCell<HashMap<ImageRequest, ShownImage>>> = Rc::default();
    let asked: Rc<RefCell<Vec<ImageRequest>>> = Rc::default();
    let (build_shown, build_asked) = (Rc::clone(&shown), Rc::clone(&asked));
    capture(Scene {
        size: size(px(WIDTH), px(height)),
        appearance,
        setup: move |cx: &mut App| Theme::set_reduce_motion(decoded, cx),
        build: move |_: &mut Window, cx: &mut App| {
            cx.new(|_| Picture {
                view,
                viewport,
                shown: build_shown,
                asked: build_asked,
            })
        },
        drive: move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Picture>| {
            let frames = |cx: &mut HeadlessAppContext| {
                for _ in 0..3 {
                    cx.run_until_parked();
                    handle
                        .update(cx, |_, window, cx| {
                            window.simulate_next_frame(cx);
                        })
                        .expect("the window is open");
                }
            };
            frames(cx);
            if decoded {
                for request in asked.borrow().iter() {
                    let model::ImageSource::Key(key) = &request.source else {
                        continue;
                    };
                    let Some((_, (width, height))) = sources.iter().find(|(name, _)| name == key)
                    else {
                        continue;
                    };
                    let picture = torchsnap_ui::image::decode_box(
                        gpui::ImageFormat::Png,
                        &png(*width, *height),
                        request.box_px,
                        request.fit,
                    )
                    .expect("the picture decodes");
                    shown
                        .borrow_mut()
                        .insert(request.clone(), ShownImage::Ready(Arc::new(picture)));
                }
            } else {
                cx.advance_clock(std::time::Duration::from_millis(750));
            }
            handle
                .update(cx, |_, window, _| window.refresh())
                .expect("the window is open");
            frames(cx);
        },
        view: std::marker::PhantomData,
    })
}

/// A view of one image node drawn with a framed picture of `source` pixels.
fn picture_scene(appearance: WindowAppearance, source: (u32, u32)) -> RgbaImage {
    let node: ui::Node<String> = ui::vstack()
        .child(
            ui::image(
                ui::ImageRef::key("picture"),
                ui::Alt::text("A framed picture"),
            )
            .key("picture"),
        )
        .into();
    // The sources live as long as the test, which is the process.
    let sources: &'static [(&'static str, (u32, u32))] = Box::leak(Box::new([("picture", source)]));
    view_scene(appearance, node, sources, framed_png, true, 520.0, WIDTH)
}

/// The smallest rectangle (left, top, right, bottom) holding every pixel
/// `matches` accepts, in pixels.
fn extent(image: &RgbaImage, matches: impl Fn(&Rgba<u8>) -> bool) -> (u32, u32, u32, u32) {
    let mut found = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, pixel) in image.enumerate_pixels() {
        if matches(pixel) {
            found = (
                found.0.min(x),
                found.1.min(y),
                found.2.max(x),
                found.3.max(y),
            );
        }
    }
    assert!(found.0 != u32::MAX, "no such pixel in the picture");
    found
}

/// The picture's frame lies whole inside the image box and centred in it
/// on the axis where the box has space left, and the picture keeps its
/// shape.
fn assert_whole_and_centred(image: &RgbaImage, appearance: WindowAppearance, source: (u32, u32)) {
    let palette = match appearance {
        WindowAppearance::Dark => theme::Colors::dark(),
        _ => theme::Colors::light(),
    };
    let to_pixel = |colour: gpui::Hsla| {
        let rgba = gpui::Rgba::from(colour);
        Rgba([
            (rgba.r * 255.0).round() as u8,
            (rgba.g * 255.0).round() as u8,
            (rgba.b * 255.0).round() as u8,
            255,
        ])
    };
    let surface = to_pixel(palette.surface);
    let near = |a: &Rgba<u8>, b: &Rgba<u8>| (0..3).all(|c| a[c].abs_diff(b[c]) <= 2);
    let frame = extent(image, |pixel| near(pixel, &RED));
    let image_box = extent(image, |pixel| !near(pixel, &surface));
    let scale = 2.0;
    let (box_w, box_h) = (BOX_WIDTH * scale, BOX_HEIGHT * scale);
    assert!(
        (image_box.2 - image_box.0) as f32 + 1.0 >= box_w - 2.0
            && (image_box.3 - image_box.1) as f32 + 1.0 >= box_h - 2.0,
        "the box is {image_box:?}"
    );
    let picture_w = (frame.2 - frame.0 + 1) as f32;
    let picture_h = (frame.3 - frame.1 + 1) as f32;
    // The picture keeps its own shape.
    let shape = source.0 as f32 / source.1 as f32;
    assert!(
        (picture_w / picture_h - shape).abs() < 0.03,
        "the picture is {picture_w} x {picture_h} for a {source:?} source"
    );
    // The frame is whole: each side of it is as thick as the scaled frame.
    let thickness = FRAME as f32 * picture_w / source.0 as f32;
    for side in 0..4 {
        let probe = match side {
            0 => (frame.0 + 2, (frame.1 + frame.3) / 2),
            1 => (frame.2 - 2, (frame.1 + frame.3) / 2),
            2 => ((frame.0 + frame.2) / 2, frame.1 + 2),
            _ => ((frame.0 + frame.2) / 2, frame.3 - 2),
        };
        assert!(
            near(image.get_pixel(probe.0, probe.1), &RED),
            "side {side} of the frame is cut off ({thickness} px thick)"
        );
    }
    // Centred, with the box's tint in the margins.
    let (left, right) = (frame.0 - image_box.0, image_box.2 - frame.2);
    let (top, bottom) = (frame.1 - image_box.1, image_box.3 - frame.3);
    assert!(left.abs_diff(right) <= 3, "left {left}, right {right}");
    assert!(top.abs_diff(bottom) <= 3, "top {top}, bottom {bottom}");
    let inset = to_pixel(palette.surface_inset);
    for (x, y) in [
        (image_box.0 + 1, (image_box.1 + image_box.3) / 2),
        ((image_box.0 + image_box.2) / 2, image_box.1 + 1),
    ] {
        let pixel = image.get_pixel(x, y);
        // A margin carries the tint; a side without one is the picture.
        assert!(
            near(pixel, &inset) || near(pixel, &RED),
            "margin pixel {pixel:?} is neither the tint nor the frame"
        );
    }
}

fn check(name: &str, appearance: WindowAppearance, source: (u32, u32)) {
    let image = picture_scene(appearance, source);
    assert_whole_and_centred(&image, appearance, source);
    assert_matches_reference(&references(), name, &image, Tolerance::EXACT);
}

#[test]
fn a_portrait_picture_stands_whole_and_centred_in_its_box_light() {
    check(
        "view-picture-portrait-light",
        WindowAppearance::Light,
        (300, 400),
    );
}

#[test]
fn a_portrait_picture_stands_whole_and_centred_in_its_box_dark() {
    check(
        "view-picture-portrait-dark",
        WindowAppearance::Dark,
        (300, 400),
    );
}

#[test]
fn a_landscape_picture_stands_whole_and_centred_in_its_box_light() {
    check(
        "view-picture-landscape-light",
        WindowAppearance::Light,
        (1280, 720),
    );
}

#[test]
fn a_landscape_picture_stands_whole_and_centred_in_its_box_dark() {
    check(
        "view-picture-landscape-dark",
        WindowAppearance::Dark,
        (1280, 720),
    );
}

/// A gradient picture with a dark frame, so it reads as a photograph.
fn gradient_png(width: u32, height: u32) -> Vec<u8> {
    let picture = RgbaImage::from_fn(width, height, |x, y| {
        if x < 6 || y < 6 || x >= width - 6 || y >= height - 6 {
            Rgba([30, 30, 60, 255])
        } else {
            Rgba([
                (40 + x * 200 / width) as u8,
                (90 + y * 120 / height) as u8,
                (200 - x * 120 / width) as u8,
                255,
            ])
        }
    });
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(picture)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("encoding to memory cannot fail");
    bytes
}

const CAPTION: &str = "Taken on the last day at the lake. The light was already going and the water was still, so the whole shore shows twice, once above and once below.";

/// An image and a text in a row, or with the image in a captioned column.
fn row_node(captioned: bool) -> ui::Node<String> {
    let image = ui::image(
        ui::ImageRef::key("lake"),
        ui::Alt::text("A photo of the lake"),
    )
    .key("lake");
    let first: ui::Node<String> = if captioned {
        ui::vstack()
            .gap(ui::Gap::Small)
            .child(image)
            .child(ui::text("Lake, last day").caption().muted())
            .into()
    } else {
        image.into()
    };
    ui::vstack()
        .child(ui::text("Holiday photo").title())
        .child(
            ui::hstack()
                .gap(ui::Gap::Medium)
                .child(first)
                .child(ui::text(CAPTION)),
        )
        .into()
}

const LAKE: &[(&str, (u32, u32))] = &[("lake", (1280, 720))];

fn check_row(name: &str, appearance: WindowAppearance, captioned: bool, decoded: bool) {
    let image = view_scene(
        appearance,
        row_node(captioned),
        LAKE,
        gradient_png,
        decoded,
        300.0,
        WIDTH,
    );
    assert_matches_reference(&references(), name, &image, Tolerance::EXACT);
}

#[test]
fn an_image_and_a_text_in_a_row_pending_light() {
    check_row(
        "view-row-pending-light",
        WindowAppearance::Light,
        false,
        false,
    );
}

#[test]
fn an_image_and_a_text_in_a_row_pending_dark() {
    check_row(
        "view-row-pending-dark",
        WindowAppearance::Dark,
        false,
        false,
    );
}

#[test]
fn an_image_and_a_text_in_a_row_decoded_light() {
    check_row(
        "view-row-decoded-light",
        WindowAppearance::Light,
        false,
        true,
    );
}

#[test]
fn an_image_and_a_text_in_a_row_decoded_dark() {
    check_row("view-row-decoded-dark", WindowAppearance::Dark, false, true);
}

#[test]
fn a_captioned_image_and_a_text_in_a_row_pending_light() {
    check_row(
        "view-card-pending-light",
        WindowAppearance::Light,
        true,
        false,
    );
}

#[test]
fn a_captioned_image_and_a_text_in_a_row_pending_dark() {
    check_row(
        "view-card-pending-dark",
        WindowAppearance::Dark,
        true,
        false,
    );
}

#[test]
fn a_captioned_image_and_a_text_in_a_row_decoded_light() {
    check_row(
        "view-card-decoded-light",
        WindowAppearance::Light,
        true,
        true,
    );
}

#[test]
fn a_captioned_image_and_a_text_in_a_row_decoded_dark() {
    check_row("view-card-decoded-dark", WindowAppearance::Dark, true, true);
}

/// The height that caps the box of a 16:9 picture below the column's width.
const CAPPING_ROOM: f32 = 260.0;

/// A view of a title over one image that this height caps, in a column
/// aligned `align`.
fn capped_box(name: &str, appearance: WindowAppearance, align: ui::Align) {
    let node: ui::Node<String> = ui::vstack()
        .align(align)
        .child(ui::text("Holiday photo").title())
        .child(
            ui::image(
                ui::ImageRef::key("lake"),
                ui::Alt::text("A photo of the lake"),
            )
            .key("lake"),
        )
        .into();
    let image = view_scene(
        appearance,
        node,
        LAKE,
        gradient_png,
        true,
        340.0,
        CAPPING_ROOM,
    );
    assert_matches_reference(&references(), name, &image, Tolerance::EXACT);
}

#[test]
fn a_box_the_room_caps_stands_at_the_start_of_its_column_light() {
    capped_box(
        "view-capped-start-light",
        WindowAppearance::Light,
        ui::Align::Start,
    );
}

#[test]
fn a_box_the_room_caps_stands_at_the_start_of_its_column_dark() {
    capped_box(
        "view-capped-start-dark",
        WindowAppearance::Dark,
        ui::Align::Start,
    );
}

#[test]
fn a_box_the_room_caps_stands_in_the_middle_of_a_centred_column_light() {
    capped_box(
        "view-capped-center-light",
        WindowAppearance::Light,
        ui::Align::Center,
    );
}

#[test]
fn a_box_the_room_caps_stands_in_the_middle_of_a_centred_column_dark() {
    capped_box(
        "view-capped-center-dark",
        WindowAppearance::Dark,
        ui::Align::Center,
    );
}
