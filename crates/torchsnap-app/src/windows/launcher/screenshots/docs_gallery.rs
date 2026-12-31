// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The docs gallery: one picture per UI kit building block, drawn by the
//! same renderer as the screenshot tests, for the docs site.
//!
//! A scene is the launcher with a view, as a gadget author would build
//! that view from the kit's public builders. The pictures are written to
//! a directory, never compared: no reference exists, so no change of a
//! scene's text can fail a test. The tests are ignored, which keeps them
//! out of `just test` and `just test-visual`; `just docs-gallery` runs
//! them.
//!
//! A picture shows the launcher as it appears on screen: the default
//! Snappy standing on the card, and the card with the search field above
//! and the footer below. The scenes are grouped as the docs pages are, one
//! file a group, and a picture is named `<group>-<block>`.

mod collections;
mod controls;
mod facts;
mod gadget_rows;
mod layout;
mod primitives;
mod rows;
mod scene_launcher;
mod system_fixture;
mod text_blocks;
mod views;
mod web;

use super::super::actions::{MoveSelection, ViewSelectionMove};
use super::super::mascot_data::{MascotData, ORIGINAL};
use super::super::mascot_lifecycle::PreparedMascot;
use super::super::{CARD_TOP_OFFSET, CARD_WIDTH, SHADOW_PADDING};
use super::*;
use crate::shared::launcher_parts::mascot::{self, MascotMode, MascotPlacement};
use crate::test_support::mascot_set::dir_store;
use crate::test_support::screenshots::{docs_gallery_dir, write_both};
use crate::views::content_images::{ContentImages, MAX_GADGET_CACHE_BYTES};
use std::cell::Cell;
use std::rc::Rc;
use torchsnap_gadget_ui::encode_tree;
use torchsnap_gadget_ui_host::model::Caps;
use torchsnap_gadget_ui_host::{FromWire, Root};
use torchsnap_ui::layout::Card;

// =========================================================
// What a scene is
// =========================================================

/// What the gallery shows of one building block.
struct GalleryScene {
    /// The file stem of the pictures: `<name>-light.png`, `<name>-dark.png`.
    name: &'static str,
    /// What the user typed to reach the view. It stands in the search
    /// field of the picture.
    query: &'static str,
    /// The part of the query that opens the view, as a gadget's prefix.
    prefix: &'static str,
    /// The view as the gadget sends it.
    tree: fn() -> Tree,
    /// How the selection moves from where the launcher puts it when the
    /// view opens: a step and how often to take it.
    moves: &'static [(ViewSelectionMove, usize)],
    /// The view's placeholders show: the picture is taken after the wait
    /// the host holds them back for.
    loading: bool,
    /// The pictures the gadget sends with the view, by key.
    images: fn() -> Vec<(&'static str, Vec<u8>)>,
    /// Keys pressed after the view opened and its selection moved.
    keystrokes: &'static [&'static str],
    /// Where the pointer rests, and whether its button is down.
    pointer: Option<Pointer>,
    /// The device pixels a gadget's pictures may take in a second, when
    /// the scene lowers the limit to show a picture that waits for its
    /// turn.
    decode_budget: Option<u64>,
    /// Which Snappy stands on the card, and how.
    figure: FigureSpec,
}

/// A pointer at a place of the card, in points from the card's top left
/// corner.
#[derive(Clone, Copy)]
struct Pointer {
    x: f32,
    y: f32,
    pressed: bool,
}

/// A view that sends no pictures.
fn no_images() -> Vec<(&'static str, Vec<u8>)> {
    Vec::new()
}

impl GalleryScene {
    /// A scene whose view opens with its first stop selected.
    const fn new(
        name: &'static str,
        query: &'static str,
        prefix: &'static str,
        tree: fn() -> Tree,
    ) -> Self {
        Self {
            name,
            query,
            prefix,
            tree,
            moves: &[],
            loading: false,
            images: no_images,
            keystrokes: &[],
            pointer: None,
            decode_budget: None,
            figure: FigureSpec::DEFAULT,
        }
    }

    /// The scene with its placeholders showing.
    const fn loading(self) -> Self {
        Self {
            loading: true,
            ..self
        }
    }

    /// The scene whose gadget sends `images` with the view.
    const fn with_images(self, images: fn() -> Vec<(&'static str, Vec<u8>)>) -> Self {
        Self { images, ..self }
    }

    /// The scene after `keystrokes`, such as Tab to move the focus into
    /// the view.
    const fn pressing(self, keystrokes: &'static [&'static str]) -> Self {
        Self { keystrokes, ..self }
    }

    /// The scene with `figure` on the card instead of the plain Snappy.
    const fn with_figure(self, figure: FigureSpec) -> Self {
        Self { figure, ..self }
    }
}

/// Writes the pictures of `scene`, light and dark.
fn write(scene: &GalleryScene) {
    write_both(&docs_gallery_dir(), scene.name, |appearance| {
        picture(appearance, scene)
    });
}

// =========================================================
// Helpers of the scenes
// =========================================================

// These shape the scenes' trees. A gadget author writes the same
// primitives as struct literals; they are not kit API.

/// An icon of the bundled set in `size` and `color`.
fn glyph(name: &str, size: IconSize, color: Color) -> Tree {
    Tree::from(IconProps {
        icon: hero(name),
        size,
        color,
        color_in: Default::default(),
        label: None,
    })
}

/// `children` side by side, `gap` points apart, centred on the cross axis.
fn row(gap: f32, children: Vec<Tree>) -> Tree {
    Tree::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align: Align::Center,
            gap: Space::Points(gap),
            ..Layout::default()
        },
        children,
        ..DivProps::default()
    })
}

/// [`stack`] as a tree.
fn stacked(gap: f32, children: Vec<Tree>) -> Tree {
    Tree::from(stack(gap, children))
}

/// `child` in a cell `width` points wide, so the cells of several rows
/// line up.
fn cell(width: f32, child: Tree) -> Tree {
    Tree::from(DivProps {
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(width),
                height: Size::Auto,
            },
            shrink: 0.0,
            ..Sizing::default()
        },
        children: vec![child],
        ..DivProps::default()
    })
}

/// Padding of `x` points at the sides and `y` above and below.
fn padding(x: f32, y: f32) -> Edges<f32> {
    Edges {
        top: y,
        right: x,
        bottom: y,
        left: x,
    }
}

/// `tree`, the view's root `div`, asking for the launcher's whole view
/// area with a least height of 100 % (ADR 49), so a spacer in it has room
/// to push what follows to the area's bottom or into its middle.
fn whole_area(mut tree: Tree) -> Tree {
    if let Primitive::Div(root) = &mut tree {
        root.sizing.min.height = Size::Fraction(1.0);
    }
    tree
}

/// Unix seconds `minutes` before the moment of the rendering, plus half
/// a minute so a relative text reads a whole number of minutes.
fn minutes_ago(minutes: i64) -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is past 1970")
        .as_secs() as i64;
    now - minutes * 60 - 30
}

/// `tree` as the host holds a gadget's view: encoded to the JSON a gadget
/// sends, checked as a launcher view with the host's caps, then made a
/// [`ViewTree`] with its markdown parsed. A tree the check refuses is an
/// error carrying the refusal, so no picture shows what a gadget could not
/// send. The scenes' icons are bundled ones and emoji, which the renderer
/// draws without a picture, so no icon gate runs.
fn checked_with_markdown(tree: &Tree) -> Result<Arc<ViewTree>, String> {
    let wire = encode_tree(tree, |message| Ok(message.clone()))
        .map_err(|error| format!("the scene's tree does not encode: {error}"))?;
    let primitive = Primitive::<String>::from_wire(&wire, Root::View, &Caps::HOST)
        .map_err(|refusal| format!("the host refuses the scene's tree: {refusal}"))?;
    Ok(Arc::new(ViewTree::from_checked(
        primitive,
        |sources| ParsedMarkdown {
            documents: sources
                .iter()
                .map(|(path, source)| (path.clone(), Arc::new(torchsnap_markdown::parse(source))))
                .collect(),
            links: HashMap::new(),
        },
        |_| HashMap::new(),
    )))
}

// =========================================================
// The picture of a scene
// =========================================================

/// The launcher showing `scene`'s view, as it appears on screen with the
/// default Snappy on the card.
fn picture(appearance: WindowAppearance, scene: &GalleryScene) -> RgbaImage {
    let backend = Arc::new(ViewFixtureBackend {
        route_prefix: Some(scene.prefix),
        ..ViewFixtureBackend::default()
    });
    let in_setup = Arc::clone(&backend);
    let (query, moves, loading) = (scene.query, scene.moves, scene.loading);
    let (keystrokes, pointer, decode_budget) =
        (scene.keystrokes, scene.pointer, scene.decode_budget);
    let images: HashMap<ImageSource, Arc<[u8]>> = (scene.images)()
        .into_iter()
        .map(|(key, bytes)| (ImageSource::Key(key.into()), Arc::from(bytes)))
        .collect();
    let view = checked_with_markdown(&(scene.tree)())
        .unwrap_or_else(|refusal| panic!("scene {}: {refusal}", scene.name));
    let radius = Rc::new(Cell::new(0.0));
    let radius_in_drive = Rc::clone(&radius);
    let card_bounds = Rc::new(Cell::new(None));
    let card_bounds_in_drive = Rc::clone(&card_bounds);
    let snappy = Figure::load(scene.figure);
    let shown = snappy.prepared.clone();
    let window = capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::super::tests::test_settings(cx);
            let services =
                LauncherServices::without_gadgets(in_setup, launcher_session, settings, cx)
                    .on_test_executor();
            cx.set_global(services);
        },
        move |window: &mut Window, cx: &mut App| {
            cx.new(|cx| {
                let mut launcher = Launcher::new(window, cx);
                launcher.mascot = Some(shown);
                if let Some(budget) = decode_budget {
                    let jobs = super::super::session::services(cx).jobs.clone();
                    launcher.content_images = cx
                        .new(|_| ContentImages::with_limits(jobs, MAX_GADGET_CACHE_BYTES, budget));
                }
                launcher
            })
        },
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    radius_in_drive.set(f32::from(Card::corner_radius(cx)));
                    launcher.set_query(query, window, cx);
                })
                .expect("the window is open");
            cx.run_until_parked();
            backend.deliver(with_images(scene_update(1, Some(view), None, 0), images));
            // The keys take a grid's columns from a drawn frame.
            draw_frames(cx, handle, 3);
            for &(step, times) in moves {
                for _ in 0..times {
                    handle
                        .update(cx, |_, window, cx| {
                            window.dispatch_action(Box::new(MoveSelection(step)), cx);
                        })
                        .expect("the window is open");
                    draw_frames(cx, handle, 1);
                }
            }
            for keystroke in keystrokes {
                // Not through `handle.update`: that holds the launcher's lease,
                // which the key's own handler takes.
                cx.update_window((*handle).into(), |_, window, cx| {
                    window.dispatch_keystroke(
                        gpui::Keystroke::parse(keystroke).expect("a keystroke that parses"),
                        cx,
                    );
                })
                .expect("the window is open");
                draw_frames(cx, handle, 2);
            }
            if let Some(pointer) = pointer {
                let at = point(
                    px(SHADOW_PADDING + pointer.x),
                    px(CARD_TOP_OFFSET + pointer.y),
                );
                cx.update_window((*handle).into(), |_, window, cx| {
                    window.dispatch_event(
                        gpui::InputEvent::to_platform_input(gpui::MouseMoveEvent {
                            position: at,
                            pressed_button: None,
                            modifiers: gpui::Modifiers::none(),
                        }),
                        cx,
                    );
                    if pointer.pressed {
                        window.dispatch_event(
                            gpui::InputEvent::to_platform_input(gpui::MouseDownEvent {
                                button: gpui::MouseButton::Left,
                                position: at,
                                modifiers: gpui::Modifiers::none(),
                                click_count: 1,
                                first_mouse: false,
                            }),
                            cx,
                        );
                    }
                })
                .expect("the window is open");
                draw_frames(cx, handle, 2);
            }
            if loading {
                // The placeholders start their wait in the first frame that
                // draws them and show once it is over.
                draw_frames(cx, handle, 2);
                cx.advance_clock(torchsnap_ui::loading::LOADING_DELAY);
            }
            cx.run_until_parked();
            let card = handle
                .update(cx, |launcher, _, _| launcher.card_bounds.get())
                .expect("the window is open")
                .expect("the card was drawn");
            card_bounds_in_drive.set(Some(card));
        },
    ));
    // A view shorter than the area leaves the card shorter than the window,
    // so the picture is cut where the card ends.
    rows::card_picture(rows::LauncherCapture {
        window,
        radius: radius.get(),
        card: card_bounds.get().expect("the drive read the card's bounds"),
        figure: snappy,
    })
}

/// `update`, a view's update, with `images` as the bytes the gadget sends
/// under their keys.
fn with_images(update: ViewMessage, images: HashMap<ImageSource, Arc<[u8]>>) -> ViewMessage {
    match update {
        ViewMessage::Update {
            session,
            version,
            tree,
            refused,
            failed,
            covered,
            effects,
            stamp,
            gadget_initiated,
            entry,
            subscribes_selection,
            ..
        } => ViewMessage::Update {
            session,
            version,
            tree,
            refused,
            failed,
            covered,
            effects,
            stamp,
            gadget_initiated,
            entry,
            subscribes_selection,
            images: Arc::new(
                images
                    .into_iter()
                    .map(|(source, bytes)| (source, crate::ports::launcher::Picture::Held(bytes)))
                    .collect(),
            ),
        },
        other => other,
    }
}

// =========================================================
// The figure on the card
// =========================================================

/// The scale of the test platform's window: pixels to a point.
const SCALE: u32 = 2;

/// Which Snappy stands on the card, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FigureSpec {
    variant: &'static str,
    mode: MascotMode,
}

impl FigureSpec {
    /// The plain Snappy in the centre, as the launcher shows it by default.
    const DEFAULT: Self = Self::new(ORIGINAL, MascotMode::Center);

    const fn new(variant: &'static str, mode: MascotMode) -> Self {
        Self { variant, mode }
    }
}

/// A [`FigureSpec`] as the launcher shows it, and its pixels, which tell
/// the picture where the figure is.
struct Figure {
    prepared: PreparedMascot,
    placement: MascotPlacement,
    /// The file the launcher decoded, at one pixel to a pixel of the
    /// window.
    pixels: RgbaImage,
}

impl Figure {
    fn load(spec: FigureSpec) -> Self {
        let store = dir_store();
        let data = MascotData::load(&store).expect("the export's data files are readable");
        let info = data.info(spec.variant).cloned();
        let mode = spec.mode;
        let file_size = mascot::file_size_for(mode.size(), SCALE as f32);
        let name = mascot::image_name(spec.variant, file_size);
        let bytes = store.read(&name).expect("the export has the variant");
        let mut pixels = image::load_from_memory_with_format(&bytes, image::ImageFormat::WebP)
            .expect("the variant decodes")
            .into_rgba8();
        // The launcher shows the sidekick mirrored, so the figure's alpha
        // has to lie mirrored too, or the headroom is cut for the wrong
        // side of the figure.
        if mode == MascotMode::Sidekick {
            image::imageops::flip_horizontal_in_place(&mut pixels);
        }
        let placement = mascot::place(mode, info.as_ref(), CARD_WIDTH);
        let image = mascot::decode(&store, &name, mode == MascotMode::Sidekick)
            .expect("the variant decodes");
        Self {
            prepared: PreparedMascot {
                mode,
                variant: spec.variant.into(),
                info,
                image,
                file_size,
                random: false,
            },
            placement,
            pixels,
        }
    }
}

/// The launcher card of `window` with Snappy on it, without the window's
/// margin: the headroom above the figure's head, the room for the shadow
/// and the sides. The test window is opaque black around the card, which
/// would show as a dark frame on the docs page, so everything outside the
/// card and the figure is transparent, the card's corners are rounded by
/// `radius` and the figure's edges are blended with what lies behind the
/// picture and not with black.
fn card_with_snappy(window: RgbaImage, radius: f32, snappy: &Figure) -> RgbaImage {
    let left = SHADOW_PADDING as u32 * SCALE;
    let top = CARD_TOP_OFFSET.round() as u32 * SCALE;
    let width = CARD_WIDTH as u32 * SCALE;
    let card_height = window.height() - top - left;
    let card = round_corners(
        image::imageops::crop_imm(&window, left, top, width, card_height).to_image(),
        radius * SCALE as f32,
    );

    let mut headroom = RgbaImage::new(width, top);
    let mut first_row = top;
    for (x, y, pixel) in headroom.enumerate_pixels_mut() {
        if let Some(figure) = figure_pixel(&window, snappy, left + x, y) {
            *pixel = figure;
            first_row = first_row.min(y);
        }
    }

    let mut result = RgbaImage::new(width, card_height + top - first_row);
    image::imageops::replace(
        &mut result,
        &image::imageops::crop_imm(&headroom, 0, first_row, width, top - first_row).to_image(),
        0,
        0,
    );
    image::imageops::replace(&mut result, &card, 0, i64::from(top - first_row));
    result
}

/// The figure's own colour and alpha at the pixel `(x, y)` of `window`, a
/// pixel above the card, or `None` where the figure leaves the window
/// empty. Above the card the window is black and the figure is drawn over
/// it, so a pixel there is the figure's colour times its alpha. The alpha
/// is the decoded file's, which lies on the window's pixels one to one.
fn figure_pixel(window: &RgbaImage, snappy: &Figure, x: u32, y: u32) -> Option<image::Rgba<u8>> {
    let card_left = i64::from(SHADOW_PADDING as u32 * SCALE);
    let origin_x = card_left + (snappy.placement.left * SCALE as f32).round() as i64;
    let origin_y = ((CARD_TOP_OFFSET + snappy.placement.top) * SCALE as f32).round() as i64;
    let source = (i64::from(x) - origin_x, i64::from(y) - origin_y);
    let alpha = match (u32::try_from(source.0), u32::try_from(source.1)) {
        (Ok(sx), Ok(sy)) if sx < snappy.pixels.width() && sy < snappy.pixels.height() => {
            snappy.pixels.get_pixel(sx, sy)[3]
        }
        _ => 0,
    };
    if alpha == 0 {
        return None;
    }
    let blended = window.get_pixel(x, y);
    let mut pixel = image::Rgba([0, 0, 0, alpha]);
    for channel in 0..3 {
        let colour = f32::from(blended[channel]) * 255.0 / f32::from(alpha);
        pixel.0[channel] = colour.min(255.0).round() as u8;
    }
    Some(pixel)
}

/// `card` with the corners outside `radius` transparent. A corner pixel's
/// colour is the card's blended with the black behind it by the share the
/// card covers; dividing the share out gives the card's own colour back,
/// so the transparent edge has no dark fringe.
fn round_corners(mut card: RgbaImage, radius: f32) -> RgbaImage {
    let (width, height) = (card.width() as f32, card.height() as f32);
    for (x, y, pixel) in card.enumerate_pixels_mut() {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        let in_corner_box =
            (x < radius || x > width - radius) && (y < radius || y > height - radius);
        if !in_corner_box {
            continue;
        }
        let corner_x = if x < radius { radius } else { width - radius };
        let corner_y = if y < radius { radius } else { height - radius };
        let distance = (x - corner_x).hypot(y - corner_y);
        let covered = (radius - distance + 0.5).clamp(0.0, 1.0);
        if covered >= 1.0 {
            continue;
        }
        for channel in &mut pixel.0[..3] {
            *channel = (f32::from(*channel) / covered.max(0.01)).min(255.0).round() as u8;
        }
        pixel.0[3] = (covered * 255.0).round() as u8;
    }
    card
}

// =========================================================
// The scenes and their tests
// =========================================================

/// One ignored test per scene, so the recipe renders them in parallel
/// processes.
macro_rules! gallery_tests {
    ($($test:ident => $scene:expr),+ $(,)?) => {
        $(
            #[test]
            #[ignore = "writes the docs gallery pictures; `just docs-gallery` runs it"]
            fn $test() {
                write(&$scene);
            }
        )+
    };
}

#[cfg(test)]
#[path = "docs_gallery_tests.rs"]
mod tests;

/// The same for the pictures of the docs site's own file names, which the
/// rows scenes write into the site folder.
macro_rules! site_tests {
    ($($test:ident => $scene:expr),+ $(,)?) => {
        $(
            #[test]
            #[ignore = "writes the docs site pictures; `just docs-gallery` runs it"]
            fn $test() {
                rows::write(&$scene);
            }
        )+
    };
}

/// The Dictionary's view for `dict laufen`, written beside the pictures of
/// the other gadgets' views. The tree is the one the launcher scenes of
/// `dictionary.rs` draw, which mirror the gadget's `DictView`.
const GADGET_DICTIONARY: GalleryScene =
    GalleryScene::new("gadget-dictionary", "dict laufen", "dict ", || {
        super::dictionary::tree(super::dictionary::DictScene::Laufen)
    });

// =========================================================
// The showcase picture
// =========================================================
//
// The three windows of the picture in `assets/showcase/`, each with its
// own costume of Snappy.

/// The Dictionary's view for `dict werwolf`, with the werewolf on it.
const SHOWCASE_DICTIONARY: GalleryScene =
    GalleryScene::new("showcase-dictionary", "dict werwolf", "dict ", || {
        super::dictionary::tree(super::dictionary::DictScene::Werwolf)
    })
    .with_figure(FigureSpec::new("werewolf", MascotMode::Center));

/// The app search in front of the picture, with the torch bearer on it.
#[test]
#[ignore = "writes the showcase's app search picture; `just docs-gallery` runs it"]
fn docs_gallery_showcase_app_launcher() {
    rows::write(&rows::SHOWCASE_APP_LAUNCHER);
}

site_tests! {
    docs_gallery_site_launcher => rows::LAUNCHER,
    docs_gallery_site_mascot_cosplay => rows::MASCOT_COSPLAY,
    docs_gallery_site_mascot_sidekick => rows::MASCOT_SIDEKICK,
    docs_gallery_site_search => rows::SEARCH,
    docs_gallery_site_gadget_app_launcher => rows::GADGET_APP_LAUNCHER,
    docs_gallery_site_gadget_system_preferences => rows::GADGET_SYSTEM_PREFERENCES,
    docs_gallery_site_gadget_builtin_commands => rows::GADGET_BUILTIN_COMMANDS,
    docs_gallery_site_gadget_system_commands => rows::GADGET_SYSTEM_COMMANDS,
    docs_gallery_site_gadget_awake => rows::GADGET_AWAKE,
    docs_gallery_site_gadget_bangs => rows::GADGET_BANGS,
    docs_gallery_site_gadget_open_url => rows::GADGET_OPEN_URL,
    docs_gallery_site_gadget_zerotier => rows::GADGET_ZEROTIER,
}

/// The same for the pictures of a gadget's view, which run the launcher
/// over the gadget itself.
macro_rules! view_site_tests {
    ($($test:ident => $scene:expr),+ $(,)?) => {
        $(
            #[test]
            #[ignore = "writes the docs site pictures; `just docs-gallery` runs it"]
            fn $test() {
                views::write(&$scene);
            }
        )+
    };
}

view_site_tests! {
    docs_gallery_site_gadget_calculator => views::GADGET_CALCULATOR,
    docs_gallery_site_gadget_emoji_picker => views::GADGET_EMOJI_PICKER,
    docs_gallery_site_gadget_calendar => views::GADGET_CALENDAR,
    docs_gallery_site_gadget_clipboard_manager => views::GADGET_CLIPBOARD_MANAGER,
}

/// The pictures of the view's height (ADR 49), which run the launcher over
/// the gadget itself and land in the gallery directory.
macro_rules! view_height_tests {
    ($($test:ident => $scene:expr),+ $(,)?) => {
        $(
            #[test]
            #[ignore = "writes the view height pictures; `just docs-gallery` runs it"]
            fn $test() {
                views::write_in_gallery(&$scene);
            }
        )+
    };
}

/// The Emoji Picker's window of the showcase picture in
/// `assets/showcase/`, which the picture's own HTML places beside the
/// other windows.
#[test]
#[ignore = "writes the showcase's emoji picture; `just docs-gallery` runs it"]
fn docs_gallery_showcase_emoji_picker() {
    views::write_in_gallery(&views::SHOWCASE_EMOJI_PICKER);
}

view_height_tests! {
    docs_gallery_view_height_emoji_few => views::VIEW_HEIGHT_EMOJI_FEW,
    docs_gallery_view_height_calculator_fresh => views::VIEW_HEIGHT_CALCULATOR_FRESH,
    docs_gallery_view_height_clipboard_short => views::VIEW_HEIGHT_CLIPBOARD_SHORT,
}

/// The Calculator's view of `view-height-calculator-fresh` before its
/// first tree: the card of one placeholder row it grows from.
#[test]
#[ignore = "writes the view height pictures; `just docs-gallery` runs it"]
fn docs_gallery_view_height_placeholder() {
    views::write_waiting(
        &views::VIEW_HEIGHT_CALCULATOR_FRESH,
        "view-height-placeholder",
    );
}

/// The same for the gadget pictures of the website, which `web.rs` frames
/// with the card's shadow.
macro_rules! web_tests {
    ($($test:ident => $scene:expr),+ $(,)?) => {
        $(
            #[test]
            #[ignore = "writes the website pictures; `just docs-gallery` runs it"]
            fn $test() {
                web::write(&$scene);
            }
        )+
    };
}

web_tests! {
    docs_gallery_web_emoji_picker => web::WEB_EMOJI_PICKER,
    docs_gallery_web_calculator => web::WEB_CALCULATOR,
    docs_gallery_web_bangs => web::WEB_BANGS,
}

gallery_tests! {
    docs_gallery_gadget_dictionary => GADGET_DICTIONARY,
    docs_gallery_showcase_dictionary => SHOWCASE_DICTIONARY,
    docs_gallery_primitives_div => primitives::DIV,
    docs_gallery_primitives_div_grid => primitives::DIV_GRID,
    docs_gallery_primitives_icon => primitives::ICON,
    docs_gallery_primitives_image => primitives::IMAGE,
    docs_gallery_primitives_actionable => primitives::ACTIONABLE,
    docs_gallery_primitives_actionable_pressed => primitives::ACTIONABLE_PRESSED,
    docs_gallery_primitives_tabgroup => primitives::TABGROUP,
    docs_gallery_primitives_overlay => primitives::OVERLAY,
    docs_gallery_primitives_animate => primitives::ANIMATE,
    docs_gallery_primitives_virtual_list => primitives::VIRTUAL_LIST,
    docs_gallery_primitives_virtual_grid => primitives::VIRTUAL_GRID,
    docs_gallery_layout_column => layout::COLUMN,
    docs_gallery_layout_group => layout::GROUP,
    docs_gallery_layout_card => layout::CARD,
    docs_gallery_layout_scroll_area => layout::SCROLL_AREA,
    docs_gallery_layout_dividers => layout::DIVIDERS,
    docs_gallery_text_text => text_blocks::TEXT,
    docs_gallery_text_long_text => text_blocks::LONG_TEXT,
    docs_gallery_text_code => text_blocks::CODE,
    docs_gallery_text_markdown => text_blocks::MARKDOWN,
    docs_gallery_text_time => text_blocks::TIME,
    docs_gallery_collections_list => collections::LIST,
    docs_gallery_collections_list_with_detail => collections::LIST_WITH_DETAIL,
    docs_gallery_collections_grid => collections::GRID,
    docs_gallery_collections_sections => collections::SECTIONS,
    docs_gallery_collections_placeholders => collections::PLACEHOLDERS,
    docs_gallery_collections_placeholders_detail => collections::PLACEHOLDERS_DETAIL,
    docs_gallery_controls_button => controls::BUTTON,
    docs_gallery_controls_badge => controls::BADGE,
    docs_gallery_controls_progress => controls::PROGRESS,
    docs_gallery_controls_spinner => controls::SPINNER,
    docs_gallery_controls_empty_state => controls::EMPTY_STATE,
    docs_gallery_controls_dialog => controls::DIALOG,
    docs_gallery_controls_status_line => controls::STATUS_LINE,
    docs_gallery_facts_weather => facts::WEATHER,
}
