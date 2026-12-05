// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{
    Element, Entity, Hsla, IntoElement, KeyDownEvent, Keystroke, Modifiers, Render, TestAppContext,
    VisualTestContext, WindowAppearance, accesskit::Node, point, px,
};
use image::{Rgba as Pixel, RgbaImage};
use torchsnap_platform::Opener;
use torchsnap_platform::fake::Fake;
use torchsnap_ui::a11y::Role;
use torchsnap_ui::image::render_image_from_rgba;

use super::*;

/// A picture that is cheap to make, so the tests of motion and input do
/// not rasterise the emblem.
fn solid(_: Hsla, side: u32, _: f32) -> Option<RenderImage> {
    Some(render_image_from_rgba(RgbaImage::from_pixel(
        side,
        side,
        Pixel([200, 80, 40, 255]),
    )))
}

static FAILED_ATTEMPTS: AtomicUsize = AtomicUsize::new(0);

fn broken(_: Hsla, _: u32, _: f32) -> Option<RenderImage> {
    FAILED_ATTEMPTS.fetch_add(1, Ordering::SeqCst);
    None
}

/// The window root: the link at the right edge, as on the General page.
struct Host {
    emblem: Entity<EmblemLink>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .items_end()
            .pt(px(40.))
            .pr(px(40.))
            .child(self.emblem.clone())
    }
}

struct Rig {
    fake: Fake,
    emblem: Entity<EmblemLink>,
}

fn rig_with(
    fake: Fake,
    rasteriser: Rasteriser,
    cx: &mut TestAppContext,
) -> (Rig, &mut VisualTestContext) {
    let opener = fake.platform().opener;
    rig_with_opener(fake, opener, false, rasteriser, cx)
}

/// `rig_with` over `opener` in place of the fake's.
fn rig_with_opener(
    fake: Fake,
    opener: Arc<dyn Opener>,
    core_pool: bool,
    rasteriser: Rasteriser,
    cx: &mut TestAppContext,
) -> (Rig, &mut VisualTestContext) {
    let opener = if core_pool {
        cx.update(|cx| OpenerJobs::new(opener, cx))
    } else {
        OpenerJobs::on_test_executor(opener)
    };
    let (host, cx) = cx.add_window_view(|_, cx| Host {
        emblem: cx.new(|cx| EmblemLink::with_rasteriser(opener, rasteriser, cx)),
    });
    let emblem = cx.update(|_, cx| host.read(cx).emblem.clone());
    cx.run_until_parked();
    draw(cx);
    (Rig { fake, emblem }, cx)
}

fn rig_over(opener: Arc<dyn Opener>, cx: &mut TestAppContext) -> (Rig, &mut VisualTestContext) {
    cx.update(crate::test_support::app::on_core);
    rig_with_opener(Fake::new(), opener, true, solid, cx)
}

fn rig(cx: &mut TestAppContext) -> (Rig, &mut VisualTestContext) {
    rig_with(Fake::new(), solid, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(selector).expect(selector)
}

/// How far the picture sits below the top of the emblem's box, in points.
fn picture_offset(cx: &mut VisualTestContext) -> f32 {
    f32::from(
        bounds(cx, "general-emblem-image").origin.y - bounds(cx, "general-emblem-box").origin.y,
    )
}

/// Debug bounds are whole pixels on the test platform, so offsets agree
/// to within one point.
fn near(measured: f32, expected: f32) -> bool {
    (measured - expected).abs() <= 1.0
}

/// The offset of the picture at rest, from the geometry alone.
fn resting_offset() -> f32 {
    0.0
}

fn hover_on(cx: &mut VisualTestContext, selector: &'static str) {
    let target = bounds(cx, selector).center();
    move_pointer(cx, target);
}

fn click_on(cx: &mut VisualTestContext, selector: &'static str) {
    let target = bounds(cx, selector).center();
    cx.simulate_click(target, Modifiers::none());
}

fn move_pointer(cx: &mut VisualTestContext, to: gpui::Point<gpui::Pixels>) {
    cx.simulate_mouse_move(to, None, Modifiers::none());
}

fn hover_emblem(cx: &mut VisualTestContext) {
    hover_on(cx, "general-emblem-box");
}

fn press_key(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse(key).expect("the test names a valid key"),
        is_held: false,
        prefer_character_input: false,
    });
}

fn focus_link(rig: &Rig, cx: &mut VisualTestContext) {
    let handle = cx.update(|_, cx| rig.emblem.read(cx).focus_handle().clone());
    cx.update(|window, cx| window.focus(&handle, cx));
    draw(cx);
}

fn settle(cx: &mut VisualTestContext, time: Duration) {
    cx.executor().advance_clock(time);
    draw(cx);
}

// =========================================================
// The geometry
// =========================================================

#[test]
fn the_picture_is_rasterised_at_the_size_it_is_drawn() {
    assert_eq!(raster_side(1.0), 95);
    assert_eq!(raster_side(2.0), 189);
    assert!(raster_side(1.5) > raster_side(1.0) && raster_side(1.5) < raster_side(2.0));
}

#[test]
fn the_owl_stays_inside_its_headroom_at_the_peak_of_the_rise() {
    let travel = lift_points();
    let (_, bezier) = RISE;
    let peak = (0..=1000)
        .map(|step| bezier.at(step as f32 / 1000.0) * travel)
        .fold(f32::MIN, f32::max);
    let headroom = HEADROOM * OWL.3 * scale();
    assert!(peak > travel && peak < headroom, "{peak} of {headroom}");
}

// =========================================================
// Resting, hover and the rise
// =========================================================

#[gpui::test]
fn at_rest_the_emblem_shows_its_frame_and_no_address(cx: &mut TestAppContext) {
    let (_, cx) = rig(cx);
    assert!(near(picture_offset(cx), resting_offset()));
    assert!(cx.debug_bounds("general-emblem-address").is_none());
}

#[gpui::test]
fn hovering_lifts_the_owl_and_shows_the_address_and_leaving_settles_it(cx: &mut TestAppContext) {
    let (_, cx) = rig(cx);
    hover_emblem(cx);
    draw(cx);
    settle(cx, RISE.0);
    assert!(near(picture_offset(cx), resting_offset() - lift_points()));
    assert!(cx.debug_bounds("general-emblem-address").is_some());

    move_pointer(cx, point(px(1.), px(1.)));
    draw(cx);
    settle(cx, SETTLE.0);
    assert!(near(picture_offset(cx), resting_offset()));
    assert!(cx.debug_bounds("general-emblem-address").is_none());
}

#[gpui::test]
fn the_owl_overshoots_its_lift_on_the_way_up_but_stays_inside_the_headroom(
    cx: &mut TestAppContext,
) {
    let (_, cx) = rig(cx);
    hover_emblem(cx);
    draw(cx);
    // The curve peaks at 57 % of the rise, 103 ms in.
    settle(cx, Duration::from_millis(103));
    let risen = resting_offset() - picture_offset(cx);
    let headroom = HEADROOM * OWL.3 * scale();
    assert!(risen > lift_points(), "{risen} has not overshot");
    assert!(risen < headroom, "{risen} leaves the headroom {headroom}");
}

#[gpui::test]
fn the_rise_starts_at_the_first_frame_and_not_before(cx: &mut TestAppContext) {
    let (_, cx) = rig(cx);
    hover_emblem(cx);
    draw(cx);
    assert!(
        near(picture_offset(cx), resting_offset()),
        "the owl has not moved yet"
    );
    assert!(
        cx.debug_bounds("general-emblem-address").is_some(),
        "the address shows at once"
    );
}

#[gpui::test]
fn under_reduce_motion_the_owl_stays_down_and_the_address_still_shows(cx: &mut TestAppContext) {
    let (_, cx) = rig(cx);
    cx.update(|_, cx| Theme::set_reduce_motion(true, cx));
    hover_emblem(cx);
    draw(cx);
    settle(cx, RISE.0);
    assert!(near(picture_offset(cx), resting_offset()));
    assert!(cx.debug_bounds("general-emblem-address").is_some());
}

// =========================================================
// The address belongs to the link
// =========================================================

#[gpui::test]
fn the_emblem_does_not_move_when_the_address_appears(cx: &mut TestAppContext) {
    let (_, cx) = rig(cx);
    let at_rest = bounds(cx, "general-emblem-box");
    hover_emblem(cx);
    draw(cx);
    assert_eq!(bounds(cx, "general-emblem-box"), at_rest);
}

#[gpui::test]
fn the_pointer_can_move_onto_the_address_and_click_it(cx: &mut TestAppContext) {
    let (rig, cx) = rig(cx);
    hover_emblem(cx);
    draw(cx);
    hover_on(cx, "general-emblem-address");
    draw(cx);
    assert!(
        cx.debug_bounds("general-emblem-address").is_some(),
        "the address stays under the pointer"
    );

    click_on(cx, "general-emblem-address");

    assert!(
        rig.fake
            .calls()
            .contains(&"Opener::open_url https://torchsnap.app/".to_owned())
    );
}

// =========================================================
// Opening the website
// =========================================================

#[gpui::test]
fn a_click_on_the_emblem_opens_the_website(cx: &mut TestAppContext) {
    let (rig, cx) = rig(cx);
    click_on(cx, "general-emblem-box");
    assert!(
        rig.fake
            .calls()
            .contains(&"Opener::open_url https://torchsnap.app/".to_owned())
    );
}

#[gpui::test]
fn a_failing_opener_is_logged_and_the_link_stays(cx: &mut TestAppContext) {
    let fake = Fake::new();
    fake.fail("Opener::open_url");
    let (rig, cx) = rig_with(fake, solid, cx);

    let records = crate::test_support::log_capture::logged_during(|| {
        click_on(cx, "general-emblem-box");
    });

    assert!(cx.debug_bounds("general-emblem-box").is_some());
    assert!(
        rig.fake
            .calls()
            .iter()
            .any(|call| call.starts_with("Opener::open_url"))
    );
    assert!(
        records.iter().any(|record| record.level == log::Level::Warn
            && record
                .message
                .starts_with("cannot open https://torchsnap.app/")),
        "{records:?}"
    );
}

#[gpui::test]
async fn the_website_reaches_the_opener_off_the_test_thread(cx: &mut TestAppContext) {
    use crate::test_support::probe_opener::ProbeOpener;
    use futures::StreamExt as _;
    cx.executor().allow_parking();
    let (probe, mut seen) = ProbeOpener::new(false);
    let (_rig, cx) = rig_over(probe, cx);

    click_on(cx, "general-emblem-box");
    let thread = seen.next().await.expect("the opener ran");
    cx.run_until_parked();

    assert_ne!(thread, std::thread::current().id());
}

#[gpui::test]
async fn a_panicking_opener_leaves_the_link_in_place(cx: &mut TestAppContext) {
    use crate::test_support::probe_opener::ProbeOpener;
    use futures::StreamExt as _;
    cx.executor().allow_parking();
    let (probe, mut seen) = ProbeOpener::new(true);
    let (_rig, cx) = rig_over(probe, cx);

    click_on(cx, "general-emblem-box");
    seen.next().await.expect("the opener ran");
    cx.run_until_parked();

    assert!(cx.debug_bounds("general-emblem-box").is_some());
}

// =========================================================
// The keyboard
// =========================================================

#[gpui::test]
fn enter_and_space_on_the_focused_link_open_the_website(cx: &mut TestAppContext) {
    let (rig, cx) = rig(cx);
    focus_link(&rig, cx);
    for key in ["enter", "space"] {
        press_key(cx, key);
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: Keystroke::parse(key).expect("a valid key"),
        });
    }
    let opened = rig
        .fake
        .calls()
        .iter()
        .filter(|call| call.starts_with("Opener::open_url"))
        .count();
    assert_eq!(opened, 2);
}

#[gpui::test]
fn the_link_is_a_tab_stop(cx: &mut TestAppContext) {
    let (rig, cx) = rig(cx);
    let order = crate::shell::testing::tab_order(cx, true);
    let own = cx.update(|_, cx| rig.emblem.read(cx).focus_handle().clone());
    assert_eq!(order, [own]);
}

#[gpui::test]
fn keyboard_focus_lifts_the_owl_and_shows_the_address(cx: &mut TestAppContext) {
    let (rig, cx) = rig(cx);
    focus_link(&rig, cx);
    press_key(cx, "shift");
    draw(cx);
    settle(cx, RISE.0);
    assert!(near(picture_offset(cx), resting_offset() - lift_points()));
    assert!(cx.debug_bounds("general-emblem-address").is_some());
}

#[gpui::test]
fn a_click_alone_does_not_keep_the_owl_up_once_the_pointer_leaves(cx: &mut TestAppContext) {
    let (_, cx) = rig(cx);
    click_on(cx, "general-emblem-box");
    draw(cx);
    move_pointer(cx, point(px(1.), px(1.)));
    draw(cx);
    settle(cx, SETTLE.0);
    assert!(near(picture_offset(cx), resting_offset()));
    assert!(cx.debug_bounds("general-emblem-address").is_none());
}

#[gpui::test]
fn after_a_click_the_next_key_press_counts_as_keyboard_focus(cx: &mut TestAppContext) {
    let (_, cx) = rig(cx);
    click_on(cx, "general-emblem-box");
    move_pointer(cx, point(px(1.), px(1.)));
    press_key(cx, "shift");
    draw(cx);
    assert!(
        cx.debug_bounds("general-emblem-address").is_some(),
        "the focus ring and the address follow GPUI's focus-visible rule together"
    );
}

// =========================================================
// Assistive technology
// =========================================================

#[test]
fn the_emblem_is_a_link_named_by_its_address_and_describing_where_it_leads() {
    let accessible = link_accessible();
    assert_eq!(accessible.role, Role::Link);
    assert_eq!(accessible.label.as_deref(), Some("torchsnap.app"));
    assert_eq!(
        accessible.description.as_deref(),
        Some("Opens the Torchsnap website in your browser")
    );
}

#[gpui::test]
fn the_rendered_link_carries_that_name(cx: &mut TestAppContext) {
    let (_, cx) = rig(cx);
    let mut node = Node::new(Role::Link);
    cx.update(|_, _| {
        let link = link_accessible().apply(div().id("probe"));
        assert_eq!(Element::a11y_role(&link), Some(Role::Link));
        Element::write_a11y_info(&link, &mut node);
    });
    assert_eq!(node.label(), Some("torchsnap.app"));
}

// =========================================================
// The picture
// =========================================================

/// A square with a transparent border, standing in for an emblem.
fn disc() -> RgbaImage {
    let mut image = RgbaImage::new(21, 21);
    for y in 7..14 {
        for x in 7..14 {
            image.put_pixel(x, y, Pixel([10, 20, 30, 255]));
        }
    }
    image
}

#[test]
fn a_rim_surrounds_the_opaque_parts_in_the_rim_colour_and_keeps_them_on_top() {
    let rim = AppColors::dark().emblem_rim;
    let rimmed = with_rim(disc(), rim, 1.0);

    assert_eq!(rimmed.get_pixel(10, 10), &Pixel([10, 20, 30, 255]));
    let beside = rimmed.get_pixel(6, 10);
    assert!(beside.0[3] > 0, "the rim reaches beside the picture");
    assert!(
        beside.0[0] > beside.0[2],
        "the cream is warmer than blue, not swapped: {beside:?}"
    );
    assert_eq!(rimmed.get_pixel(0, 0).0[3], 0, "the rim fades out");
}

#[test]
fn the_picture_is_the_frame_and_the_owls_rise_at_the_size_it_is_drawn() {
    let side = raster_side(2.0);
    let picture = rasterise(gpui::transparent_black(), side, 2.0).expect("the emblem rasterises");
    let picture = rgba_from_render_image(&picture).expect("one frame");
    let (width, height) = picture.dimensions();
    assert!(near(width as f32, 2.0 * EMBLEM_WIDTH), "{width} wide");
    assert!(near(height as f32, 2.0 * picture_height()), "{height} high");
}

#[test]
fn the_crop_puts_the_frame_at_the_corner_and_leaves_what_the_file_lacks_transparent() {
    // Each pixel of this file says where it stands, so the crop shows
    // which part of the file it took. The file is half the size of the
    // emblem file's own pixels.
    let side = 512_u32;
    let pixels = side as f32 / SOURCE_SIDE;
    let file = RgbaImage::from_fn(side, side, |x, y| {
        image::Rgba([(x % 256) as u8, (y % 256) as u8, 7, 255])
    });
    let cropped = crop_to_frame(&file, side);
    let (x, y, width, height) = frame();
    assert_eq!(cropped.width(), (width * pixels).round() as u32);
    assert_eq!(
        cropped.height(),
        ((height + LIFT * OWL.3) * pixels).round() as u32
    );
    let (left, top) = ((x * pixels).round() as i64, (y * pixels).round() as i64);
    // The frame reaches past the file's left edge and its top edge.
    assert!(left < 0 && top < 0, "the frame starts at {left}, {top}");
    assert_eq!(cropped.get_pixel(0, 0).0[3], 0);
    let (at_x, at_y) = (50_u32, 60_u32);
    let source = file.get_pixel(
        (i64::from(at_x) + left) as u32,
        (i64::from(at_y) + top) as u32,
    );
    assert_eq!(cropped.get_pixel(at_x, at_y), source);
}

#[test]
fn a_transparent_rim_is_not_added_to_the_picture() {
    let rimmed = rasterise(gpui::transparent_black(), 64, 2.0).expect("the emblem rasterises");
    let plain = rgba_from_render_image(&rimmed).expect("one frame");
    let corner = plain.get_pixel(0, 0);
    assert_eq!(corner.0[3], 0, "nothing is drawn in the corner: {corner:?}");
}

#[test]
fn the_emblem_has_a_cream_rim_above_its_ears_in_dark_and_none_in_light() {
    let side = raster_side(2.0);
    let light = rgba_from_render_image(
        &rasterise(AppColors::light().emblem_rim, side, 2.0).expect("the emblem rasterises"),
    )
    .expect("one frame");
    let dark = rgba_from_render_image(
        &rasterise(AppColors::dark().emblem_rim, side, 2.0).expect("the emblem rasterises"),
    )
    .expect("one frame");

    // Pixels the rim paints are transparent in the plain picture and
    // cream, not blue-shifted, in the rimmed one.
    let rimmed_only: Vec<&Pixel<u8>> = dark
        .pixels()
        .zip(light.pixels())
        .filter(|(rimmed, plain)| plain.0[3] == 0 && rimmed.0[3] > 40)
        .map(|(rimmed, _)| rimmed)
        .collect();
    assert!(rimmed_only.len() > 100, "{} rim pixels", rimmed_only.len());
    assert!(
        rimmed_only
            .iter()
            .all(|pixel| pixel.0[0] >= pixel.0[2] && pixel.0[0] > 200),
        "every rim pixel is cream"
    );
}

#[gpui::test]
fn the_picture_arrives_once_and_a_change_of_appearance_makes_a_new_one(cx: &mut TestAppContext) {
    let (rig, cx) = rig(cx);
    let first = cx.update(|_, cx| rig.emblem.read(cx).shown.clone());
    assert!(first.is_some(), "the picture was made off the main thread");

    cx.update(|_, cx| Theme::force(WindowAppearance::Dark, cx));
    draw(cx);
    cx.run_until_parked();
    draw(cx);
    let (second, key) = cx.update(|_, cx| {
        let view = rig.emblem.read(cx);
        (view.shown.clone(), view.wanted.clone())
    });
    let second = second.expect("a picture for the dark appearance");
    assert!(!Arc::ptr_eq(&first.expect("shown before"), &second));
    assert_eq!(
        key.expect("a wanted picture").source,
        rim_key(AppColors::dark().emblem_rim)
    );
}

#[gpui::test]
fn two_changes_before_the_pictures_arrive_keep_the_latest(cx: &mut TestAppContext) {
    let (rig, cx) = rig(cx);
    cx.update(|_, cx| Theme::force(WindowAppearance::Dark, cx));
    draw(cx);
    cx.update(|_, cx| Theme::force(WindowAppearance::Light, cx));
    draw(cx);
    cx.run_until_parked();
    draw(cx);
    let (wanted, ready) = cx.update(|_, cx| {
        let view = rig.emblem.read(cx);
        (view.wanted.clone().expect("wanted"), view.shown.clone())
    });
    assert_eq!(wanted.source, rim_key(AppColors::light().emblem_rim));
    assert!(ready.is_some());
}

#[gpui::test]
fn a_picture_that_cannot_be_made_is_not_retried_every_frame(cx: &mut TestAppContext) {
    FAILED_ATTEMPTS.store(0, Ordering::SeqCst);
    let (rig, cx) = rig_with(Fake::new(), broken, cx);
    for _ in 0..5 {
        draw(cx);
        cx.run_until_parked();
    }
    assert_eq!(FAILED_ATTEMPTS.load(Ordering::SeqCst), 1);
    assert!(cx.update(|_, cx| rig.emblem.read(cx).shown.is_none()));
    assert!(
        cx.debug_bounds("general-emblem-box").is_some(),
        "the box keeps its size without a picture"
    );
}

// =========================================================
// The focus ring
// =========================================================

#[test]
#[cfg_attr(
    not(target_os = "macos"),
    ignore = "needs the macOS screenshot harness, see 01M8AC4Q09H5QT3HCNJJA67E5C-run-the-screenshot-harness-and-its-tests-on-linux.md"
)]
fn the_focus_ring_shows_round_the_picture_and_not_under_it() {
    use torchsnap_ui::test_support::screenshot::{Scene, capture};

    let ring_pixels = |tab_stops: usize| {
        let colour = std::rc::Rc::new(std::cell::Cell::new(gpui::Rgba::default()));
        let drive_colour = colour.clone();
        let image = capture(Scene::new(
            gpui::size(px(320.), px(160.)),
            WindowAppearance::Light,
            |_: &mut gpui::App| {},
            |_: &mut Window, cx: &mut gpui::App| {
                let opener = OpenerJobs::on_test_executor(Fake::new().platform().opener);
                let emblem = cx.new(|cx| EmblemLink::with_rasteriser(opener, solid, cx));
                cx.new(|_| Host { emblem })
            },
            move |cx: &mut gpui::HeadlessAppContext, handle: &gpui::WindowHandle<Host>| {
                drive_colour.set(cx.update(|cx| theme::palette(cx).focus_ring.into()));
                cx.run_until_parked();
                cx.update_window((*handle).into(), |_, window, cx| {
                    if tab_stops > 0 {
                        window.dispatch_keystroke(
                            Keystroke::parse("tab").expect("tab is a valid key"),
                            cx,
                        );
                        window.focus_next(cx);
                    }
                })
                .expect("the window is open");
                cx.run_until_parked();
            },
        ));
        let ring = colour.get();
        let near = |channel: u8, expected: f32| (f32::from(channel) - expected * 255.).abs() <= 3.;
        image
            .pixels()
            .filter(|pixel| {
                near(pixel[0], ring.r) && near(pixel[1], ring.g) && near(pixel[2], ring.b)
            })
            .count()
    };

    let (before, after) = (ring_pixels(0), ring_pixels(1));
    assert!(
        after > before + 100,
        "{before} ring pixels before Tab, {after} after"
    );
}

#[gpui::test]
fn the_focus_ring_stands_the_reach_off_the_picture(cx: &mut TestAppContext) {
    use torchsnap_ui::focus_ring::REACH;
    use torchsnap_ui::test_support::ring::{keyboard_input, ring_quad};

    let (rig, cx) = rig(cx);
    let picture = bounds(cx, "general-emblem-box");
    assert!(ring_quad(cx).is_none(), "no ring before the focus");
    keyboard_input(cx);
    cx.update(|window, cx| {
        let focus = rig.emblem.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    draw(cx);
    let (ring, radius) = ring_quad(cx).expect("a ring after the keyboard focus");
    // The link's bounds hold the picture and the room for its address,
    // with 2 pt of padding round them, so the ring reaches 2 pt beyond them
    // and stands the full reach off the picture.
    let link = bounds(cx, "general-emblem");
    let beyond = px(REACH - 2.);
    assert_eq!(ring.origin, link.origin - gpui::point(beyond, beyond));
    assert_eq!(ring.size, link.size + gpui::size(beyond * 2., beyond * 2.));
    assert_eq!(ring.origin.y, picture.origin.y - px(REACH));
    // Concentric with the link's rounded corners, which the ring lies 2 pt
    // beyond.
    assert_eq!(radius, FOCUS_RADIUS + REACH - FOCUS_PADDING);
}
