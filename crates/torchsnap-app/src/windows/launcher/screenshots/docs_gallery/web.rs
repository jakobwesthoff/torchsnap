// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget pictures of the website's landing page: the Emoji Picker,
//! the Calculator and Bangs, each with the Snappy the website chose for it.
//!
//! The docs show the bare card. The website shows the card as it floats on
//! screen, with its shadow on a transparent margin, framed as the earlier
//! pictures were (the Tauri app's, taken on 2026-05-05): the figure's head
//! at the top edge, 52 points beside the card and 68 below it, so a picture
//! is 1568 pixels wide as they are.
//!
//! The renderer draws the window over opaque black, which hides a dark
//! shadow. The shadow is drawn a second time on its own: a window that
//! holds only an empty card at the launcher card's place and size, once
//! over black and once over white. The two give the colour and coverage of
//! everything the card draws around itself (the hairline border and the two
//! drop shadows, as the app draws them). The launcher's own pixels fill the
//! card, and the figure goes on top.

use gpui::{Bounds, Context, IntoElement, ParentElement, Pixels, Render, Styled, div};
use image::Rgba;

use super::gadget_rows;
use super::native_rows;
use super::rows::{self, LauncherCapture, Prepared, RowsScene, SYSTEM_ICONS};
use super::system_fixture::{FixturePane, SystemFixture, system};
use super::views::{self, Opening, ViewScene};
use super::*;

/// A picture of the website, by the scene that draws it.
pub(super) enum WebShot {
    /// Rows the gadgets answer the query with.
    Rows(RowsScene),
    /// A gadget's view.
    View(ViewScene),
}

/// What a picture of the website shows.
pub(super) struct WebScene {
    /// The file stem the website gives the picture in both themes.
    pub name: &'static str,
    pub shot: WebShot,
}

// =========================================================
// The scenes
// =========================================================

/// The Emoji Picker after `:part`, with the pirate Snappy.
pub(super) const WEB_EMOJI_PICKER: WebScene = WebScene {
    name: "app-torchsnap-emoji-picker",
    shot: WebShot::View(ViewScene {
        name: "web-emoji-picker",
        query: ":part",
        opening: Opening::Prefix,
        setup: views::emoji_picker_setup,
        seed: |_| Ok(()),
        moves: &[],
        figure: FigureSpec::new("pirate-nsfw", MascotMode::Center),
    }),
};

/// The Calculator's inline result for `2^32 - 1`, with the Snappy that
/// holds out two pills.
pub(super) const WEB_CALCULATOR: WebScene = WebScene {
    name: "app-torchsnap-calculator",
    shot: WebShot::Rows(
        RowsScene::gadgets(
            "web-calculator",
            "2^32 - 1",
            views::calculator_setup,
            gadget_rows::calculator_is_done,
            None,
        )
        .with_figure(FigureSpec::new(
            "round-shades-two-pills",
            MascotMode::Center,
        )),
    ),
};

/// The System Settings panes the Bangs picture lists below the bang: the
/// ones the earlier picture showed, in its order.
pub(super) static WEB_BANGS_SYSTEM: SystemFixture = SystemFixture {
    apps: &[],
    panes: &[
        FixturePane {
            id: "com.apple.Print-Scan-Settings.extension",
            name: "Printers & Scanners",
        },
        FixturePane {
            id: "com.apple.systempreferences.AppleIDSettings",
            name: "Apple Account",
        },
        FixturePane {
            id: "com.apple.Appearance-Settings.extension",
            name: "Appearance",
        },
        FixturePane {
            id: "com.apple.AirDrop-Handoff-Settings.extension",
            name: "AirDrop & Handoff",
        },
        FixturePane {
            id: "com.apple.Coverage-Settings.extension",
            name: "AppleCare & Warranty",
        },
    ],
};

/// Bangs sending `pantine` to crates.io, with the cyborg Snappy. The panes
/// match `pantine` by their names and the gadget's keywords, and nucleo
/// reads `!crates` as "does not contain crates", which every pane passes.
pub(super) const WEB_BANGS: WebScene = WebScene {
    name: "app-torchsnap-bangs",
    shot: WebShot::Rows(
        RowsScene::gadgets(
            "web-bangs",
            "pantine !crates",
            gadget_rows::bangs_and_system_preferences,
            |answer| gadget_rows::bangs_and_panes_are_done(&native_rows::rows_of(answer)),
            Some(SYSTEM_ICONS),
        )
        .over(&WEB_BANGS_SYSTEM)
        .with_figure(FigureSpec::new(
            "battle-scarred-cyborg-2-nsfw",
            MascotMode::Center,
        )),
    ),
};

// =========================================================
// Writing the pictures
// =========================================================

/// Where the pictures go: `web-gadgets/<theme>/<name>.png` in the gallery
/// directory, the layout of the website's `src/assets/gadgets/`, so one
/// copy of the folder replaces the pictures there.
pub(super) fn web_dir(gallery: &std::path::Path) -> std::path::PathBuf {
    gallery.join("web-gadgets")
}

/// Writes `image`'s pictures in both themes into `directory`.
fn write_themes(
    directory: &std::path::Path,
    name: &str,
    image: impl Fn(WindowAppearance) -> RgbaImage,
) {
    for (appearance, theme) in [
        (WindowAppearance::Light, "light"),
        (WindowAppearance::Dark, "dark"),
    ] {
        let folder = directory.join(theme);
        std::fs::create_dir_all(&folder).expect("the picture's folder can be created");
        image(appearance)
            .save(folder.join(format!("{name}.png")))
            .expect("the PNG can be written");
    }
}

/// Writes the pictures of `scene`, light and dark. A scene this system
/// cannot draw writes nothing and says why, as the docs' rows scenes do.
pub(super) fn write(scene: &WebScene) {
    let directory = web_dir(&docs_gallery_dir());
    match &scene.shot {
        WebShot::Rows(rows_scene) => {
            let backend = match rows::prepare(rows_scene, system()) {
                Prepared::Ready(backend) => Arc::new(backend),
                Prepared::Skipped(reason) => {
                    rows::note_skip(rows_scene.name, &reason);
                    return;
                }
                Prepared::Failed(why) => {
                    panic!("docs gallery: {} cannot be drawn: {why}", rows_scene.name)
                }
            };
            write_themes(&directory, scene.name, |appearance| {
                let capture = rows::capture_window(appearance, rows_scene, Arc::clone(&backend));
                web_picture(appearance, &capture)
            });
        }
        WebShot::View(view_scene) => {
            let gadgets = views::start(view_scene).unwrap_or_else(|why| {
                panic!("docs gallery: {} cannot be drawn: {why}", view_scene.name)
            });
            write_themes(&directory, scene.name, |appearance| {
                let backend = Arc::clone(&gadgets.launcher);
                let capture = views::capture_window(appearance, view_scene, backend);
                web_picture(appearance, &capture)
            });
        }
    }
}

/// Writes the pictures of a rows scene that lists settings panes with a
/// stand-in icon for each, into `stand-in/web-gadgets/` of the gallery
/// directory, to check the layout away from a Mac.
pub(super) fn write_stand_in(scene: &WebScene) {
    let WebShot::Rows(rows_scene) = &scene.shot else {
        panic!("{} shows a view, which needs no stand-in", scene.name);
    };
    let backend = Arc::new(rows::stand_in_backend(rows_scene));
    let directory = web_dir(&docs_gallery_dir().join("stand-in"));
    write_themes(&directory, scene.name, |appearance| {
        let capture = rows::capture_window(appearance, rows_scene, Arc::clone(&backend));
        web_picture(appearance, &capture)
    });
}

// =========================================================
// The picture
// =========================================================

/// The room the picture leaves beside the card, in pixels: 52 points. The
/// earlier pictures leave 51 points beside the card's one point border.
pub(super) const SIDE_MARGIN: u32 = 52 * SCALE;

/// The room the picture leaves below the card, in pixels: 68 points, the
/// side margin and the 16 points the far shadow falls down by.
pub(super) const BOTTOM_MARGIN: u32 = 68 * SCALE;

/// The card of `capture` with its shadow and the figure, framed for the
/// website.
fn web_picture(appearance: WindowAppearance, capture: &LauncherCapture) -> RgbaImage {
    let plate = shadow_plate(appearance, capture.card);
    let card = card_pixels(capture.card);
    let mut canvas = plate.clone();

    // Inside the card the window drew it opaque, content and all. Where the
    // plate's card is not opaque, at the rounded corners, the plate holds
    // the corner's edge over a transparent background.
    for y in card.top..card.bottom.min(capture.window.height()) {
        for x in card.left..card.right {
            if plate.get_pixel(x, y)[3] == u8::MAX {
                let mut pixel = *capture.window.get_pixel(x, y);
                pixel[3] = u8::MAX;
                canvas.put_pixel(x, y, pixel);
            }
        }
    }

    // Above the card only the figure is taken from the window. Below the
    // card's top edge the window drew the figure's feet over the card,
    // which the loop above took over.
    let mut head = card.top;
    for y in 0..card.top {
        for x in 0..canvas.width() {
            if let Some(figure) = figure_pixel(&capture.window, &capture.figure, x, y) {
                let below = *canvas.get_pixel(x, y);
                canvas.put_pixel(x, y, over(figure, below));
                head = head.min(y);
            }
        }
    }

    let frame = web_frame(card, head);
    assert!(
        frame.right <= canvas.width() && frame.bottom <= canvas.height(),
        "the plate holds the picture's margins: {frame:?} in {}x{}",
        canvas.width(),
        canvas.height()
    );
    let mut picture = image::imageops::crop_imm(
        &canvas,
        frame.left,
        frame.top,
        frame.right - frame.left,
        frame.bottom - frame.top,
    )
    .to_image();
    fade_edges(&mut picture);
    picture
}

/// How far in from the picture's sides and bottom the shadow fades out, in
/// pixels.
pub(super) const FADE: u32 = 16 * SCALE;

/// Fades the shadow out towards the sides and the bottom of `picture`. The
/// shadow still covers a few percent where the margin ends, which would
/// show as a straight edge on a light page.
pub(super) fn fade_edges(picture: &mut RgbaImage) {
    let (width, height) = picture.dimensions();
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        let distance = x.min(width - 1 - x).min(height - 1 - y);
        if distance < FADE {
            let share = (distance as f32 + 0.5) / FADE as f32;
            pixel[3] = (f32::from(pixel[3]) * share).round() as u8;
        }
    }
}

/// A rectangle of pixels, its right and bottom edges exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PixelBox {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

/// The card's bounds in points as the window's pixels.
pub(super) fn card_pixels(card: Bounds<Pixels>) -> PixelBox {
    let pixel = |points: Pixels| (f32::from(points) * SCALE as f32).round() as u32;
    PixelBox {
        left: pixel(card.origin.x),
        top: pixel(card.origin.y),
        right: pixel(card.origin.x + card.size.width),
        bottom: pixel(card.origin.y + card.size.height),
    }
}

/// The part of the window the website shows of a card at `card` whose
/// figure's head reaches up to the row `head`.
pub(super) fn web_frame(card: PixelBox, head: u32) -> PixelBox {
    PixelBox {
        left: card.left - SIDE_MARGIN,
        top: head,
        right: card.right + SIDE_MARGIN,
        bottom: card.bottom + BOTTOM_MARGIN,
    }
}

/// `top` drawn over `below`, both with straight (not premultiplied) alpha.
pub(super) fn over(top: Rgba<u8>, below: Rgba<u8>) -> Rgba<u8> {
    let top_alpha = f32::from(top[3]) / 255.0;
    let below_alpha = f32::from(below[3]) / 255.0 * (1.0 - top_alpha);
    let alpha = top_alpha + below_alpha;
    if alpha <= 0.0 {
        return Rgba([0, 0, 0, 0]);
    }
    let mut pixel = Rgba([0, 0, 0, (alpha * 255.0).round() as u8]);
    for channel in 0..3 {
        let colour =
            (f32::from(top[channel]) * top_alpha + f32::from(below[channel]) * below_alpha) / alpha;
        pixel[channel] = colour.round().min(255.0) as u8;
    }
    pixel
}

// =========================================================
// The shadow plate
// =========================================================

/// An empty card at `card` on a backdrop of one colour.
struct Plate {
    card: Bounds<Pixels>,
    backdrop: gpui::Hsla,
}

impl Render for Plate {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().relative().size_full().bg(self.backdrop).child(
            Card::new("plate")
                .absolute()
                .left(self.card.origin.x)
                .top(self.card.origin.y)
                .w(self.card.size.width)
                .h(self.card.size.height),
        )
    }
}

/// What the card at `card` draws around itself in `appearance`, on a
/// transparent background: the plate drawn over black and over white, and
/// the two told apart by [`matte`]. The plate is as wide as the launcher's
/// window and reaches the shadow's room below the card.
fn shadow_plate(appearance: WindowAppearance, card: Bounds<Pixels>) -> RgbaImage {
    let height = f32::from(card.origin.y + card.size.height) + 2.0 * SHADOW_PADDING;
    let draw = |backdrop: gpui::Hsla| {
        capture(Scene::new(
            size(px(WINDOW_WIDTH), px(height)),
            appearance,
            move |cx: &mut App| torchsnap_ui::theme::set_appearance(appearance, cx),
            move |_: &mut Window, cx: &mut App| cx.new(|_| Plate { card, backdrop }),
            |_: &mut HeadlessAppContext, _: &WindowHandle<Plate>| {},
        ))
    };
    matte(&draw(gpui::black()), &draw(gpui::white()))
}

/// The colour and coverage of a layer drawn once over black and once over
/// white. Over black a pixel is the layer's colour times its coverage; over
/// white the white shows through by the share the layer leaves uncovered,
/// so the difference of the two is that share.
pub(super) fn matte(over_black: &RgbaImage, over_white: &RgbaImage) -> RgbaImage {
    assert_eq!(over_black.dimensions(), over_white.dimensions());
    let mut layer = RgbaImage::new(over_black.width(), over_black.height());
    for (x, y, pixel) in layer.enumerate_pixels_mut() {
        let (black, white) = (over_black.get_pixel(x, y), over_white.get_pixel(x, y));
        let uncovered: f32 = (0..3)
            .map(|channel| f32::from(white[channel]) - f32::from(black[channel]))
            .sum::<f32>()
            / 3.0;
        let alpha = (255.0 - uncovered).clamp(0.0, 255.0);
        if alpha < 0.5 {
            continue;
        }
        for channel in 0..3 {
            let colour = f32::from(black[channel]) * 255.0 / alpha;
            pixel[channel] = colour.round().min(255.0) as u8;
        }
        pixel[3] = alpha.round() as u8;
    }
    layer
}
