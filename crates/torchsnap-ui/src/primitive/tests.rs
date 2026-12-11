// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{AppContext, InteractiveElement, TestAppContext, VisualTestContext, px};
use torchsnap_ui_kit::primitives::{Layout, Sizing};
use torchsnap_ui_kit::text::Line;
use torchsnap_ui_kit::tokens::{Axis, Color, Overflow, OverflowMode, Step, TextSize};
use torchsnap_ui_kit::{Actions, Dimensions, Primitive, Size};

use super::animate::SLIDE_LEAD;
use super::look::{in_state, look_in, refinement};
use super::text::highlight_ranges;
use super::time::LiveTime;
use super::*;
use crate::controls::testing::{click_selector, paints_background};
use crate::test_support::probe;
use crate::theme::{Colors, Metrics, Theme};
use torchsnap_ui_kit::tokens::{BorderSides, Look, Scale, States, Style};

fn line(text: &str) -> Line {
    Line::new(text).expect("a test's line fits")
}

/// A host that records the commands it runs, with the path and slot they
/// came from, and reports `selected` for the keys it is given and
/// `selected_row` and `reveal` for every list or grid.
#[derive(Default)]
struct TestHost {
    ran: RefCell<Vec<String>>,
    ran_at: RefCell<Vec<(String, torchsnap_ui_kit::Slot)>>,
    selected: Vec<String>,
    /// The keys it reports focused.
    focused: Vec<String>,
    selected_row: std::cell::Cell<Option<u32>>,
    /// The reveal generation of every list or grid; a test moving
    /// `selected_row` by key bumps it.
    reveal: std::cell::Cell<u64>,
    /// Seconds the clock stands past its start.
    later: std::cell::Cell<i64>,
    /// The paths of the images it was asked for.
    images: RefCell<Vec<String>>,
    /// The sides, in points, of the icon pictures it was asked for.
    icon_sides: RefCell<Vec<f32>>,
    /// The paths of the actionables the pointer moved over.
    pointed: RefCell<Vec<String>>,
    /// Gives no markdown document, as an owner whose tree came without one.
    no_documents: bool,
    /// The area it names for a modal overlay.
    modal_area: Option<ModalArea>,
    /// Every picture it is asked for failed; otherwise each is loading.
    pictures_fail: bool,
    /// Every picture it is asked for is decoded to this one, which wins
    /// over `pictures_fail`.
    decoded: Option<Arc<gpui::RenderImage>>,
    /// The tree it owns shows an overlay, as an owner with a keyboard
    /// knows from its walk.
    overlay: bool,
    /// When the bars of the tree's scroll views show.
    scrollbars: ScrollbarVisibility,
    /// The SVG file every picture icon is the template icon of.
    template_icon: Option<std::path::PathBuf>,
}

impl TestHost {
    /// Selects row `index` as a key would, which reveals it.
    fn select_by_key(&self, index: u32) {
        self.selected_row.set(Some(index));
        self.reveal.set(self.reveal.get() + 1);
    }

    fn picture(&self) -> Picture {
        if let Some(decoded) = &self.decoded {
            Picture::Ready(Arc::clone(decoded))
        } else if self.pictures_fail {
            Picture::Failed
        } else {
            Picture::Loading
        }
    }
}

/// The key of the node at `path`: its last segment.
fn key_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

impl TreeOwner<String> for TestHost {
    fn run(
        &self,
        path: &str,
        slot: torchsnap_ui_kit::Slot,
        action: &torchsnap_ui_kit::Action<String>,
        _: &mut Window,
        _: &mut App,
    ) {
        self.ran.borrow_mut().push(action.command.clone());
        self.ran_at.borrow_mut().push((path.to_owned(), slot));
    }

    fn dismiss(&self, _: &str, command: &String, _: &mut Window, _: &mut App) {
        self.ran.borrow_mut().push(command.clone());
    }

    fn actionable_state(&self, path: &str) -> ActionableState {
        ActionableState {
            selected: self
                .selected
                .iter()
                .any(|selected| selected == key_of(path)),
            focused: self.focused.iter().any(|focused| focused == key_of(path)),
        }
    }

    fn selected_index(&self, _: &str) -> Option<u32> {
        self.selected_row.get()
    }

    fn reveal(&self, _: &str) -> u64 {
        self.reveal.get()
    }

    fn overlay_shows(&self) -> bool {
        self.overlay
    }

    fn image(&self, path: &str, _: &ImageSource) -> Picture {
        self.images.borrow_mut().push(path.to_owned());
        self.picture()
    }

    fn icon_image(&self, _: &Icon, side: f32) -> Picture {
        self.icon_sides.borrow_mut().push(side);
        self.picture()
    }

    fn template_icon(&self, _: &Icon) -> Option<std::path::PathBuf> {
        self.template_icon.clone()
    }

    fn document(
        &self,
        _: &str,
        source: &torchsnap_ui_kit::text::Block,
    ) -> Option<Arc<torchsnap_markdown::Document>> {
        (!self.no_documents).then(|| Arc::new(torchsnap_markdown::parse(source)))
    }

    fn pointed(&self, path: &str, _: gpui::Point<gpui::Pixels>, _: &mut Window, _: &mut App) {
        self.pointed.borrow_mut().push(path.to_owned());
    }

    fn now(&self) -> Now {
        Now {
            unix_seconds: 1_764_201_600 + self.later.get(),
            utc_offset_seconds: 0,
        }
    }

    fn modal_area(&self) -> Option<ModalArea> {
        self.modal_area
    }

    fn scrollbars(&self) -> ScrollbarVisibility {
        self.scrollbars
    }
}

/// Draws the tree `tree` through the renderer in the probe.
fn draw(
    cx: &mut TestAppContext,
    host: Rc<TestHost>,
    tree: Primitive<String>,
) -> &mut VisualTestContext {
    let (_, cx) = probe(cx, move || {
        let owner = host.clone() as Rc<dyn TreeOwner<String>>;
        TreeElement::new("test", Arc::new(tree.clone()), owner).into_any_element()
    });
    cx
}

/// A `div` keyed `key` holding `children`.
fn keyed(
    key: &str,
    sizing: Sizing,
    overflow: Overflow,
    children: Vec<Primitive<String>>,
) -> Primitive<String> {
    Primitive::from(DivProps {
        key: Some(key.into()),
        sizing,
        overflow,
        children,
        ..DivProps::default()
    })
}

fn width(points: f32) -> Sizing {
    Sizing {
        size: Dimensions {
            width: Size::Points(points),
            height: Size::Points(20.0),
        },
        ..Sizing::default()
    }
}

fn laid_out_width(cx: &mut VisualTestContext, key: &'static str) -> f32 {
    let bounds = cx.debug_bounds(key).expect("the keyed div was laid out");
    f32::from(bounds.size.width)
}

/// An item 80 points wide inside a parent of 50: `item` keeps its
/// content's width unless `overflow` makes it a scroll container.
fn item_in_narrow_parent(overflow: Overflow) -> Primitive<String> {
    let content = keyed("content", width(80.0), Overflow::default(), Vec::new());
    let item = keyed("item", Sizing::default(), overflow, vec![content]);
    keyed("parent", width(50.0), Overflow::default(), vec![item])
}

#[gpui::test]
fn an_item_does_not_shrink_below_its_content(cx: &mut TestAppContext) {
    let cx = draw(
        cx,
        Rc::default(),
        item_in_narrow_parent(Overflow::default()),
    );
    assert_eq!(laid_out_width(cx, "item"), 80.0);
}

#[gpui::test]
fn a_scroll_container_shrinks_to_its_parent(cx: &mut TestAppContext) {
    let scrolls = Overflow {
        x: OverflowMode::Scroll,
        y: OverflowMode::Visible,
    };
    let cx = draw(cx, Rc::default(), item_in_narrow_parent(scrolls));
    assert_eq!(laid_out_width(cx, "item"), 50.0);
}

#[gpui::test]
fn a_growing_item_takes_the_free_room(cx: &mut TestAppContext) {
    let grows = keyed(
        "grows",
        Sizing {
            grow: 1.0,
            ..Sizing::default()
        },
        Overflow::default(),
        Vec::new(),
    );
    let fixed = keyed("fixed", width(50.0), Overflow::default(), Vec::new());
    let row = keyed("row", width(200.0), Overflow::default(), vec![grows, fixed]);
    let cx = draw(cx, Rc::default(), row);
    assert_eq!(laid_out_width(cx, "grows"), 150.0);
}

#[gpui::test]
fn a_vertical_div_stacks_its_children(cx: &mut TestAppContext) {
    let first = keyed("first", width(30.0), Overflow::default(), Vec::new());
    let second = keyed("second", width(30.0), Overflow::default(), Vec::new());
    let column = Primitive::from(DivProps {
        key: Some("column".into()),
        layout: Layout {
            axis: Axis::Vertical,
            gap: torchsnap_ui_kit::Space::Points(4.0),
            ..Layout::default()
        },
        children: vec![first, second],
        ..DivProps::default()
    });
    let cx = draw(cx, Rc::default(), column);
    let first = cx.debug_bounds("first").expect("laid out");
    let second = cx.debug_bounds("second").expect("laid out");
    assert_eq!(second.origin.y - first.origin.y, px(24.0));
}

// =========================================================
// Text in a row
// =========================================================

/// A sentence far wider on one line than the 240 point rows below.
const LONG_SENTENCE: &str = "A sentence long enough to wrap onto a second line in this row";

fn sentence(wrap: bool) -> Primitive<String> {
    Primitive::from(TextProps {
        text: torchsnap_ui_kit::text::Block::sanitized(LONG_SENTENCE),
        wrap,
        ..TextProps::default()
    })
}

/// A `div` keyed `key` that keeps its size, around `children`.
fn unshrinking(key: &str, children: Vec<Primitive<String>>) -> Primitive<String> {
    let sizing = Sizing {
        shrink: 0.0,
        ..Sizing::default()
    };
    keyed(key, sizing, Overflow::default(), children)
}

/// The width of `first` in a 240 point row keyed `row`, before a 40 point
/// box keyed `after` that keeps its width: the distance from the row's
/// left edge to the box's.
fn width_before_a_box(cx: &mut TestAppContext, first: Primitive<String>) -> f32 {
    let after = unshrinking(
        "after",
        vec![keyed(
            "after-content",
            width(40.0),
            Overflow::default(),
            Vec::new(),
        )],
    );
    let row = keyed("row", width(240.0), Overflow::default(), vec![first, after]);
    let cx = draw(cx, Rc::default(), row);
    let row = cx.debug_bounds("row").expect("the row was laid out");
    let after = cx.debug_bounds("after").expect("the box was laid out");
    f32::from(after.origin.x - row.origin.x)
}

/// The width of the sentence on one line: in a box that keeps its size
/// inside a row far wider than the line.
fn line_width(cx: &mut TestAppContext) -> f32 {
    let line = unshrinking("line", vec![sentence(true)]);
    let wide = keyed("wide", width(4000.0), Overflow::default(), vec![line]);
    let cx = draw(cx, Rc::default(), wide);
    laid_out_width(cx, "line")
}

#[gpui::test]
fn a_wrapping_text_in_a_row_shrinks_to_the_room_its_neighbours_leave(cx: &mut TestAppContext) {
    let line = line_width(cx);
    assert!(line > 240.0, "the sentence is wider than the row: {line}");
    let text = width_before_a_box(cx, sentence(true));
    assert_eq!(text, 200.0, "the row's 240 points less the 40 point box");
}

#[gpui::test]
fn a_text_that_does_not_wrap_keeps_its_line_in_a_row(cx: &mut TestAppContext) {
    let line = line_width(cx);
    let text = width_before_a_box(cx, sentence(false));
    assert_eq!(text, line);
}

#[gpui::test]
fn a_wrapping_text_in_a_div_that_does_not_shrink_keeps_its_line(cx: &mut TestAppContext) {
    let line = line_width(cx);
    let label = unshrinking("label", vec![sentence(true)]);
    let text = width_before_a_box(cx, label);
    assert_eq!(text, line);
}

// =========================================================
// Scroll containers
// =========================================================

/// A 100 by 100 `div` keyed `key` that scrolls by `overflow`, holding a
/// `div` keyed "tall" of `content_width` by `content_height` that does not
/// shrink, as a row would squeeze it to the pane's width.
fn scroller(
    key: &str,
    overflow: Overflow,
    content_width: f32,
    content_height: f32,
) -> Primitive<String> {
    let sized = |width, height| Sizing {
        size: Dimensions {
            width: Size::Points(width),
            height: Size::Points(height),
        },
        shrink: 0.0,
        ..Sizing::default()
    };
    let tall = keyed(
        "tall",
        sized(content_width, content_height),
        Overflow::default(),
        Vec::new(),
    );
    keyed(key, sized(100.0, 100.0), overflow, vec![tall])
}

fn scrolls_y(mode: OverflowMode) -> Overflow {
    Overflow {
        x: OverflowMode::Visible,
        y: mode,
    }
}

/// A window that draws the tree in `tree`, which a test swaps for a new
/// one and then notifies the view.
struct Swappable {
    tree: Rc<RefCell<Primitive<String>>>,
}

impl gpui::Render for Swappable {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let owner = Rc::new(TestHost::default()) as Rc<dyn TreeOwner<String>>;
        TreeElement::new("test", Arc::new(self.tree.borrow().clone()), owner)
    }
}

fn draw_swappable(
    cx: &mut TestAppContext,
    tree: Rc<RefCell<Primitive<String>>>,
) -> (gpui::Entity<Swappable>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(move |_, _| Swappable { tree });
    settle(cx);
    (view, cx)
}

/// Draws `view` again after its tree was swapped.
fn redraw(view: &gpui::Entity<Swappable>, cx: &mut VisualTestContext) {
    view.update(cx, |_, cx| cx.notify());
    settle(cx);
}

/// Delivers the frame the scrollbar asks for once it saw the layout.
fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
}

fn wheel_down(cx: &mut VisualTestContext, pixels: f32) {
    cx.simulate_event(gpui::ScrollEvent {
        position: gpui::point(px(50.0), px(50.0)),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-pixels))),
        ..Default::default()
    });
    settle(cx);
}

fn top_of(cx: &mut VisualTestContext, key: &'static str) -> f32 {
    f32::from(cx.debug_bounds(key).expect("laid out").origin.y)
}

#[gpui::test]
fn a_scrolling_div_keeps_its_offset_under_its_key_and_starts_over_under_a_new_one(
    cx: &mut TestAppContext,
) {
    let tree = Rc::new(RefCell::new(scroller(
        "pane",
        scrolls_y(OverflowMode::Auto),
        100.0,
        400.0,
    )));
    let (view, cx) = draw_swappable(cx, tree.clone());
    let start = top_of(cx, "tall");
    wheel_down(cx, 40.0);
    assert_eq!(top_of(cx, "tall"), start - 40.0);

    *tree.borrow_mut() = scroller("pane", scrolls_y(OverflowMode::Auto), 100.0, 400.0);
    redraw(&view, cx);
    assert_eq!(top_of(cx, "tall"), start - 40.0, "same key, same offset");

    *tree.borrow_mut() = scroller("other", scrolls_y(OverflowMode::Auto), 100.0, 400.0);
    redraw(&view, cx);
    assert_eq!(top_of(cx, "tall"), start, "a new key starts at the top");
}

#[gpui::test]
fn a_div_that_scrolls_both_ways_shows_a_bar_per_axis(cx: &mut TestAppContext) {
    let both = Overflow {
        x: OverflowMode::Auto,
        y: OverflowMode::Auto,
    };
    let tree = Rc::new(RefCell::new(scroller("pane", both, 400.0, 400.0)));
    let (_, cx) = draw_swappable(cx, tree);
    let vertical = cx
        .debug_bounds(crate::scroll::scrollbar::THUMB_SELECTOR)
        .expect("400 px in a 100 px pane needs a vertical thumb");
    let horizontal = cx
        .debug_bounds(crate::scroll::scrollbar::THUMB_SELECTOR_HORIZONTAL)
        .expect("400 px in a 100 px pane needs a horizontal thumb");
    assert_eq!(f32::from(vertical.size.height), 24.0);
    assert_eq!(f32::from(horizontal.size.width), 24.0);
    assert!(
        horizontal.origin.y > vertical.origin.y,
        "the horizontal bar runs along the bottom"
    );
}

#[gpui::test]
fn scroll_shows_its_track_with_nothing_to_scroll(cx: &mut TestAppContext) {
    let track = cx.update(|cx| {
        crate::theme::palette(cx)
            .text_secondary
            .opacity(crate::scroll::scrollbar::TRACK_OPACITY)
    });
    let short = |mode| Rc::new(RefCell::new(scroller("pane", scrolls_y(mode), 100.0, 40.0)));
    let (_, cx) = draw_swappable(cx, short(OverflowMode::Scroll));
    assert!(
        paints_background(cx, track),
        "scroll always shows its track"
    );
    assert!(
        cx.debug_bounds(crate::scroll::scrollbar::THUMB_SELECTOR)
            .is_none(),
        "nothing to scroll"
    );
}

#[gpui::test]
fn auto_shows_no_track_with_nothing_to_scroll(cx: &mut TestAppContext) {
    let track = cx.update(|cx| {
        crate::theme::palette(cx)
            .text_secondary
            .opacity(crate::scroll::scrollbar::TRACK_OPACITY)
    });
    let tree = Rc::new(RefCell::new(scroller(
        "pane",
        scrolls_y(OverflowMode::Auto),
        100.0,
        40.0,
    )));
    let (_, cx) = draw_swappable(cx, tree);
    assert!(!paints_background(cx, track));
}

/// A row keyed "entry" whose inner `div` takes the selection fill while the
/// actionable is selected.
fn selectable_entry() -> Primitive<String> {
    let inner = Primitive::from(DivProps {
        sizing: width(40.0),
        look: Look {
            selected: Some(Style {
                fill: Some(Color::Selection),
                ..Style::default()
            }),
            ..Look::default()
        },
        ..DivProps::default()
    });
    Primitive::from(ActionableProps {
        key: "entry".into(),
        label: line("Entry"),
        actions: Actions::new().primary("Open", "open".to_owned()),
        disabled: false,
        query_preview: None,
        child: inner,
    })
}

#[gpui::test]
fn a_div_takes_its_selected_look_from_the_actionable_above(cx: &mut TestAppContext) {
    let selection = Colors::light().selection;
    let host = Rc::new(TestHost {
        selected: vec!["entry".into()],
        ..TestHost::default()
    });
    let cx = draw(cx, host, selectable_entry());
    assert!(paints_background(cx, selection));
}

#[gpui::test]
fn an_unselected_actionable_leaves_the_base_look(cx: &mut TestAppContext) {
    let selection = Colors::light().selection;
    let cx = draw(cx, Rc::default(), selectable_entry());
    assert!(!paints_background(cx, selection));
}

#[gpui::test]
fn a_click_runs_the_primary_command(cx: &mut TestAppContext) {
    let host = Rc::new(TestHost::default());
    let cx = draw(cx, host.clone(), selectable_entry());
    click_selector(cx, "entry");
    assert_eq!(*host.ran.borrow(), ["open"]);
    assert_eq!(
        *host.ran_at.borrow(),
        [("test/entry".to_owned(), torchsnap_ui_kit::Slot::Primary)],
        "the owner learns the actionable's path and slot"
    );
}

#[gpui::test]
fn an_actionable_asks_its_owner_for_its_state_by_path(cx: &mut TestAppContext) {
    // Two actionables keyed "entry" under different parents: only the one
    // whose path the owner names as selected takes the selection.
    struct ByPath;
    impl TreeOwner<String> for ByPath {
        fn actionable_state(&self, path: &str) -> ActionableState {
            ActionableState {
                selected: path == "test/root/second/entry",
                ..ActionableState::default()
            }
        }
        fn now(&self) -> Now {
            Now {
                unix_seconds: 0,
                utc_offset_seconds: 0,
            }
        }
    }
    let first = keyed(
        "first",
        Sizing::default(),
        Overflow::default(),
        vec![selectable_entry()],
    );
    let second = keyed(
        "second",
        Sizing::default(),
        Overflow::default(),
        vec![selectable_entry()],
    );
    let tree = keyed(
        "root",
        Sizing::default(),
        Overflow::default(),
        vec![first, second],
    );
    let (_, cx) = probe(cx, move || {
        let owner = Rc::new(ByPath) as Rc<dyn TreeOwner<String>>;
        TreeElement::new("test", Arc::new(tree.clone()), owner).into_any_element()
    });
    let selection = Colors::light().selection;
    let painted = cx.update(|window, _| {
        crate::test_support::quads::painted_quads(window)
            .iter()
            .filter(|quad| quad.background.as_solid() == Some(selection))
            .count()
    });
    assert_eq!(painted, 1, "only the second entry is selected");
}

#[test]
fn disabled_wins_over_focused_and_selected() {
    let states = States {
        hover: None,
        selected: Some(Color::Accent(Step::of(9))),
        focused: Some(Color::Success(Step::of(11))),
        pressed: None,
        disabled: Some(Color::TextSecondary),
    };
    let scope = |selected, focused, disabled| Context {
        path: "test".into(),
        root: "test".into(),
        key_path: "".into(),
        grid: None,
        fills_wrapper: false,
        behind_overlay: false,
        group: None,
        state: DrawnState {
            selected,
            focused,
            disabled,
        },
        spin: None,
        selected_item: false,
        in_tabgroup: false,
        leaf: false,
        fills_cell: false,
        stop_focus: None,
        corners: gpui::Corners::default(),
        stops: true,
        scroller: None,
        scrollbars: ScrollbarVisibility::FollowSystem,
        reveal: None,
        report: None,
    };
    assert_eq!(
        in_state(Color::Text, &states, &scope(false, false, false)),
        Color::Text
    );
    assert_eq!(
        in_state(Color::Text, &states, &scope(true, false, false)),
        Color::Accent(Step::of(9))
    );
    assert_eq!(
        in_state(Color::Text, &states, &scope(true, true, false)),
        Color::Success(Step::of(11))
    );
    assert_eq!(
        in_state(Color::Text, &states, &scope(true, true, true)),
        Color::TextSecondary
    );
}

#[test]
fn every_text_size_is_its_step_of_the_scale() {
    let metrics = Metrics::standard();
    let sizes = [
        (TextSize::TwoXs, 10.0),
        (TextSize::Xs, 11.0),
        (TextSize::Sm, 12.0),
        (TextSize::Md, 13.0),
        (TextSize::Base, 14.0),
        (TextSize::Lg, 16.0),
        (TextSize::Xl, 18.0),
        (TextSize::TwoXl, 20.0),
        (TextSize::ThreeXl, 28.0),
    ];
    for (size, points) in sizes {
        assert_eq!(metrics.text(size).size, px(points), "{size:?}");
    }
}

#[gpui::test]
fn a_role_takes_the_palette_s_colour_and_a_step_the_scale_s(cx: &mut TestAppContext) {
    use crate::theme::radix::{ACCENT, NEUTRAL, WARNING};
    let standard = cx.update(|cx| Theme::of(cx));
    for (dark, palette) in [(false, Colors::light()), (true, Colors::dark())] {
        let theme = Theme {
            appearance: if dark {
                crate::theme::Appearance::Dark
            } else {
                crate::theme::Appearance::Light
            },
            colors: palette,
            ..standard
        };
        assert_eq!(style::colour(Color::Selection, &theme), palette.selection);
        assert_eq!(style::colour(Color::TextMuted, &theme), palette.text_muted);
        // The skeleton fill is a tint of the placeholder text, not of the
        // muted text, so it stays as faint as the placeholder is.
        assert_eq!(
            style::colour(Color::Placeholder, &theme),
            palette
                .placeholder
                .opacity(crate::loading::SKELETON_OPACITY)
        );
        assert_eq!(
            style::colour(Color::TextSecondary, &theme),
            palette.text_secondary
        );
        assert_eq!(style::colour(Color::Divider, &theme), palette.divider);
        assert_eq!(
            style::colour(Color::Accent(Step::of(9)), &theme),
            ACCENT.step(9, dark)
        );
        assert_eq!(
            style::colour(Color::Neutral(Step::of(3)), &theme),
            NEUTRAL.step(3, dark)
        );
        assert_eq!(
            style::colour(Color::Contrast(Scale::Warning), &theme),
            WARNING.contrast()
        );
    }
}

#[test]
fn a_tint_scales_the_opacity_and_keeps_the_hue() {
    let colour = Colors::light().accent;
    let washed = style::tint(colour, 0.15);
    assert_eq!(
        (washed.h, washed.s, washed.l),
        (colour.h, colour.s, colour.l)
    );
    assert_eq!(washed.a, 0.15);
    // The same wash gpui's own `opacity` makes, so a call site that took
    // one for the other draws the same pixels.
    assert_eq!(washed, colour.opacity(0.15));
}

#[test]
fn a_tint_of_a_translucent_colour_is_fainter_again() {
    let translucent = Colors::dark().text.opacity(0.4);
    assert_eq!(style::tint(translucent, 0.5).a, 0.2);
}

#[test]
fn a_tint_at_the_edges_is_the_colour_or_nothing() {
    let colour = Colors::light().danger;
    assert_eq!(style::tint(colour, 1.0), colour);
    assert_eq!(style::tint(colour, 0.0).a, 0.0);
}

#[test]
fn a_highlight_offset_marks_the_whole_character() {
    // "é" is one UTF-16 unit and two bytes; "🙂" two units (6 and 7) and
    // four bytes.
    let spans = |offsets: &[u32]| -> Vec<(usize, usize)> {
        highlight_ranges("héllo 🙂", offsets)
            .into_iter()
            .map(|range| (range.start, range.end))
            .collect()
    };
    assert_eq!(spans(&[1]), [(1, 3)]);
    assert_eq!(spans(&[6]), [(7, 11)]);
    assert_eq!(spans(&[7]), [(7, 11)]);
    assert_eq!(spans(&[0, 2]), [(0, 1), (3, 4)]);
    assert_eq!(
        spans(&[0, 1, 2, 6, 7]),
        [(0, 4), (7, 11)],
        "neighbouring characters are one range"
    );
    assert!(
        spans(&[9]).is_empty(),
        "an offset past the end lights nothing"
    );
}

/// A 100 point wide `div` keyed "track" whose child, keyed "moving",
/// is animated by `animation`.
fn animated(animation: torchsnap_ui_kit::tokens::Animation) -> Primitive<String> {
    let moving = keyed("moving", width(20.0), Overflow::default(), Vec::new());
    let animate = Primitive::from(AnimateProps {
        animation,
        child: moving,
    });
    keyed("track", width(100.0), Overflow::default(), vec![animate])
}

#[gpui::test]
fn every_animation_draws_its_child(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::tokens::Animation;
    for animation in [Animation::Pulse, Animation::Slide, Animation::Spin] {
        let cx = draw(cx, Rc::default(), animated(animation));
        assert!(cx.debug_bounds("moving").is_some(), "{animation:?}");
    }
}

#[gpui::test]
fn a_slide_starts_left_of_its_track(cx: &mut TestAppContext) {
    let cx = draw(
        cx,
        Rc::default(),
        animated(torchsnap_ui_kit::tokens::Animation::Slide),
    );
    let track = cx.debug_bounds("track").expect("laid out");
    let moving = cx.debug_bounds("moving").expect("laid out");
    assert_eq!(moving.origin.x, track.origin.x - px(SLIDE_LEAD * 100.0));
}

#[gpui::test]
fn a_slide_stands_still_under_reduce_motion(cx: &mut TestAppContext) {
    cx.update(|cx| Theme::set_reduce_motion(true, cx));
    let cx = draw(
        cx,
        Rc::default(),
        animated(torchsnap_ui_kit::tokens::Animation::Slide),
    );
    let track = cx.debug_bounds("track").expect("laid out");
    let moving = cx.debug_bounds("moving").expect("laid out");
    assert_eq!(moving.origin.x, track.origin.x);
}

#[gpui::test]
fn a_pulse_shows_its_child_only_after_the_loading_wait(cx: &mut TestAppContext) {
    // Reduce Motion stops the pulse itself, so the child paints at its full
    // colour once the wait is over; the wait holds all the same.
    cx.update(|cx| Theme::set_reduce_motion(true, cx));
    let accent = cx.update(|cx| Theme::of(cx).colors.accent);
    let filled = Primitive::from(DivProps {
        key: Some("filled".into()),
        sizing: width(20.0),
        look: Look {
            base: Style {
                fill: Some(Color::Accent(Step::of(9))),
                ..Style::default()
            },
            ..Look::default()
        },
        ..DivProps::default()
    });
    let pulse = Primitive::from(AnimateProps {
        animation: torchsnap_ui_kit::tokens::Animation::Pulse,
        child: filled,
    });
    let cx = draw(cx, Rc::default(), pulse);
    assert!(!paints_background(cx, accent), "hidden during the wait");
    // The wait reads the executor's clock, which a test advances.
    cx.executor()
        .advance_clock(crate::loading::LOADING_DELAY + std::time::Duration::from_millis(50));
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    assert!(paints_background(cx, accent), "shown after the wait");
}

#[gpui::test]
fn a_clear_thick_border_keeps_its_room(cx: &mut TestAppContext) {
    let content = keyed("content", width(20.0), Overflow::default(), Vec::new());
    let edged = Primitive::from(DivProps {
        key: Some("edged".into()),
        look: Look {
            base: Style {
                border: Some(torchsnap_ui_kit::tokens::Color::Clear),
                border_sides: Some(torchsnap_ui_kit::tokens::BorderSides::LEFT),
                border_width: Some(2.0),
                ..Style::default()
            },
            ..Look::default()
        },
        children: vec![content],
        ..DivProps::default()
    });
    let cx = draw(cx, Rc::default(), edged);
    let edged = cx.debug_bounds("edged").expect("laid out");
    let content = cx.debug_bounds("content").expect("laid out");
    assert_eq!(content.origin.x - edged.origin.x, px(2.0));
}

/// The kit's card, keyed "frame" by a column around it, holding a `div`
/// keyed "content" of `height` points.
fn card_around(height: f32) -> Primitive<String> {
    let content = keyed(
        "content",
        Sizing {
            size: Dimensions {
                width: Size::Auto,
                height: Size::Points(height),
            },
            ..Sizing::default()
        },
        Overflow::default(),
        Vec::new(),
    );
    Primitive::from(DivProps {
        key: Some("frame".into()),
        layout: Layout {
            axis: Axis::Vertical,
            ..Layout::default()
        },
        children: vec![torchsnap_ui_kit::components::card(content)],
        ..DivProps::default()
    })
}

#[gpui::test]
fn a_card_keeps_tall_content_whole_from_its_top(cx: &mut TestAppContext) {
    let cx = draw(cx, Rc::default(), card_around(300.0));
    let frame = cx.debug_bounds("frame").expect("laid out");
    let content = cx.debug_bounds("content").expect("laid out");
    assert_eq!(
        f32::from(frame.size.height),
        torchsnap_ui_kit::components::MAX_CARD_HEIGHT
    );
    assert_eq!(f32::from(content.size.height), 300.0, "the content shrank");
    // The card's padding above its content.
    assert_eq!(f32::from(content.origin.y - frame.origin.y), 12.0);
}

#[gpui::test]
fn a_card_centres_short_content(cx: &mut TestAppContext) {
    let cx = draw(cx, Rc::default(), card_around(20.0));
    let frame = cx.debug_bounds("frame").expect("laid out");
    let content = cx.debug_bounds("content").expect("laid out");
    assert_eq!(
        f32::from(frame.size.height),
        torchsnap_ui_kit::components::MIN_CARD_HEIGHT
    );
    // 56 points less 24 of padding leave 12 above and below the 20.
    assert_eq!(f32::from(content.origin.y - frame.origin.y), 18.0);
    assert_eq!(f32::from(frame.bottom() - content.bottom()), 18.0);
}

#[gpui::test]
fn an_aspect_takes_the_height_from_the_width(cx: &mut TestAppContext) {
    let boxed = Primitive::from(DivProps {
        key: Some("boxed".into()),
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(120.0),
                height: Size::Auto,
            },
            aspect: Some(4.0 / 3.0),
            ..Sizing::default()
        },
        ..DivProps::default()
    });
    let cx = draw(cx, Rc::default(), boxed);
    let bounds = cx.debug_bounds("boxed").expect("laid out");
    assert_eq!(f32::from(bounds.size.height), 90.0);
}

/// A list of 1 000 rows of 20 points in a 100 point high pane, with the
/// first three rows sent: each sent row is a `div` keyed "row-<n>", every
/// other row the placeholder keyed "placeholder".
fn long_list() -> Primitive<String> {
    let rows = (0..3)
        .map(|n| {
            keyed(
                &format!("row-{n}"),
                width(10.0),
                Overflow::default(),
                Vec::new(),
            )
        })
        .collect();
    let placeholder = keyed("placeholder", width(10.0), Overflow::default(), Vec::new());
    let list = Primitive::from(VirtualListProps {
        key: "list".into(),
        label: line("Rows"),
        row_height: 20.0,
        section_height: None,
        total: 1_000,
        offset: 0,
        rows,
        sections: Vec::new(),
        placeholder,
        scroll_x: false,
        reading: false,
        active: false,
    });
    let pane = Sizing {
        size: Dimensions {
            width: Size::Points(200.0),
            height: Size::Points(100.0),
        },
        ..Sizing::default()
    };
    keyed("pane", pane, Overflow::default(), vec![list])
}

#[gpui::test]
fn a_virtual_list_draws_the_sent_rows_and_the_placeholder_after_them(cx: &mut TestAppContext) {
    let cx = draw(cx, Rc::default(), long_list());
    cx.run_until_parked();
    for row in ["row-0", "row-1", "row-2"] {
        assert!(cx.debug_bounds(row).is_some(), "{row}");
    }
    let second = cx.debug_bounds("row-1").expect("laid out");
    let first = cx.debug_bounds("row-0").expect("laid out");
    assert_eq!(second.origin.y - first.origin.y, px(20.0));
    assert!(cx.debug_bounds("placeholder").is_some());
}

/// A grid of square cells, each an actionable around a div that fills
/// the cell.
fn grid_of_filled_cells() -> Primitive<String> {
    grid_of_square_cells(3, 100.0)
}

/// `count` square cells, 50 points wide, in a 200 wide pane `pane_height`
/// high: four columns, each cell's face as big as the cell.
fn grid_of_square_cells(count: u32, pane_height: f32) -> Primitive<String> {
    let fill = Sizing {
        size: Dimensions {
            width: Size::Fraction(1.0),
            height: Size::Fraction(1.0),
        },
        ..Sizing::default()
    };
    let cells = (0..count)
        .map(|n| {
            Primitive::from(ActionableProps {
                key: format!("cell-{n}"),
                label: line("Cell"),
                actions: Actions::new().primary("Open", "open".to_owned()),
                disabled: false,
                query_preview: None,
                child: keyed(&format!("face-{n}"), fill, Overflow::default(), Vec::new()),
            })
        })
        .collect();
    let grid = Primitive::from(VirtualGridProps {
        key: "grid".into(),
        label: line("Cells"),
        min_cell_width: 50.0,
        aspect: 1.0,
        total: count,
        offset: 0,
        cells,
        placeholder: keyed("placeholder", width(10.0), Overflow::default(), Vec::new()),
        active: false,
    });
    let pane = Sizing {
        size: Dimensions {
            width: Size::Points(200.0),
            height: Size::Points(pane_height),
        },
        ..Sizing::default()
    };
    keyed("pane", pane, Overflow::default(), vec![grid])
}

#[gpui::test]
fn a_cells_actionable_fills_the_cell_so_a_full_size_child_does(cx: &mut TestAppContext) {
    let cx = draw(cx, Rc::default(), grid_of_filled_cells());
    // The grid knows its columns from the width of the frame before.
    settle(cx);
    let face = cx.debug_bounds("face-1").expect("laid out");
    assert_eq!(face.size.width, px(50.0));
    assert_eq!(face.size.height, px(50.0));
}

#[gpui::test]
fn a_grid_spreads_its_spare_height_between_whole_rows_and_keeps_its_cells_square(
    cx: &mut TestAppContext,
) {
    // 130 points hold 2.6 rows of 50: two rows, 65 apart.
    let cx = draw(cx, Rc::default(), grid_of_square_cells(12, 130.0));
    settle(cx);
    let mut top = |key: &'static str| {
        let pane = cx.debug_bounds("pane").expect("laid out");
        let face = cx.debug_bounds(key).expect("drawn");
        assert_eq!(face.size.width, px(50.0), "{key} keeps its width");
        assert_eq!(face.size.height, px(50.0), "{key} stays square");
        f32::from(face.origin.y - pane.origin.y)
    };
    // A cell sits in the middle of its row: 7.5 above and 7.5 below.
    assert_eq!(top("face-0"), 7.5);
    assert_eq!(top("face-4"), 65.0 + 7.5);
}

#[gpui::test]
fn a_grid_in_an_exactly_fitting_pane_adds_no_space_between_its_rows(cx: &mut TestAppContext) {
    let cx = draw(cx, Rc::default(), grid_of_square_cells(12, 150.0));
    settle(cx);
    let pane = cx.debug_bounds("pane").expect("laid out");
    let face = cx.debug_bounds("face-8").expect("the third row is whole");
    assert_eq!(f32::from(face.origin.y - pane.origin.y), 100.0);
}

#[gpui::test]
fn a_grid_in_a_pane_shorter_than_a_row_draws_a_natural_row_at_the_top(cx: &mut TestAppContext) {
    let cx = draw(cx, Rc::default(), grid_of_square_cells(12, 30.0));
    settle(cx);
    let pane = cx.debug_bounds("pane").expect("laid out");
    let face = cx.debug_bounds("face-0").expect("drawn");
    assert_eq!(face.size.height, px(50.0));
    assert_eq!(face.origin.y, pane.origin.y);
}

#[gpui::test]
fn a_virtual_list_is_as_high_as_its_pane_however_many_rows_it_has(cx: &mut TestAppContext) {
    let cx = draw(cx, Rc::default(), long_list());
    cx.run_until_parked();
    let pane = cx.debug_bounds("pane").expect("laid out");
    assert_eq!(pane.size.height, px(100.0));
}

#[test]
fn a_state_look_keeps_what_it_does_not_set() {
    use torchsnap_ui_kit::tokens::Radius;
    let look = Look {
        base: Style {
            fill: Some(Color::SurfaceSubtle),
            border: Some(Color::Clear),
            border_sides: Some(BorderSides::LEFT),
            radius: Some(Radius::Md),
            ..Style::default()
        },
        selected: Some(Style {
            fill: Some(Color::Selection),
            border: Some(Color::Accent(Step::of(9))),
            ..Style::default()
        }),
        disabled: Some(Style {
            fill: Some(Color::SurfaceSubtle),
            ..Style::default()
        }),
        ..Look::default()
    };
    let selected = DrawnState {
        selected: true,
        ..DrawnState::default()
    };
    let style = look_in(&look, selected);
    assert_eq!(style.fill, Some(Color::Selection));
    assert_eq!(style.radius, Some(Radius::Md), "the base's radius stays");
    assert_eq!(style.border, Some(Color::Accent(Step::of(9))));
    assert_eq!(
        style.border_sides,
        Some(BorderSides::LEFT),
        "the colour of a state keeps the base's sides"
    );
    let both = DrawnState {
        disabled: true,
        ..selected
    };
    let style = look_in(&look, both);
    assert_eq!(style.fill, Some(Color::SurfaceSubtle), "disabled wins");
    assert_eq!(
        style.border,
        Some(Color::Accent(Step::of(9))),
        "and keeps the selected edge"
    );
}

/// What `style` sets on an element: the width of each side, top, right,
/// bottom, left, and the one border colour.
type DrawnBorder = ([Option<gpui::AbsoluteLength>; 4], Option<gpui::Hsla>);

fn drawn_border(refinement: &gpui::StyleRefinement) -> DrawnBorder {
    let widths = &refinement.border_widths;
    (
        [widths.top, widths.right, widths.bottom, widths.left],
        refinement.border_color,
    )
}

/// The width of a border of `points` on the sides that `has` flags.
fn widths(has: [bool; 4], points: f32) -> [Option<gpui::AbsoluteLength>; 4] {
    has.map(|side| side.then(|| px(points).into()))
}

#[gpui::test]
fn a_border_colour_goes_on_every_named_side_and_on_all_when_none_are_named(
    cx: &mut TestAppContext,
) {
    let theme = cx.update(|cx| Theme::of(cx));
    let draw = |style: Style| {
        let mut element = style::apply_style(gpui::div(), &style, &theme);
        drawn_border(element.style())
    };
    let colour = Some(style::colour(Color::Accent(Step::of(9)), &theme));
    let bordered = Style {
        border: Some(Color::Accent(Step::of(9))),
        ..Style::default()
    };
    assert_eq!(
        draw(bordered),
        (widths([true; 4], 1.0), colour),
        "a colour alone borders all four sides"
    );
    let left_and_bottom = BorderSides {
        left: true,
        bottom: true,
        ..BorderSides::NONE
    };
    assert_eq!(
        draw(Style {
            border_sides: Some(left_and_bottom),
            border_width: Some(2.0),
            ..bordered
        }),
        (widths([false, false, true, true], 2.0), colour),
        "the named sides get the one colour"
    );
    assert_eq!(
        draw(Style {
            border_sides: Some(BorderSides::LEFT),
            ..Style::default()
        }),
        ([None; 4], None),
        "sides without a colour draw nothing"
    );
}

#[gpui::test]
fn a_hover_colour_borders_the_sides_the_element_has(cx: &mut TestAppContext) {
    let theme = cx.update(|cx| Theme::of(cx));
    let current = Style {
        border: Some(Color::Clear),
        border_sides: Some(BorderSides::LEFT),
        ..Style::default()
    };
    let hover = Style {
        border: Some(Color::Border),
        ..Style::default()
    };
    let refined = refinement(hover, current, &theme)(gpui::StyleRefinement::default());
    assert_eq!(
        drawn_border(&refined),
        (
            widths([false, false, false, true], 1.0),
            Some(style::colour(Color::Border, &theme))
        ),
        "the left side alone, not all four"
    );
    let untouched = refinement(
        Style {
            fill: Some(Color::Hover),
            ..Style::default()
        },
        current,
        &theme,
    )(gpui::StyleRefinement::default());
    assert_eq!(drawn_border(&untouched), ([None; 4], None));
}

#[gpui::test]
fn a_relative_time_redraws_once_a_minute_with_the_new_text(cx: &mut TestAppContext) {
    let host = Rc::new(TestHost::default());
    let clock = host.clone();
    let now: Rc<dyn Fn() -> Now> = Rc::new(move || clock.now());
    let label = cx.new(|cx| LiveTime::new(now, cx));
    label.update(cx, |label, _| label.unix_seconds = 1_764_201_600 - 5 * 60);
    assert_eq!(label.read_with(cx, |label, _| label.text()), "5 min ago");

    let redraws = Rc::new(std::cell::Cell::new(0));
    let counter = redraws.clone();
    let _subscription =
        cx.update(|cx| cx.observe(&label, move |_, _| counter.set(counter.get() + 1)));
    host.later.set(60);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(61));
    cx.run_until_parked();
    assert_eq!(redraws.get(), 1);
    assert_eq!(label.read_with(cx, |label, _| label.text()), "6 min ago");
}

// =========================================================
// The frame report
// =========================================================

/// Draws `tree` like [`draw`], filling the report it returns.
fn draw_reporting(
    cx: &mut TestAppContext,
    host: Rc<TestHost>,
    tree: Primitive<String>,
) -> (report::FrameReport, &mut VisualTestContext) {
    let report = report::FrameReport::default();
    let filled = report.clone();
    let (_, cx) = probe(cx, move || {
        let owner = host.clone() as Rc<dyn TreeOwner<String>>;
        TreeElement::new("test", Arc::new(tree.clone()), owner)
            .report_to(filled.clone())
            .into_any_element()
    });
    settle(cx);
    (report, cx)
}

#[gpui::test]
fn an_actionable_reports_where_it_was_laid_out(cx: &mut TestAppContext) {
    let (report, cx) = draw_reporting(cx, Rc::default(), selectable_entry());
    let element = cx.debug_bounds("entry").expect("laid out");
    let reported = report.bounds("test/entry").expect("reported");
    assert_eq!(reported.origin, element.origin);
    // The entry shows a 40 by 20 point box, narrower than its element.
    assert_eq!(reported.size, gpui::size(px(40.0), px(20.0)));
}

#[gpui::test]
fn a_scrolling_div_hands_its_owner_the_handle_that_scrolls_it(cx: &mut TestAppContext) {
    let tree = scroller("pane", scrolls_y(OverflowMode::Auto), 100.0, 400.0);
    let (report, cx) = draw_reporting(cx, Rc::default(), tree);
    let start = top_of(cx, "tall");
    let handle = report.scroll_handle("test/pane").expect("the pane scrolls");
    handle.set_offset(gpui::point(px(0.0), px(-40.0)));
    cx.update(|window, _| window.refresh());
    settle(cx);
    assert_eq!(top_of(cx, "tall"), start - 40.0);
}

#[gpui::test]
fn a_virtual_list_reports_one_column_and_the_rows_in_view(cx: &mut TestAppContext) {
    let (report, _) = draw_reporting(cx, Rc::default(), long_list());
    let list = report
        .collection("test/pane/list")
        .expect("the list was drawn");
    assert_eq!(list.columns, 1);
    // A 100 point pane shows five rows of 20.
    assert_eq!(list.visible, 0..5);
}

#[gpui::test]
fn a_report_forgets_what_the_last_frame_did_not_draw(cx: &mut TestAppContext) {
    let tree = Rc::new(RefCell::new(selectable_entry()));
    let report = report::FrameReport::default();
    let filled = report.clone();
    let swapped = tree.clone();
    let (_, cx) = probe(cx, move || {
        let owner = Rc::new(TestHost::default()) as Rc<dyn TreeOwner<String>>;
        TreeElement::new("test", Arc::new(swapped.borrow().clone()), owner)
            .report_to(filled.clone())
            .into_any_element()
    });
    settle(cx);
    assert!(report.bounds("test/entry").is_some());

    *tree.borrow_mut() = keyed("empty", width(10.0), Overflow::default(), Vec::new());
    cx.update(|window, _| window.refresh());
    settle(cx);
    assert_eq!(report.bounds("test/entry"), None);
}

/// An actionable keyed `key` around a 40 by 20 point box.
fn entry(key: &str) -> Primitive<String> {
    let Primitive::Actionable(mut props) = selectable_entry() else {
        unreachable!("a selectable entry is an actionable");
    };
    props.key = key.into();
    Primitive::Actionable(props)
}

#[gpui::test]
fn an_image_reports_its_box_and_is_asked_for_by_path(cx: &mut TestAppContext) {
    let image = Primitive::from(ImageProps {
        source: ImageSource::Key("shot".into()),
        alt: Alt::Decorative,
        fit: torchsnap_ui_kit::tokens::ImageFit::Cover,
    });
    let host = Rc::new(TestHost::default());
    let tree = keyed("frame", width(40.0), Overflow::default(), vec![image]);
    let (report, cx) = draw_reporting(cx, host.clone(), tree);
    let frame = cx.debug_bounds("frame").expect("laid out");
    let images = report.images();
    assert_eq!(images.len(), 1, "{images:?}");
    assert_eq!(images[0].path.as_ref(), "test/frame/#0");
    assert_eq!(images[0].source, ImageSource::Key("shot".into()));
    assert_eq!(images[0].fit, torchsnap_ui_kit::tokens::ImageFit::Cover);
    assert_eq!(images[0].bounds, frame, "the image fills its box");
    assert!(
        host.images
            .borrow()
            .iter()
            .all(|path| path == "test/frame/#0")
    );
}

#[gpui::test]
fn markdown_draws_the_owner_s_document_and_nothing_without_one(cx: &mut TestAppContext) {
    let tree = || {
        let markdown = Primitive::from(MarkdownProps {
            source: torchsnap_ui_kit::text::Block::sanitized("Some *text*"),
        });
        keyed(
            "note",
            Sizing::default(),
            Overflow::default(),
            vec![markdown],
        )
    };
    let cx_with = draw(cx, Rc::default(), tree());
    let drawn = cx_with.debug_bounds("note").expect("laid out");
    assert!(f32::from(drawn.size.height) > 0.0);

    let without = Rc::new(TestHost {
        no_documents: true,
        ..TestHost::default()
    });
    let cx_without = draw(cx_with, without, tree());
    let empty = cx_without.debug_bounds("note").expect("laid out");
    assert_eq!(f32::from(empty.size.height), 0.0);
}

#[gpui::test]
fn every_tab_stop_reports_its_focus_handle_and_the_one_that_has_focus(cx: &mut TestAppContext) {
    let group = Primitive::from(TabgroupProps {
        key: "tools".into(),
        active: false,
        initial: None,
        child: keyed(
            "buttons",
            Sizing::default(),
            Overflow::default(),
            vec![entry("a"), entry("b")],
        ),
    });
    let tree = keyed(
        "root",
        Sizing::default(),
        Overflow::default(),
        vec![
            group,
            entry("lone"),
            scroller("pane", scrolls_y(OverflowMode::Auto), 100.0, 400.0),
        ],
    );
    let (report, cx) = draw_reporting(cx, Rc::default(), tree);
    for stop in ["test/root/tools", "test/root/lone", "test/root/pane"] {
        assert!(report.focus(stop).is_some(), "{stop} is a tab stop");
    }
    assert!(
        report.focus("test/root/tools/buttons/a").is_none(),
        "a tabgroup's member is no stop of its own"
    );

    let lone = report.focus("test/root/lone").expect("a stop");
    cx.update(|window, cx| lone.focus(window, cx));
    settle(cx);
    let focused = cx.update(|window, _| report.focused_stop(window));
    assert_eq!(
        focused,
        Some(report::FocusedStop::Stop("test/root/lone".into()))
    );

    // Tab from there reaches the next stop in tree order.
    cx.update(|window, cx| window.focus_next(cx));
    settle(cx);
    let next = cx.update(|window, _| report.focused_stop(window));
    assert_eq!(
        next,
        Some(report::FocusedStop::Stop("test/root/pane".into()))
    );
}

#[gpui::test]
fn a_list_is_a_tab_stop(cx: &mut TestAppContext) {
    let (report, _) = draw_reporting(cx, Rc::default(), long_list());
    assert!(report.focus("test/pane/list").is_some());
}

#[gpui::test]
fn the_report_finds_a_link_focused_since_the_last_frame(cx: &mut TestAppContext) {
    let markdown = Primitive::from(MarkdownProps {
        source: torchsnap_ui_kit::text::Block::sanitized("[docs](https://example.com) and more"),
    });
    let tree = keyed("note", width(200.0), Overflow::default(), vec![markdown]);
    let (report, cx) = draw_reporting(cx, Rc::default(), tree);

    // The focus moves and the owner reads it before another frame is drawn.
    let focused = cx.update(|window, cx| {
        window.focus_next(cx);
        report.focused_stop(window)
    });

    assert_eq!(
        focused,
        Some(report::FocusedStop::Link {
            path: "test/note/#0".into(),
            index: 0
        })
    );
}

#[gpui::test]
fn a_click_on_a_link_inside_an_actionable_runs_nothing_of_the_actionable(cx: &mut TestAppContext) {
    let markdown = Primitive::from(MarkdownProps {
        source: torchsnap_ui_kit::text::Block::sanitized("[docs](https://example.com) and more"),
    });
    let Primitive::Actionable(mut actionable) = selectable_entry() else {
        unreachable!("a selectable entry is an actionable");
    };
    actionable.child = keyed("note", width(200.0), Overflow::default(), vec![markdown]);
    let host = Rc::new(TestHost::default());
    let cx = draw(cx, host.clone(), Primitive::Actionable(actionable));
    let paragraph = cx
        .debug_bounds("markdown-paragraph")
        .expect("the paragraph is drawn");

    // The paragraph starts with the link.
    cx.simulate_click(
        paragraph.origin + gpui::point(px(3.), px(4.)),
        gpui::Modifiers::none(),
    );

    assert!(host.ran.borrow().is_empty(), "the link ran the actionable");
}

#[gpui::test]
fn the_actionable_rows_of_a_list_are_no_tab_stops_of_their_own(cx: &mut TestAppContext) {
    let Primitive::Div(mut pane) = long_list() else {
        unreachable!("the long list stands in a pane");
    };
    let Primitive::VirtualList(list) = &mut pane.children[0] else {
        unreachable!("the pane holds the list");
    };
    list.rows = vec![entry("a"), entry("b")].into();
    let (report, cx) = draw_reporting(cx, Rc::default(), Primitive::Div(pane));
    settle(cx);
    assert!(cx.debug_bounds("a").is_some(), "the row is drawn");
    assert!(report.focus("test/pane/list").is_some());
    assert!(
        report.focus("test/pane/list/a").is_none(),
        "a row is a member of the list's stop, as a tabgroup's member is"
    );
}

/// A tree with a stop of every kind: a tabgroup, a lone actionable, a
/// scrolling `div` and a list in a pane.
fn tree_of_every_stop() -> Primitive<String> {
    let group = Primitive::from(TabgroupProps {
        key: "tools".into(),
        active: false,
        initial: None,
        child: keyed(
            "buttons",
            Sizing::default(),
            Overflow::default(),
            vec![entry("a"), entry("b")],
        ),
    });
    keyed(
        "root",
        Sizing::default(),
        Overflow::default(),
        vec![
            group,
            entry("lone"),
            scroller("scroll", scrolls_y(OverflowMode::Auto), 100.0, 400.0),
            long_list(),
        ],
    )
}

#[gpui::test]
fn a_tree_drawn_without_stops_takes_no_focus_handle(cx: &mut TestAppContext) {
    let report = report::FrameReport::default();
    let filled = report.clone();
    let (_, cx) = probe(cx, move || {
        let owner = Rc::new(TestHost::default()) as Rc<dyn TreeOwner<String>>;
        TreeElement::new("test", Arc::new(tree_of_every_stop()), owner)
            .no_stops()
            .report_to(filled.clone())
            .into_any_element()
    });
    settle(cx);
    assert!(cx.debug_bounds("lone").is_some(), "the tree is drawn");
    for stop in [
        "test/root/tools",
        "test/root/lone",
        "test/root/scroll",
        "test/root/pane/list",
    ] {
        assert!(report.focus(stop).is_none(), "{stop} took a focus handle");
    }
}

#[gpui::test]
fn the_links_of_a_tree_drawn_without_stops_are_no_tab_stops(cx: &mut TestAppContext) {
    let markdown = Primitive::from(MarkdownProps {
        source: torchsnap_ui_kit::text::Block::sanitized("[docs](https://example.com)"),
    });
    let tree = keyed("note", width(200.0), Overflow::default(), vec![markdown]);
    let report = report::FrameReport::default();
    let filled = report.clone();
    let (_, cx) = probe(cx, move || {
        let owner = Rc::new(TestHost::default()) as Rc<dyn TreeOwner<String>>;
        TreeElement::new("test", Arc::new(tree.clone()), owner)
            .no_stops()
            .report_to(filled.clone())
            .into_any_element()
    });
    settle(cx);
    assert!(cx.debug_bounds("note").is_some(), "the tree is drawn");
    assert_eq!(tab_order(&report, cx), Vec::<String>::new());
}

// =========================================================
// Tab stops: the cases the host's check and the kit's walk share
// =========================================================

/// The cases of the kit's `stops_cases.json`, whose verdicts the host's
/// check and the kit's walk are tested against too.
fn shared_cases() -> Vec<(String, serde_json::Value)> {
    let file: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../gadgets/ui-kit/src/stops_cases.json"
    ))
    .expect("the stop cases are JSON");
    file["cases"]
        .as_array()
        .expect("the file holds a list of cases")
        .iter()
        .map(|case| {
            let name = case["name"].as_str().expect("a named case").to_owned();
            (name, case.clone())
        })
        .collect()
}

fn case_tree(name: &str, case: &serde_json::Value) -> Primitive<String> {
    serde_json::from_value(case["tree"].clone()).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// A path of the tree drawn under "test" as the case file names it.
fn host_name(path: &str) -> String {
    path.strip_prefix("test").unwrap_or(path).to_owned()
}

/// The stops GPUI's Tab visits from the first, once round, as the case
/// file names them: Tab is the window's `focus_next`, which the launcher
/// binds it to.
fn tab_order(report: &report::FrameReport, cx: &mut VisualTestContext) -> Vec<String> {
    let mut order = Vec::new();
    for _ in 0..16 {
        cx.update(|window, cx| window.focus_next(cx));
        settle(cx);
        let Some(stop) = cx.update(|window, _| report.focused_stop(window)) else {
            break;
        };
        let name = match stop {
            report::FocusedStop::Stop(path) => host_name(&path),
            report::FocusedStop::Link { path, index } => {
                format!("{} link {index}", host_name(&path))
            }
        };
        if order.first() == Some(&name) {
            break;
        }
        order.push(name);
    }
    order
}

/// Under an overlay, the stops behind it take no focus handle, so Tab in
/// a window without the launcher's focus trap stays with the overlay's
/// stops too.
#[gpui::test]
fn tab_visits_the_stops_of_every_accepted_shared_case_in_the_walk_s_order(cx: &mut TestAppContext) {
    let mut wrong = Vec::new();
    for (name, case) in shared_cases() {
        let Some(expected) = case.get("stops") else {
            continue;
        };
        let tree = case_tree(&name, &case);
        let host = Rc::new(TestHost {
            overlay: torchsnap_ui_kit::stops::Stops::of(&tree, "test")
                .overlay
                .is_some(),
            ..TestHost::default()
        });
        let (report, cx) = draw_reporting(cx, host, tree);
        let order = serde_json::json!(tab_order(&report, cx));
        if &order != expected {
            wrong.push(format!("{name}: {order}"));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

#[gpui::test]
fn every_stop_of_the_walk_and_no_other_node_takes_a_focus_handle(cx: &mut TestAppContext) {
    let mut wrong = Vec::new();
    for (name, case) in shared_cases() {
        let Some(_) = case.get("tree") else {
            continue;
        };
        let tree = case_tree(&name, &case);
        let walk = torchsnap_ui_kit::stops::Stops::of(&tree, "test");
        let host = Rc::new(TestHost {
            overlay: walk.overlay.is_some(),
            ..TestHost::default()
        });
        let mut walked: Vec<String> = walk
            .reachable()
            .iter()
            .filter(|stop| !matches!(stop, torchsnap_ui_kit::stops::Stop::Markdown { .. }))
            .map(|stop| host_name(stop.path()))
            .collect();
        walked.sort();
        let (report, _) = draw_reporting(cx, host, tree);
        let mut handles: Vec<String> = report
            .stop_paths()
            .iter()
            .map(|path| host_name(path))
            .collect();
        handles.sort();
        if handles != walked {
            wrong.push(format!("{name}: {handles:?}, the walk {walked:?}"));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

#[gpui::test]
fn tab_leaves_a_list_whose_row_holds_a_tabgroup_a_scroller_and_a_link(cx: &mut TestAppContext) {
    let (name, case) = shared_cases()
        .into_iter()
        .find(|(name, _)| name == "a row with a tabgroup, a scroller and a link")
        .expect("the case is in the file");
    let (report, cx) = draw_reporting(cx, Rc::default(), case_tree(&name, &case));
    assert!(cx.debug_bounds("pane").is_some(), "the row is drawn");
    let list = report.focus("test/r/p/rows").expect("the list is a stop");
    cx.update(|window, cx| list.focus(window, cx));
    settle(cx);
    cx.update(|window, cx| window.focus_next(cx));
    settle(cx);
    assert_eq!(
        cx.update(|window, _| report.focused_stop(window)),
        Some(report::FocusedStop::Stop("test/r/done".into()))
    );
}

#[gpui::test]
fn a_click_into_a_tree_drawn_without_stops_leaves_the_focus_where_it_was(cx: &mut TestAppContext) {
    let field = cx.update(|cx| cx.focus_handle());
    let host = Rc::new(TestHost::default());
    let (_, cx) = probe(cx, {
        let (field, host) = (field.clone(), host.clone());
        move || {
            let owner = host.clone() as Rc<dyn TreeOwner<String>>;
            gpui::div()
                .child(gpui::div().track_focus(&field).w(px(40.0)).h(px(20.0)))
                .child(TreeElement::new("test", Arc::new(selectable_entry()), owner).no_stops())
                .into_any_element()
        }
    });
    cx.update(|window, cx| field.focus(window, cx));
    settle(cx);

    click_selector(cx, "entry");
    settle(cx);

    assert_eq!(*host.ran.borrow(), ["open"], "the click runs the entry");
    assert!(
        cx.update(|window, _| field.is_focused(window)),
        "the click took the focus from the field"
    );
}

#[gpui::test]
fn moving_the_pointer_over_an_actionable_tells_the_owner(cx: &mut TestAppContext) {
    let host = Rc::new(TestHost::default());
    let cx = draw(cx, host.clone(), selectable_entry());
    let bounds = cx.debug_bounds("entry").expect("laid out");
    cx.simulate_mouse_move(bounds.center(), None, gpui::Modifiers::none());
    assert!(
        host.pointed
            .borrow()
            .iter()
            .any(|path| path == "test/entry"),
        "{:?}",
        host.pointed.borrow()
    );
}

#[gpui::test]
fn on_frame_runs_once_the_report_holds_the_frame(cx: &mut TestAppContext) {
    let report = report::FrameReport::default();
    let filled = report.clone();
    let seen = Rc::new(std::cell::Cell::new(false));
    let saw = seen.clone();
    let (_, cx) = probe(cx, move || {
        let owner = Rc::new(TestHost::default()) as Rc<dyn TreeOwner<String>>;
        let reading = filled.clone();
        let saw = saw.clone();
        TreeElement::new("test", Arc::new(selectable_entry()), owner)
            .report_to(filled.clone())
            .on_frame(move |_, _| saw.set(reading.bounds("test/entry").is_some()))
            .into_any_element()
    });
    settle(cx);
    assert!(seen.get(), "the actionable had reported when on_frame ran");
    // The column around the tree keeps the entry's own size.
    let bounds = cx.debug_bounds("entry").expect("laid out");
    assert_eq!(f32::from(bounds.size.height), 20.0);
    drop(report);
}

#[gpui::test]
fn a_selected_row_scrolls_into_view_once_and_lets_the_user_scroll_away(cx: &mut TestAppContext) {
    let host = Rc::new(TestHost::default());
    host.selected_row.set(Some(50));
    let (report, cx) = draw_reporting(cx, host.clone(), long_list());
    let visible = |report: &report::FrameReport| {
        report
            .collection("test/pane/list")
            .expect("the list was drawn")
            .visible
    };
    assert!(visible(&report).contains(&50), "{:?}", visible(&report));

    // The same selection in the next frames leaves the user's scrolling
    // alone.
    wheel_down(cx, 400.0);
    assert!(!visible(&report).contains(&50), "{:?}", visible(&report));

    host.select_by_key(10);
    cx.update(|window, _| window.refresh());
    settle(cx);
    assert!(visible(&report).contains(&10), "{:?}", visible(&report));
}

#[gpui::test]
fn the_row_selected_by_index_draws_selected(cx: &mut TestAppContext) {
    let row = |n: u32| {
        Primitive::from(ActionableProps {
            key: format!("row-{n}"),
            label: line("Row"),
            actions: Actions::new().primary("Open", "open".to_owned()),
            disabled: false,
            query_preview: None,
            child: Primitive::from(DivProps {
                sizing: width(40.0),
                look: Look {
                    selected: Some(Style {
                        fill: Some(Color::Selection),
                        ..Style::default()
                    }),
                    ..Look::default()
                },
                ..DivProps::default()
            }),
        })
    };
    let list = Primitive::from(VirtualListProps {
        key: "list".into(),
        label: line("Rows"),
        row_height: 20.0,
        section_height: None,
        total: 3,
        offset: 0,
        rows: (0..3).map(row).collect(),
        sections: Vec::new(),
        placeholder: keyed("placeholder", width(10.0), Overflow::default(), Vec::new()),
        scroll_x: false,
        reading: false,
        active: false,
    });
    let pane = Sizing {
        size: Dimensions {
            width: Size::Points(200.0),
            height: Size::Points(100.0),
        },
        ..Sizing::default()
    };
    let host = Rc::new(TestHost::default());
    host.selected_row.set(Some(1));
    let (_, cx) = draw_reporting(
        cx,
        host,
        keyed("pane", pane, Overflow::default(), vec![list]),
    );
    let selection = Colors::light().selection;
    let (painted, scale): (Vec<_>, f32) = cx.update(|window, _| {
        let painted = crate::test_support::quads::painted_quads(window)
            .iter()
            .filter(|quad| quad.background.as_solid() == Some(selection))
            .map(|quad| quad.bounds)
            .collect();
        (painted, window.scale_factor())
    });
    let second = cx.debug_bounds("row-1").expect("laid out");
    assert_eq!(painted.len(), 1, "one row is selected");
    assert_eq!(painted[0].origin.y, second.origin.y.scale(scale));
}

// =========================================================
// Overlay
// =========================================================

/// A view of 200 points with an overlay over it, dismissed by `dismiss`.
fn view_with_overlay(dismiss: Option<&str>) -> Primitive<String> {
    let overlay = Primitive::from(OverlayProps {
        label: line("Confirm"),
        dismiss: dismiss.map(str::to_owned),
        child: keyed("content", width(40.0), Overflow::default(), Vec::new()),
    });
    let pane = Sizing {
        size: Dimensions {
            width: Size::Points(200.0),
            height: Size::Points(200.0),
        },
        ..Sizing::default()
    };
    keyed("view", pane, Overflow::default(), vec![overlay])
}

/// Draws `tree` with the modal keys bound, as a window that shows
/// overlays binds them.
fn draw_with_modal_keys(
    cx: &mut TestAppContext,
    host: Rc<TestHost>,
    tree: Primitive<String>,
) -> &mut VisualTestContext {
    cx.update(|cx| {
        cx.bind_keys(crate::overlay::modal::keys().bindings(gpui::OperatingSystem::Mac))
    });
    let cx = draw(cx, host, tree);
    settle(cx);
    cx
}

#[gpui::test]
fn an_overlay_takes_the_focus_when_it_opens(cx: &mut TestAppContext) {
    let cx = draw_with_modal_keys(cx, Rc::default(), view_with_overlay(Some("close")));
    // The overlay's dialog is the one element in the window that can take
    // focus.
    let focused = cx.update(|window, cx| window.focused(cx));
    assert!(focused.is_some(), "the overlay holds the focus");
}

#[gpui::test]
fn escape_runs_the_dismiss_command_of_the_overlay(cx: &mut TestAppContext) {
    let host = Rc::new(TestHost::default());
    let cx = draw_with_modal_keys(cx, host.clone(), view_with_overlay(Some("close")));
    cx.simulate_keystrokes("escape");
    assert_eq!(*host.ran.borrow(), ["close"]);
}

#[gpui::test]
fn escape_on_an_overlay_without_dismiss_runs_nothing(cx: &mut TestAppContext) {
    let host = Rc::new(TestHost::default());
    let cx = draw_with_modal_keys(cx, host.clone(), view_with_overlay(None));
    cx.simulate_keystrokes("escape");
    assert!(host.ran.borrow().is_empty());
}

#[gpui::test]
fn an_overlays_scrim_covers_the_area_its_owner_names(cx: &mut TestAppContext) {
    // Wider and taller than the 200 point view, and offset from it, as a
    // card is around the view it holds.
    let area = gpui::Bounds {
        origin: gpui::point(px(30.0), px(40.0)),
        size: gpui::size(px(420.0), px(310.0)),
    };
    let host = Rc::new(TestHost {
        modal_area: Some(ModalArea {
            bounds: area,
            corner_radius: px(16.0),
        }),
        ..TestHost::default()
    });
    let cx = draw_with_modal_keys(cx, host, view_with_overlay(Some("close")));
    let scrim = cx
        .debug_bounds(OVERLAY_SCRIM_SELECTOR)
        .expect("the scrim is drawn");
    assert_eq!(scrim, area);
}

#[gpui::test]
fn without_a_modal_area_an_overlays_scrim_covers_the_node_it_sits_in(cx: &mut TestAppContext) {
    let cx = draw_with_modal_keys(cx, Rc::default(), view_with_overlay(Some("close")));
    let scrim = cx
        .debug_bounds(OVERLAY_SCRIM_SELECTOR)
        .expect("the scrim is drawn");
    let view = cx.debug_bounds("view").expect("laid out");
    assert_eq!(scrim, view);
}

// =========================================================
// A list that scrolls sideways
// =========================================================

/// A list in a 200 by 100 point pane whose three rows are 500 points wide
/// and do not shrink, keyed "wide-<n>".
fn wide_list(scroll_x: bool) -> Primitive<String> {
    let wide = Sizing {
        size: Dimensions {
            width: Size::Points(500.0),
            height: Size::Points(20.0),
        },
        shrink: 0.0,
        ..Sizing::default()
    };
    let rows = (0..3)
        .map(|n| keyed(&format!("wide-{n}"), wide, Overflow::default(), Vec::new()))
        .collect();
    let list = Primitive::from(VirtualListProps {
        key: "list".into(),
        label: line("Lines"),
        row_height: 20.0,
        section_height: None,
        total: 3,
        offset: 0,
        rows,
        sections: Vec::new(),
        placeholder: keyed("placeholder", width(10.0), Overflow::default(), Vec::new()),
        scroll_x,
        reading: false,
        active: false,
    });
    let pane = Sizing {
        size: Dimensions {
            width: Size::Points(200.0),
            height: Size::Points(100.0),
        },
        ..Sizing::default()
    };
    keyed("pane", pane, Overflow::default(), vec![list])
}

fn wheel_right(cx: &mut VisualTestContext, pixels: f32) {
    cx.simulate_event(gpui::ScrollEvent {
        position: gpui::point(px(50.0), px(30.0)),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(-pixels), px(0.0))),
        ..Default::default()
    });
    settle(cx);
}

fn left_of(cx: &mut VisualTestContext, key: &'static str) -> f32 {
    f32::from(cx.debug_bounds(key).expect("laid out").origin.x)
}

#[gpui::test]
fn a_list_that_scrolls_sideways_moves_its_rows_together(cx: &mut TestAppContext) {
    let cx = draw(cx, Rc::default(), wide_list(true));
    settle(cx);
    let (first, second) = (left_of(cx, "wide-0"), left_of(cx, "wide-1"));
    wheel_right(cx, 120.0);
    assert_eq!(left_of(cx, "wide-0"), first - 120.0);
    assert_eq!(left_of(cx, "wide-1"), second - 120.0);
}

#[gpui::test]
fn a_list_that_does_not_scroll_sideways_stays_put(cx: &mut TestAppContext) {
    let cx = draw(cx, Rc::default(), wide_list(false));
    settle(cx);
    let first = left_of(cx, "wide-0");
    wheel_right(cx, 120.0);
    assert_eq!(left_of(cx, "wide-0"), first);
}

#[gpui::test]
fn a_long_virtual_list_shows_its_scrollbar(cx: &mut TestAppContext) {
    let cx = draw(cx, Rc::default(), long_list());
    settle(cx);
    assert!(
        cx.debug_bounds(crate::scroll::scrollbar::THUMB_SELECTOR)
            .is_some(),
        "1 000 rows in a 100 point pane need a vertical thumb"
    );
}

#[gpui::test]
fn a_list_that_scrolls_sideways_shows_its_horizontal_scrollbar(cx: &mut TestAppContext) {
    let cx = draw(cx, Rc::default(), wide_list(true));
    // The content widens only after a frame with a known viewport drew the
    // widest row, so the bar shows a few frames later than a div's does.
    settle(cx);
    settle(cx);
    settle(cx);
    assert!(
        cx.debug_bounds(crate::scroll::scrollbar::THUMB_SELECTOR_HORIZONTAL)
            .is_some(),
        "500 point rows in a 200 point pane need a horizontal thumb"
    );
}

#[test]
fn an_emoji_takes_24_points_of_a_large_icon_and_80_percent_of_a_smaller_one() {
    use torchsnap_ui_kit::tokens::IconSize;
    assert_eq!(style::emoji_size(IconSize::Lg), 24.0);
    assert_eq!(style::emoji_size(IconSize::Md), 16.0);
    assert_eq!(style::emoji_size(IconSize::Sm), 12.8);
}

#[test]
fn a_list_entry_draws_its_glyph_and_its_emoji_at_36_points() {
    use torchsnap_ui_kit::components::ENTRY_ICON_SIZE;
    assert_eq!(style::icon_side(ENTRY_ICON_SIZE), 36.0);
    assert_eq!(style::emoji_size(ENTRY_ICON_SIZE), 36.0);
}

#[gpui::test]
fn a_list_entry_asks_for_its_picture_at_36_points(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::components::{ListEntry, list_entry};
    let host = Rc::new(TestHost::default());
    let entry = list_entry(ListEntry {
        icon: Some(Icon::AssetIcon("icon.png".into())),
        ..ListEntry::new("picture", line("Picture"))
    });
    draw(cx, host.clone(), entry);
    let sides = host.icon_sides.borrow();
    assert!(!sides.is_empty(), "the entry asks for its picture");
    assert!(sides.iter().all(|side| *side == 36.0), "{sides:?}");
}

// =========================================================
// Lists and grids scroll by rows
// =========================================================

/// A list of `total` rows of `row_height` points, all sent, in a 200
/// point wide pane `pane_height` high: row `n` is a `div` keyed "row-<n>".
/// With `sections`, a header of 28 points stands above each section's
/// first row.
fn rows_in_pane(
    total: u32,
    row_height: f32,
    pane_height: f32,
    sections: Vec<torchsnap_ui_kit::primitives::Section>,
) -> Primitive<String> {
    list_in_pane(total, row_height, pane_height, sections, false)
}

/// Like [`rows_in_pane`], a list of lines to read when `reading`.
fn list_in_pane(
    total: u32,
    row_height: f32,
    pane_height: f32,
    sections: Vec<torchsnap_ui_kit::primitives::Section>,
    reading: bool,
) -> Primitive<String> {
    let rows = (0..total)
        .map(|n| {
            keyed(
                &format!("row-{n}"),
                width(10.0),
                Overflow::default(),
                Vec::new(),
            )
        })
        .collect();
    let list = Primitive::from(VirtualListProps {
        key: "list".into(),
        label: line("Rows"),
        row_height,
        section_height: Some(28.0),
        total,
        offset: 0,
        rows,
        sections,
        placeholder: keyed("placeholder", width(10.0), Overflow::default(), Vec::new()),
        scroll_x: false,
        reading,
        active: false,
    });
    let pane = Sizing {
        size: Dimensions {
            width: Size::Points(200.0),
            height: Size::Points(pane_height),
        },
        ..Sizing::default()
    };
    keyed("pane", pane, Overflow::default(), vec![list])
}

/// How far `key` stands below the top of the pane.
fn below_the_pane_top(cx: &mut VisualTestContext, key: &'static str) -> f32 {
    top_of(cx, key) - top_of(cx, "pane")
}

fn wheel_lines_down(cx: &mut VisualTestContext, lines: f32) {
    cx.simulate_event(gpui::ScrollEvent {
        position: gpui::point(px(50.0), px(50.0)),
        delta: gpui::ScrollDelta::Lines(gpui::point(0.0, -lines)),
        ..Default::default()
    });
    settle(cx);
}

#[gpui::test]
fn a_pixel_delta_short_of_a_row_scrolls_nothing_until_the_deltas_make_a_row(
    cx: &mut TestAppContext,
) {
    let cx = draw(cx, Rc::default(), rows_in_pane(30, 20.0, 100.0, Vec::new()));
    settle(cx);
    wheel_down(cx, 8.0);
    wheel_down(cx, 8.0);
    assert_eq!(below_the_pane_top(cx, "row-0"), 0.0, "16 points are no row");
    wheel_down(cx, 8.0);
    assert_eq!(below_the_pane_top(cx, "row-0"), -20.0, "24 points make one");
}

#[gpui::test]
fn a_line_delta_scrolls_one_row_per_line(cx: &mut TestAppContext) {
    // 37 points are no line height of the test window, so a list that
    // scrolled by its lines would land elsewhere.
    // The 100 point pane cuts row 2, which ends at 111: one line brings it
    // in whole, two more rows 3 and 4, which ends at 185.
    let cx = draw(cx, Rc::default(), rows_in_pane(30, 37.0, 100.0, Vec::new()));
    settle(cx);
    wheel_lines_down(cx, 1.0);
    assert_eq!(below_the_pane_top(cx, "row-0"), -11.0);
    wheel_lines_down(cx, 2.0);
    assert_eq!(below_the_pane_top(cx, "row-0"), -85.0);
}

#[gpui::test]
fn a_section_title_counts_as_a_line_in_both_directions(cx: &mut TestAppContext) {
    let section = |first: u32| torchsnap_ui_kit::primitives::Section {
        title: line(&format!("from {first}")),
        first,
    };
    // The header of the second section spans 88 to 116, below rows 0 to 2
    // and above row 3; the 100 point pane cuts it at first.
    let tree = rows_in_pane(10, 20.0, 100.0, vec![section(0), section(3)]);
    let cx = draw(cx, Rc::default(), tree);
    settle(cx);
    wheel_lines_down(cx, 1.0);
    assert_eq!(
        below_the_pane_top(cx, "row-3"),
        100.0,
        "the second title ends at the bottom"
    );
    wheel_lines_down(cx, 1.0);
    assert_eq!(below_the_pane_top(cx, "row-3"), 80.0, "row 3 ends there");
    wheel_lines_down(cx, -1.0);
    assert_eq!(
        below_the_pane_top(cx, "row-0"),
        0.0,
        "the first title went, row 0 is whole at the top"
    );
}

#[gpui::test]
fn a_list_to_read_scrolls_by_the_pixels_of_the_wheel(cx: &mut TestAppContext) {
    let cx = draw(
        cx,
        Rc::default(),
        list_in_pane(30, 20.0, 100.0, Vec::new(), true),
    );
    settle(cx);
    wheel_down(cx, 8.0);
    assert_eq!(
        below_the_pane_top(cx, "row-0"),
        -8.0,
        "8 points are 8 points"
    );
    wheel_down(cx, 13.0);
    assert_eq!(below_the_pane_top(cx, "row-0"), -21.0);
}

#[gpui::test]
fn a_list_to_read_stays_between_rows_in_the_next_frames(cx: &mut TestAppContext) {
    let cx = draw(
        cx,
        Rc::default(),
        list_in_pane(30, 20.0, 100.0, Vec::new(), true),
    );
    settle(cx);
    wheel_down(cx, 7.0);
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        settle(cx);
    }
    assert_eq!(below_the_pane_top(cx, "row-0"), -7.0);
}

#[gpui::test]
fn a_dragged_scrollbar_of_a_list_to_read_rests_where_it_is_dropped(cx: &mut TestAppContext) {
    let cx = draw(
        cx,
        Rc::default(),
        list_in_pane(30, 20.0, 100.0, Vec::new(), true),
    );
    settle(cx);
    let thumb = cx
        .debug_bounds(crate::scroll::scrollbar::THUMB_SELECTOR)
        .expect("30 rows in a 100 point pane need a thumb");
    let grab = thumb.center();
    let to = gpui::point(grab.x, grab.y + px(13.0));
    cx.simulate_mouse_down(grab, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_move(to, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none());
    settle(cx);
    let scrolled = -below_the_pane_top(cx, "row-0");
    assert!(scrolled > 0.0, "the drag scrolled");
    assert_ne!(scrolled % 20.0, 0.0, "scrolled {scrolled} points");
}

#[gpui::test]
fn half_a_page_of_a_list_to_read_is_half_its_viewport_in_points(cx: &mut TestAppContext) {
    // 105 points are 5.25 rows: a list by rows would move 2 of them, 40.
    let (report, cx) = draw_reporting(
        cx,
        Rc::default(),
        list_in_pane(30, 20.0, 105.0, Vec::new(), true),
    );
    cx.update(|window, app| {
        report.scroll_half_page("test/pane/list", true, app);
        window.refresh();
    });
    settle(cx);
    assert_eq!(below_the_pane_top(cx, "row-0"), -52.5);
    cx.update(|window, app| {
        report.scroll_half_page("test/pane/list", false, app);
        window.refresh();
    });
    settle(cx);
    assert_eq!(below_the_pane_top(cx, "row-0"), 0.0);
}

#[gpui::test]
fn a_list_to_read_does_not_scroll_past_its_ends(cx: &mut TestAppContext) {
    let cx = draw(
        cx,
        Rc::default(),
        list_in_pane(10, 20.0, 90.0, Vec::new(), true),
    );
    settle(cx);
    wheel_down(cx, -30.0);
    assert_eq!(below_the_pane_top(cx, "row-0"), 0.0);
    wheel_down(cx, 500.0);
    assert_eq!(
        below_the_pane_top(cx, "row-9"),
        70.0,
        "the last row is flush"
    );
}

#[gpui::test]
fn a_grid_scrolls_by_its_rows(cx: &mut TestAppContext) {
    // Four columns of 50 point square cells in the 200 point pane, which a
    // bar's strip would narrow.
    let _system = crate::test_support::scrollbars::SystemScrollbars::hiding(true);
    let cx = draw(cx, Rc::default(), grid_of_cells(40));
    settle(cx);
    let start = top_of(cx, "face-0");
    wheel_down(cx, 30.0);
    assert_eq!(top_of(cx, "face-0"), start, "30 points are no grid row");
    wheel_down(cx, 30.0);
    assert_eq!(top_of(cx, "face-0"), start - 50.0);
    assert_eq!(
        top_of(cx, "face-4"),
        start,
        "the second grid row is at the top"
    );
}

#[gpui::test]
fn a_dragged_scrollbar_rests_with_a_whole_row_at_the_top(cx: &mut TestAppContext) {
    let cx = draw(cx, Rc::default(), rows_in_pane(30, 20.0, 100.0, Vec::new()));
    settle(cx);
    let thumb = cx
        .debug_bounds(crate::scroll::scrollbar::THUMB_SELECTOR)
        .expect("30 rows in a 100 point pane need a thumb");
    let grab = thumb.center();
    let to = gpui::point(grab.x, grab.y + px(13.0));
    cx.simulate_mouse_down(grab, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_move(to, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none());
    settle(cx);
    let scrolled = -below_the_pane_top(cx, "row-0");
    assert!(scrolled > 0.0, "the drag scrolled");
    assert_eq!(scrolled % 20.0, 0.0, "scrolled {scrolled} points");
}

#[gpui::test]
fn the_end_of_a_list_sits_flush_with_the_bottom(cx: &mut TestAppContext) {
    // Ten rows of 20 in a 90 point pane end flush 110 points down, with
    // row 5 cut at the top; a step up brings row 5 in whole.
    let cx = draw(cx, Rc::default(), rows_in_pane(10, 20.0, 90.0, Vec::new()));
    settle(cx);
    wheel_lines_down(cx, 50.0);
    assert_eq!(below_the_pane_top(cx, "row-0"), -110.0);
    assert_eq!(below_the_pane_top(cx, "row-9"), 70.0);
    wheel_lines_down(cx, -1.0);
    assert_eq!(below_the_pane_top(cx, "row-5"), 0.0);
}

#[gpui::test]
fn a_rest_with_the_bottom_row_whole_stays_in_the_next_frames(cx: &mut TestAppContext) {
    // In a 90 point pane, row 4 spans 80 to 100: a step down shows it
    // whole 10 points down, halfway between two row tops.
    let cx = draw(cx, Rc::default(), rows_in_pane(10, 20.0, 90.0, Vec::new()));
    settle(cx);
    wheel_lines_down(cx, 1.0);
    assert_eq!(below_the_pane_top(cx, "row-0"), -10.0);
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        settle(cx);
    }
    assert_eq!(below_the_pane_top(cx, "row-0"), -10.0);
    wheel_lines_down(cx, -1.0);
    assert_eq!(below_the_pane_top(cx, "row-0"), 0.0);
}

#[gpui::test]
fn a_row_selected_below_comes_in_flush_with_the_bottom(cx: &mut TestAppContext) {
    let host = Rc::new(TestHost::default());
    // Row 4 spans 80 to 100 of the 90 point pane.
    host.selected_row.set(Some(4));
    let cx = draw(cx, host.clone(), rows_in_pane(10, 20.0, 90.0, Vec::new()));
    settle(cx);
    assert_eq!(below_the_pane_top(cx, "row-4"), 70.0);
    cx.update(|window, _| window.refresh());
    settle(cx);
    assert_eq!(
        below_the_pane_top(cx, "row-4"),
        70.0,
        "the next frame keeps it"
    );

    host.select_by_key(9);
    cx.update(|window, _| window.refresh());
    settle(cx);
    assert_eq!(below_the_pane_top(cx, "row-9"), 70.0);

    host.select_by_key(0);
    cx.update(|window, _| window.refresh());
    settle(cx);
    assert_eq!(
        below_the_pane_top(cx, "row-0"),
        0.0,
        "a row above at the top"
    );
}

#[gpui::test]
fn a_pane_of_another_height_rests_at_the_nearest_row_top(cx: &mut TestAppContext) {
    // Two steps in a 95 point pane rest 25 points down, with row 5 whole
    // at the bottom; in a 90 point pane, that is no rest.
    let tree = Rc::new(RefCell::new(rows_in_pane(10, 20.0, 95.0, Vec::new())));
    let (view, cx) = draw_swappable(cx, tree.clone());
    wheel_lines_down(cx, 2.0);
    assert_eq!(below_the_pane_top(cx, "row-0"), -25.0);
    *tree.borrow_mut() = rows_in_pane(10, 20.0, 90.0, Vec::new());
    redraw(&view, cx);
    assert_eq!(below_the_pane_top(cx, "row-0"), -20.0);
}

#[gpui::test]
fn a_new_tree_without_the_rest_rests_at_the_nearest_line_top(cx: &mut TestAppContext) {
    let section = |first: u32| torchsnap_ui_kit::primitives::Section {
        title: line(&format!("from {first}")),
        first,
    };
    // 25 points down is a rest of ten rows in the 95 point pane; with two
    // section titles, the nearest line top is row 0's at 28.
    let tree = Rc::new(RefCell::new(rows_in_pane(10, 20.0, 95.0, Vec::new())));
    let (view, cx) = draw_swappable(cx, tree.clone());
    wheel_lines_down(cx, 2.0);
    assert_eq!(below_the_pane_top(cx, "row-0"), -25.0);
    *tree.borrow_mut() = rows_in_pane(10, 20.0, 95.0, vec![section(0), section(3)]);
    redraw(&view, cx);
    assert_eq!(below_the_pane_top(cx, "row-0"), 0.0);
}

/// A grid of `total` square cells of at least 50 points in a 200 by 100
/// point pane, each cell's face keyed "face-<n>".
fn grid_of_cells(total: u32) -> Primitive<String> {
    let fill = Sizing {
        size: Dimensions {
            width: Size::Fraction(1.0),
            height: Size::Fraction(1.0),
        },
        ..Sizing::default()
    };
    let cells = (0..total)
        .map(|n| keyed(&format!("face-{n}"), fill, Overflow::default(), Vec::new()))
        .collect();
    let grid = Primitive::from(VirtualGridProps {
        key: "grid".into(),
        label: line("Cells"),
        min_cell_width: 50.0,
        aspect: 1.0,
        total,
        offset: 0,
        cells,
        placeholder: keyed("placeholder", width(10.0), Overflow::default(), Vec::new()),
        active: false,
    });
    let pane = Sizing {
        size: Dimensions {
            width: Size::Points(200.0),
            height: Size::Points(100.0),
        },
        ..Sizing::default()
    };
    keyed("pane", pane, Overflow::default(), vec![grid])
}

// =========================================================
// Pictures on their way and pictures that do not come
// =========================================================

/// The skeleton tint every placeholder of the host is filled with.
fn placeholder_tint() -> gpui::Hsla {
    Colors::light()
        .placeholder
        .opacity(crate::loading::SKELETON_OPACITY)
}

/// The boxes painted in `colour` in the last frame, in window points.
fn painted_in(cx: &mut VisualTestContext, colour: gpui::Hsla) -> Vec<gpui::Bounds<gpui::Pixels>> {
    cx.update(|window, _| {
        let scale = window.scale_factor();
        crate::test_support::quads::painted_quads(window)
            .iter()
            .filter(|quad| quad.background.as_solid() == Some(colour))
            .map(|quad| {
                let bounds = quad.bounds;
                gpui::Bounds::new(
                    gpui::point(px(bounds.origin.x.0 / scale), px(bounds.origin.y.0 / scale)),
                    gpui::size(
                        px(bounds.size.width.0 / scale),
                        px(bounds.size.height.0 / scale),
                    ),
                )
            })
            .collect()
    })
}

/// A 40 by 20 point `div` keyed "frame" around an image.
fn framed_image() -> Primitive<String> {
    let image = Primitive::from(ImageProps {
        source: ImageSource::Key("shot".into()),
        alt: Alt::Decorative,
        fit: torchsnap_ui_kit::tokens::ImageFit::Contain,
    });
    keyed("frame", width(40.0), Overflow::default(), vec![image])
}

/// A `div` keyed "frame" around a picture icon of 20 points.
fn framed_picture_icon() -> Primitive<String> {
    let icon = Primitive::from(IconProps {
        icon: Icon::AssetIcon("icon.png".into()),
        size: torchsnap_ui_kit::tokens::IconSize::Md,
        color: Color::Text,
        color_in: States::default(),
        label: None,
    });
    keyed("frame", Sizing::default(), Overflow::default(), vec![icon])
}

/// Past the loading wait every placeholder keeps, one frame drawn.
fn past_the_wait(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(crate::loading::LOADING_DELAY + std::time::Duration::from_millis(50));
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
}

#[gpui::test]
fn a_picture_on_its_way_fills_its_box_with_the_placeholder_after_the_wait(cx: &mut TestAppContext) {
    // Reduce Motion stops the pulse, so the placeholder paints its tint
    // whole once the wait is over.
    cx.update(|cx| Theme::set_reduce_motion(true, cx));
    let cx = draw(cx, Rc::default(), framed_image());
    assert!(
        painted_in(cx, placeholder_tint()).is_empty(),
        "hidden during the wait"
    );
    past_the_wait(cx);
    let frame = cx.debug_bounds("frame").expect("laid out");
    assert_eq!(painted_in(cx, placeholder_tint()), [frame]);
}

#[gpui::test]
fn a_failed_picture_keeps_the_placeholder_still_from_the_first_frame(cx: &mut TestAppContext) {
    // Motion is on, so only a still placeholder paints its tint unchanged.
    let host = Rc::new(TestHost {
        pictures_fail: true,
        ..TestHost::default()
    });
    let cx = draw(cx, host, framed_image());
    let frame = cx.debug_bounds("frame").expect("laid out");
    assert_eq!(painted_in(cx, placeholder_tint()), [frame]);
    past_the_wait(cx);
    assert_eq!(painted_in(cx, placeholder_tint()), [frame]);
}

#[gpui::test]
fn a_picture_icon_on_its_way_shows_the_placeholder_in_its_box_after_the_wait(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| Theme::set_reduce_motion(true, cx));
    let cx = draw(cx, Rc::default(), framed_picture_icon());
    assert!(
        painted_in(cx, placeholder_tint()).is_empty(),
        "hidden during the wait"
    );
    past_the_wait(cx);
    let painted = painted_in(cx, placeholder_tint());
    assert_eq!(painted.len(), 1, "{painted:?}");
    assert_eq!(painted[0].size, gpui::size(px(20.0), px(20.0)));
}

#[gpui::test]
fn a_template_icon_is_drawn_from_its_svg_and_never_waits_for_a_picture(cx: &mut TestAppContext) {
    cx.update(|cx| Theme::set_reduce_motion(true, cx));
    let host = Rc::new(TestHost {
        template_icon: Some("/usr/share/icons/display-symbolic.svg".into()),
        ..TestHost::default()
    });
    let cx = draw(cx, Rc::clone(&host), framed_picture_icon());
    past_the_wait(cx);
    assert!(painted_in(cx, placeholder_tint()).is_empty());
    assert!(
        host.icon_sides.borrow().is_empty(),
        "no picture was asked for"
    );
}

#[gpui::test]
fn a_failed_picture_icon_keeps_the_placeholder_still_in_its_box(cx: &mut TestAppContext) {
    let host = Rc::new(TestHost {
        pictures_fail: true,
        ..TestHost::default()
    });
    let cx = draw(cx, host, framed_picture_icon());
    let painted = painted_in(cx, placeholder_tint());
    assert_eq!(painted.len(), 1, "{painted:?}");
    assert_eq!(painted[0].size, gpui::size(px(20.0), px(20.0)));
}

/// A `div` keyed "frame" of `width` by `height` points around an image.
fn image_in_box(width: f32, height: f32) -> Primitive<String> {
    let image = Primitive::from(ImageProps {
        source: ImageSource::Key("shot".into()),
        alt: Alt::Decorative,
        fit: torchsnap_ui_kit::tokens::ImageFit::Contain,
    });
    let sizing = Sizing {
        size: Dimensions {
            width: Size::Points(width),
            height: Size::Points(height),
        },
        ..Sizing::default()
    };
    keyed("frame", sizing, Overflow::default(), vec![image])
}

fn failing_host() -> Rc<TestHost> {
    Rc::new(TestHost {
        pictures_fail: true,
        ..TestHost::default()
    })
}

/// The box of an 80 by 60 point cell keyed "cell" in a `div` laid out
/// along `axis`, and the box its image reported, once the image shows a
/// decoded `width` by `height` pixel picture as `fit` says. The cell is a
/// flex item, which does not shrink below its content along the axis.
fn decoded_cell(
    cx: &mut TestAppContext,
    axis: Axis,
    fit: torchsnap_ui_kit::tokens::ImageFit,
    (width, height): (u32, u32),
) -> (gpui::Bounds<gpui::Pixels>, gpui::Bounds<gpui::Pixels>) {
    let image = Primitive::from(ImageProps {
        source: ImageSource::Key("shot".into()),
        alt: Alt::Decorative,
        fit,
    });
    let sizing = Sizing {
        size: Dimensions {
            width: Size::Points(80.0),
            height: Size::Points(60.0),
        },
        ..Sizing::default()
    };
    let cell = keyed("cell", sizing, Overflow::default(), vec![image]);
    let tree = Primitive::from(DivProps {
        layout: Layout {
            axis,
            ..Layout::default()
        },
        children: vec![cell],
        ..DivProps::default()
    });
    let pixels = ::image::RgbaImage::from_pixel(width, height, ::image::Rgba([200, 30, 30, 255]));
    let host = Rc::new(TestHost {
        decoded: Some(Arc::new(gpui::RenderImage::new(vec![::image::Frame::new(
            pixels,
        )]))),
        ..TestHost::default()
    });
    let (report, cx) = draw_reporting(cx, host, tree);
    let cell = cx.debug_bounds("cell").expect("laid out");
    let images = report.images();
    assert_eq!(images.len(), 1, "{images:?}");
    (cell, images[0].bounds)
}

#[gpui::test]
fn a_decoded_picture_keeps_the_box_its_placeholder_had(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::tokens::ImageFit;

    // A square picture in a column would make the cell as tall as it is
    // wide, a wide one in a row as wide as twice its height: each the
    // axis the cell grows along to fit its content.
    let cases = [(Axis::Vertical, (8, 8)), (Axis::Horizontal, (16, 8))];
    let mut wrong = Vec::new();
    for (axis, picture) in cases {
        for fit in [ImageFit::Contain, ImageFit::Cover] {
            let (cell, drawn) = decoded_cell(cx, axis, fit, picture);
            if cell.size != gpui::size(px(80.0), px(60.0)) || drawn != cell {
                wrong.push(format!(
                    "{axis:?} {fit:?} {picture:?}: cell {:?}, image {:?}",
                    cell.size, drawn.size
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The bounds of the glyph of a failed picture in the last frame, if one
/// was drawn.
fn failed_glyph(cx: &mut VisualTestContext) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(super::image::FAILED_GLYPH_SELECTOR)
}

/// Asserts that `glyph` is a square of `side` points in the middle of
/// `frame`, to a hundredth of a point.
fn assert_centred_square(
    glyph: gpui::Bounds<gpui::Pixels>,
    frame: gpui::Bounds<gpui::Pixels>,
    side: f32,
) {
    let close = |a: gpui::Pixels, b: f32| (f32::from(a) - b).abs() < 0.01;
    assert!(
        close(glyph.size.width, side) && close(glyph.size.height, side),
        "a square of {side} points, got {glyph:?}"
    );
    let (centre, middle) = (glyph.center(), frame.center());
    assert!(
        close(centre.x, f32::from(middle.x)) && close(centre.y, f32::from(middle.y)),
        "centred in {frame:?}, got {glyph:?}"
    );
}

#[test]
fn the_glyph_of_a_failed_picture_is_the_embedded_photo_heroicon() {
    assert_eq!(super::image::FAILED_GLYPH, "photo");
    assert_eq!(
        crate::assets::hero_icon_path(&crate::assets::HeroIconAssets, super::image::FAILED_GLYPH),
        "heroicons/photo.svg",
        "the icon set holds it, so it is not the fallback"
    );
}

#[gpui::test]
fn a_failed_picture_in_a_large_box_shows_the_glyph_centred_at_two_fifths_of_its_height(
    cx: &mut TestAppContext,
) {
    let cx = draw(cx, failing_host(), image_in_box(200.0, 100.0));
    let frame = cx.debug_bounds("frame").expect("laid out");
    let glyph = failed_glyph(cx).expect("a box of 100 points holds the glyph");
    assert_centred_square(glyph, frame, 40.0);
    assert_eq!(
        painted_in(cx, placeholder_tint()),
        [frame],
        "the placeholder stays under it"
    );
}

#[gpui::test]
fn the_glyph_of_a_failed_picture_stops_growing_at_48_points(cx: &mut TestAppContext) {
    let cx = draw(cx, failing_host(), image_in_box(400.0, 300.0));
    let frame = cx.debug_bounds("frame").expect("laid out");
    let glyph = failed_glyph(cx).expect("a large box holds the glyph");
    assert_centred_square(glyph, frame, 48.0);
}

#[gpui::test]
fn a_failed_picture_in_a_box_of_48_points_shows_the_glyph(cx: &mut TestAppContext) {
    let cx = draw(cx, failing_host(), image_in_box(48.0, 48.0));
    let frame = cx.debug_bounds("frame").expect("laid out");
    let glyph = failed_glyph(cx).expect("48 points is the least box with a glyph");
    // Two fifths of 48 points is 19.2, rounded to the whole points that
    // layout gives a box.
    assert_centred_square(glyph, frame, 19.0);
}

#[gpui::test]
fn a_failed_picture_in_a_box_shorter_than_48_points_shows_no_glyph(cx: &mut TestAppContext) {
    let cx = draw(cx, failing_host(), image_in_box(300.0, 47.0));
    assert_eq!(failed_glyph(cx), None);
    let frame = cx.debug_bounds("frame").expect("laid out");
    assert_eq!(painted_in(cx, placeholder_tint()), [frame]);
}

#[gpui::test]
fn a_failed_picture_in_a_box_narrower_than_48_points_shows_no_glyph(cx: &mut TestAppContext) {
    let cx = draw(cx, failing_host(), image_in_box(47.0, 200.0));
    assert_eq!(failed_glyph(cx), None);
}

#[gpui::test]
fn a_failed_picture_icon_of_the_largest_size_shows_no_glyph(cx: &mut TestAppContext) {
    let icon = Primitive::from(IconProps {
        icon: Icon::AssetIcon("icon.png".into()),
        size: torchsnap_ui_kit::tokens::IconSize::Xl,
        color: Color::Text,
        color_in: States::default(),
        label: None,
    });
    let cx = draw(
        cx,
        failing_host(),
        keyed("frame", Sizing::default(), Overflow::default(), vec![icon]),
    );
    let painted = painted_in(cx, placeholder_tint());
    assert_eq!(painted.len(), 1, "the placeholder is drawn: {painted:?}");
    assert_eq!(failed_glyph(cx), None);
}

#[gpui::test]
fn a_picture_on_its_way_in_a_large_box_shows_no_glyph(cx: &mut TestAppContext) {
    cx.update(|cx| Theme::set_reduce_motion(true, cx));
    let cx = draw(cx, Rc::default(), image_in_box(200.0, 100.0));
    assert_eq!(failed_glyph(cx), None, "during the wait");
    past_the_wait(cx);
    let frame = cx.debug_bounds("frame").expect("laid out");
    assert_eq!(
        painted_in(cx, placeholder_tint()),
        [frame],
        "the placeholder is drawn"
    );
    assert_eq!(failed_glyph(cx), None, "after the wait");
}

// =========================================================
// A selected row the list has not been sent
// =========================================================

#[gpui::test]
fn a_selected_row_the_list_has_not_been_sent_draws_its_placeholder_selected(
    cx: &mut TestAppContext,
) {
    let placeholder = Primitive::from(DivProps {
        sizing: width(40.0),
        look: Look {
            selected: Some(Style {
                fill: Some(Color::Selection),
                ..Style::default()
            }),
            ..Look::default()
        },
        ..DivProps::default()
    });
    let rows = (0..2)
        .map(|n| {
            keyed(
                &format!("row-{n}"),
                width(10.0),
                Overflow::default(),
                Vec::new(),
            )
        })
        .collect();
    let list = Primitive::from(VirtualListProps {
        key: "list".into(),
        label: line("Rows"),
        row_height: 20.0,
        section_height: None,
        total: 10,
        offset: 0,
        rows,
        sections: Vec::new(),
        placeholder,
        scroll_x: false,
        reading: false,
        active: false,
    });
    let pane = Sizing {
        size: Dimensions {
            width: Size::Points(200.0),
            height: Size::Points(100.0),
        },
        ..Sizing::default()
    };
    let host = Rc::new(TestHost::default());
    host.selected_row.set(Some(3));
    let (_, cx) = draw_reporting(
        cx,
        host,
        keyed("pane", pane, Overflow::default(), vec![list]),
    );
    let pane = cx.debug_bounds("pane").expect("laid out");
    let painted = painted_in(cx, Colors::light().selection);
    assert_eq!(
        painted.len(),
        1,
        "only the selected placeholder: {painted:?}"
    );
    assert_eq!(
        painted[0].origin.y - pane.origin.y,
        px(60.0),
        "the fourth row"
    );
}

// =========================================================
// A list the search field scrolls
// =========================================================

#[gpui::test]
fn a_list_hands_its_owner_the_handle_that_scrolls_it(cx: &mut TestAppContext) {
    let (report, cx) = draw_reporting(cx, Rc::default(), long_list());
    let handle = report
        .scroll_handle("test/pane/list")
        .expect("the list hands out its handle");
    handle.set_offset(gpui::point(px(0.0), px(-40.0)));
    cx.update(|window, _| window.refresh());
    settle(cx);
    let list = report.collection("test/pane/list").expect("drawn");
    assert_eq!(list.visible, 2..7, "the list rests two rows down");
}

// =========================================================
// The focus ring of a look
// =========================================================

/// A row of the kit's outline button keyed `save` and a 20 point `div`
/// keyed `after` right behind it.
fn button_row(disabled: bool) -> Primitive<String> {
    use torchsnap_ui_kit::components::{Button, button};
    let save = button(Button {
        disabled,
        ..Button::new("save", line("Save"), Actions::new())
    });
    let after = keyed("after", width(20.0), Overflow::default(), Vec::new());
    Primitive::from(DivProps {
        layout: Layout {
            align: torchsnap_ui_kit::tokens::Align::Center,
            ..Layout::default()
        },
        children: vec![save, after],
        ..DivProps::default()
    })
}

/// [`button_row`] drawn with the button focused when `focused`.
fn draw_button(cx: &mut TestAppContext, focused: bool, disabled: bool) -> &mut VisualTestContext {
    let host = TestHost {
        focused: if focused {
            vec!["save".into()]
        } else {
            Vec::new()
        },
        ..TestHost::default()
    };
    draw(cx, Rc::new(host), button_row(disabled))
}

#[gpui::test]
fn a_focused_button_draws_the_focus_ring_outside_its_frame(cx: &mut TestAppContext) {
    let cx = draw_button(cx, true, false);
    let frame = cx.debug_bounds("save").expect("laid out");
    let (ring, radius) =
        crate::test_support::ring::ring_quad(cx).expect("a focused button draws the ring");
    assert_eq!(ring, frame.dilate(px(crate::focus_ring::REACH)));
    let corner = f32::from(Metrics::standard().radius_md);
    assert_eq!(radius, corner + crate::focus_ring::REACH);
}

#[gpui::test]
fn a_button_that_is_not_focused_or_is_disabled_draws_no_ring(cx: &mut TestAppContext) {
    let unfocused = crate::test_support::ring::ring_quad(draw_button(cx, false, false));
    assert_eq!(unfocused, None, "unfocused");
    let disabled = crate::test_support::ring::ring_quad(draw_button(cx, true, true));
    assert_eq!(disabled, None, "focused but disabled");
}

#[gpui::test]
fn the_focus_ring_takes_no_room(cx: &mut TestAppContext) {
    let bounds = |cx: &mut VisualTestContext| {
        (
            cx.debug_bounds("save").expect("laid out"),
            cx.debug_bounds("after").expect("laid out"),
        )
    };
    let unfocused = bounds(draw_button(cx, false, false));
    let focused = bounds(draw_button(cx, true, false));
    assert_eq!(focused, unfocused);
}

// =========================================================
// A selection follows the keys, not the pointer
// =========================================================

/// A host whose selections are a [`keyboard::Keyboard`]'s, as the
/// launcher's are: the pointer selects the actionable it moves over, and a
/// test moves the selection by key through `keyboard`.
struct KeyboardHost {
    keyboard: RefCell<keyboard::Keyboard>,
    report: report::FrameReport,
}

fn parsed_document(
    _: &str,
    source: &torchsnap_ui_kit::text::Block,
) -> Option<Arc<torchsnap_markdown::Document>> {
    Some(Arc::new(torchsnap_markdown::parse(source)))
}

impl KeyboardHost {
    fn new() -> Rc<Self> {
        Rc::new(Self {
            keyboard: RefCell::new(keyboard::Keyboard::new("test")),
            report: report::FrameReport::default(),
        })
    }

    fn settle(&self, tree: &Primitive<String>, reset: bool) {
        self.keyboard
            .borrow_mut()
            .settle(tree, &parsed_document, reset);
    }

    fn stop(&self, path: &str) -> usize {
        self.keyboard.borrow().stop_at(path).expect("a stop")
    }

    fn selected_row(&self, path: &str) -> Option<u32> {
        self.keyboard.borrow().selected_rows().get(path).copied()
    }

    fn selected_key(&self, path: &str) -> Option<String> {
        let stop = self.stop(path);
        self.keyboard.borrow().current(stop)?.key
    }
}

impl TreeOwner<String> for KeyboardHost {
    fn actionable_state(&self, path: &str) -> ActionableState {
        ActionableState {
            selected: self.keyboard.borrow().selected_members().contains(path),
            ..ActionableState::default()
        }
    }

    fn selected_index(&self, path: &str) -> Option<u32> {
        self.selected_row(path)
    }

    fn reveal(&self, path: &str) -> u64 {
        self.keyboard
            .borrow()
            .reveals()
            .get(path)
            .copied()
            .unwrap_or(0)
    }

    fn overlay_shows(&self) -> bool {
        self.keyboard.borrow().overlay_shows()
    }

    fn image(&self, _: &str, _: &ImageSource) -> Picture {
        Picture::Loading
    }

    fn icon_image(&self, _: &Icon, _: f32) -> Picture {
        Picture::Loading
    }

    fn document(
        &self,
        path: &str,
        source: &torchsnap_ui_kit::text::Block,
    ) -> Option<Arc<torchsnap_markdown::Document>> {
        parsed_document(path, source)
    }

    fn pointed(&self, path: &str, _: gpui::Point<gpui::Pixels>, window: &mut Window, _: &mut App) {
        if self.keyboard.borrow_mut().select_path(path) {
            window.refresh();
        }
    }

    fn now(&self) -> Now {
        Now {
            unix_seconds: 1_764_201_600,
            utc_offset_seconds: 0,
        }
    }
}

/// A window that draws the tree in `tree` for `host`; a test swaps the
/// tree, settles it into the host's keyboard and notifies the view.
struct KeyboardView {
    host: Rc<KeyboardHost>,
    tree: Rc<RefCell<Primitive<String>>>,
}

impl gpui::Render for KeyboardView {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let owner = self.host.clone() as Rc<dyn TreeOwner<String>>;
        TreeElement::new("test", Arc::new(self.tree.borrow().clone()), owner)
            .report_to(self.host.report.clone())
    }
}

fn draw_with_keyboard(
    cx: &mut TestAppContext,
    host: Rc<KeyboardHost>,
    tree: Rc<RefCell<Primitive<String>>>,
) -> (gpui::Entity<KeyboardView>, &mut VisualTestContext) {
    host.settle(&tree.borrow(), false);
    let (view, cx) = cx.add_window_view(move |_, _| KeyboardView { host, tree });
    settle(cx);
    (view, cx)
}

/// Moves the selection of the stop at `path` one step along `arrow`, as
/// the arrow key does, and draws the frames after it.
fn arrow(host: &KeyboardHost, path: &str, arrow: stops::Arrow, cx: &mut VisualTestContext) {
    let stop = host.stop(path);
    let moved = host
        .keyboard
        .borrow_mut()
        .move_in(stop, arrow, &host.report);
    assert!(moved, "the selection moved");
    cx.update(|window, _| window.refresh());
    settle(cx);
}

/// `total` rows of 20 points in a 200 by 90 point pane, each an actionable
/// keyed "row-<n>" around a 40 point wide box.
fn pointable_rows(total: u32) -> Primitive<String> {
    let rows = (0..total)
        .map(|n| {
            Primitive::from(ActionableProps {
                key: format!("row-{n}"),
                label: line("Row"),
                actions: Actions::new().primary("Open", "open".to_owned()),
                disabled: false,
                query_preview: None,
                child: keyed(
                    &format!("face-{n}"),
                    width(40.0),
                    Overflow::default(),
                    Vec::new(),
                ),
            })
        })
        .collect();
    let list = Primitive::from(VirtualListProps {
        key: "list".into(),
        label: line("Rows"),
        row_height: 20.0,
        section_height: None,
        total,
        offset: 0,
        rows,
        sections: Vec::new(),
        placeholder: keyed("placeholder", width(10.0), Overflow::default(), Vec::new()),
        scroll_x: false,
        reading: false,
        active: false,
    });
    let pane = Sizing {
        size: Dimensions {
            width: Size::Points(200.0),
            height: Size::Points(90.0),
        },
        ..Sizing::default()
    };
    keyed("pane", pane, Overflow::default(), vec![list])
}

#[gpui::test]
fn a_shorter_tree_after_a_reset_shows_its_first_row_at_the_top(cx: &mut TestAppContext) {
    let host = KeyboardHost::new();
    let tree = Rc::new(RefCell::new(rows_in_pane(30, 20.0, 90.0, Vec::new())));
    let (view, cx) = draw_with_keyboard(cx, host.clone(), tree.clone());
    wheel_lines_down(cx, 10.0);
    assert!(
        below_the_pane_top(cx, "row-0") < -100.0,
        "the wheel scrolled away from row 0, which stays selected"
    );

    // A new query: ten rows, the selection back on row 0, where it was.
    *tree.borrow_mut() = rows_in_pane(10, 20.0, 90.0, Vec::new());
    host.settle(&tree.borrow(), true);
    view.update(cx, |_, cx| cx.notify());
    settle(cx);
    assert_eq!(host.selected_row("test/pane/list"), Some(0));
    assert_eq!(below_the_pane_top(cx, "row-0"), 0.0);
}

#[gpui::test]
fn the_pointer_selects_a_cut_row_where_it_is_and_down_brings_the_next_one_in(
    cx: &mut TestAppContext,
) {
    // Row 4 spans 80 to 100 of the 90 point pane.
    let host = KeyboardHost::new();
    let tree = Rc::new(RefCell::new(pointable_rows(10)));
    let (_, cx) = draw_with_keyboard(cx, host.clone(), tree);
    let pane = cx.debug_bounds("pane").expect("laid out");
    cx.simulate_mouse_move(
        gpui::point(pane.origin.x + px(20.0), pane.origin.y + px(85.0)),
        None,
        gpui::Modifiers::none(),
    );
    settle(cx);
    assert_eq!(host.selected_row("test/pane/list"), Some(4));
    assert_eq!(
        below_the_pane_top(cx, "row-4"),
        80.0,
        "the pointer scrolls nothing"
    );

    arrow(&host, "test/pane/list", stops::Arrow::Down, cx);
    assert_eq!(host.selected_row("test/pane/list"), Some(5));
    assert_eq!(
        below_the_pane_top(cx, "row-5"),
        70.0,
        "Down brings row 5 in flush with the bottom"
    );
}

/// A 100 point square scroll area keyed "area" around a tabgroup keyed
/// "group" of ten 40 point high buttons stacked, keyed "b<n>".
fn buttons_in_a_scroll_area() -> Primitive<String> {
    let face = Sizing {
        size: Dimensions {
            width: Size::Points(80.0),
            height: Size::Points(40.0),
        },
        shrink: 0.0,
        ..Sizing::default()
    };
    let buttons = (0..10)
        .map(|n| {
            Primitive::from(ActionableProps {
                key: format!("b{n}"),
                label: line("Button"),
                actions: Actions::new().primary("Press", "press".to_owned()),
                disabled: false,
                query_preview: None,
                child: Primitive::from(DivProps {
                    sizing: face,
                    ..DivProps::default()
                }),
            })
        })
        .collect();
    // The column keeps its 400 points, as a row of the area would squeeze
    // it to the area's height.
    let column = Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            ..Layout::default()
        },
        sizing: Sizing {
            shrink: 0.0,
            ..Sizing::default()
        },
        children: buttons,
        ..DivProps::default()
    });
    let group = Primitive::from(TabgroupProps {
        key: "group".into(),
        active: false,
        initial: None,
        child: column,
    });
    Primitive::from(DivProps {
        key: Some("area".into()),
        layout: Layout {
            axis: Axis::Vertical,
            ..Layout::default()
        },
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(100.0),
                height: Size::Points(100.0),
            },
            shrink: 0.0,
            ..Sizing::default()
        },
        overflow: scrolls_y(OverflowMode::Auto),
        children: vec![group],
        ..DivProps::default()
    })
}

#[gpui::test]
fn the_keys_scroll_a_tabgroups_selection_into_its_scroll_area_and_the_pointer_does_not(
    cx: &mut TestAppContext,
) {
    let host = KeyboardHost::new();
    let tree = Rc::new(RefCell::new(buttons_in_a_scroll_area()));
    let (_, cx) = draw_with_keyboard(cx, host.clone(), tree);
    let group = "test/area/group";
    for _ in 0..4 {
        arrow(&host, group, stops::Arrow::Down, cx);
    }
    assert_eq!(host.selected_key(group).as_deref(), Some("b4"));
    let area = cx.debug_bounds("area").expect("laid out");
    let b4 = cx.debug_bounds("b4").expect("laid out");
    assert!(
        b4.top() >= area.top() && b4.bottom() <= area.bottom(),
        "button 4 is in view: {b4:?} in {area:?}"
    );

    // Button 2 is cut at the top now; the pointer selects it where it is.
    let b2 = cx.debug_bounds("b2").expect("laid out");
    assert!(b2.top() < area.top(), "{b2:?} in {area:?}");
    cx.simulate_mouse_move(
        gpui::point(b2.center().x, area.top() + px(5.0)),
        None,
        gpui::Modifiers::none(),
    );
    settle(cx);
    assert_eq!(host.selected_key(group).as_deref(), Some("b2"));
    assert_eq!(
        cx.debug_bounds("b2").expect("laid out"),
        b2,
        "the pointer scrolls nothing"
    );
}

// =========================================================
// A grid before and without a width
// =========================================================

/// A grid of `total` image cells, at least 50 points wide and square, in
/// a pane `pane_width` wide and 100 high.
fn grid_of_images(total: u32, pane_width: f32) -> Primitive<String> {
    let cells = (0..total)
        .map(|n| {
            Primitive::from(ImageProps {
                source: ImageSource::Key(format!("cell-{n}")),
                alt: Alt::Decorative,
                fit: torchsnap_ui_kit::tokens::ImageFit::Cover,
            })
        })
        .collect();
    let grid = Primitive::from(VirtualGridProps {
        key: "grid".into(),
        label: line("Cells"),
        min_cell_width: 50.0,
        aspect: 1.0,
        total,
        offset: 0,
        cells,
        placeholder: keyed("placeholder", width(10.0), Overflow::default(), Vec::new()),
        active: false,
    });
    let pane = Sizing {
        size: Dimensions {
            width: Size::Points(pane_width),
            height: Size::Points(100.0),
        },
        ..Sizing::default()
    };
    keyed("pane", pane, Overflow::default(), vec![grid])
}

#[gpui::test]
fn a_grid_draws_no_cell_before_it_knows_its_width(cx: &mut TestAppContext) {
    let host = Rc::new(TestHost::default());
    let report = report::FrameReport::default();
    let (owner, filled) = (host.clone(), report.clone());
    let (_, cx) = probe(cx, move || {
        let owner = owner.clone() as Rc<dyn TreeOwner<String>>;
        TreeElement::new("test", Arc::new(grid_of_images(1_000, 200.0)), owner)
            .report_to(filled.clone())
            .into_any_element()
    });
    assert_eq!(
        host.images.borrow().len(),
        0,
        "the first frame draws no cell"
    );
    assert!(report.images().is_empty(), "{:?}", report.images());

    host.images.borrow_mut().clear();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    // Four columns of 50 points; the rows from 200 points above the pane
    // to 200 below it are six.
    let asked = host.images.borrow().len();
    assert!((1..=24).contains(&asked), "{asked} cells drawn");
    let images = report.images();
    assert!(
        images
            .iter()
            .all(|image| image.bounds.size.height > px(0.0)),
        "{images:?}"
    );
}

#[gpui::test]
fn a_grid_at_a_width_of_zero_draws_nothing_and_asks_for_no_more_frames(cx: &mut TestAppContext) {
    let host = Rc::new(TestHost::default());
    let cx = draw(cx, host.clone(), grid_of_images(1_000, 0.0));
    let mut asked = 0;
    for _ in 0..4 {
        asked = cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
    assert_eq!(asked, 0, "the last frames asked for no other");
    assert!(host.images.borrow().is_empty(), "no cell is drawn");
}

// =========================================================
// A list as wide as its widest row
// =========================================================

/// A list that scrolls sideways in a 200 by 100 point pane: thirty rows of
/// 20 points keyed "w-<n>", 100 points wide except row 20, which is 500.
fn list_with_one_wide_row() -> Primitive<String> {
    let rows = (0..30)
        .map(|n| {
            let sizing = Sizing {
                size: Dimensions {
                    width: Size::Points(if n == 20 { 500.0 } else { 100.0 }),
                    height: Size::Points(20.0),
                },
                shrink: 0.0,
                ..Sizing::default()
            };
            keyed(&format!("w-{n}"), sizing, Overflow::default(), Vec::new())
        })
        .collect();
    let list = Primitive::from(VirtualListProps {
        key: "list".into(),
        label: line("Lines"),
        row_height: 20.0,
        section_height: None,
        total: 30,
        offset: 0,
        rows,
        sections: Vec::new(),
        placeholder: keyed("placeholder", width(10.0), Overflow::default(), Vec::new()),
        scroll_x: true,
        reading: false,
        active: false,
    });
    let pane = Sizing {
        size: Dimensions {
            width: Size::Points(200.0),
            height: Size::Points(100.0),
        },
        ..Sizing::default()
    };
    keyed("pane", pane, Overflow::default(), vec![list])
}

fn shows_a_horizontal_thumb(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(crate::scroll::scrollbar::THUMB_SELECTOR_HORIZONTAL)
        .is_some()
}

#[gpui::test]
fn a_wide_row_that_scrolls_in_from_below_widens_the_list(cx: &mut TestAppContext) {
    let cx = draw(cx, Rc::default(), list_with_one_wide_row());
    settle(cx);
    settle(cx);
    assert!(!shows_a_horizontal_thumb(cx), "the rows in view fit");
    wheel_lines_down(cx, 20.0);
    // The frame that draws row 20 measures it, the next one widens the
    // content, and the one after shows the bar.
    settle(cx);
    assert!(cx.debug_bounds("w-20").is_some(), "row 20 is drawn");
    assert!(
        shows_a_horizontal_thumb(cx),
        "row 20 is wider than the pane"
    );
}

#[gpui::test]
fn rows_no_wider_than_the_viewport_do_not_make_the_list_scroll_sideways(cx: &mut TestAppContext) {
    // The 30 rows scroll vertically, so an always shown bar's strip
    // narrows the viewport below the width the rows were stretched to.
    for hides in [false, true] {
        let _system = crate::test_support::scrollbars::SystemScrollbars::hiding(hides);
        let cx = draw(cx, Rc::default(), list_with_one_wide_row());
        for _ in 0..4 {
            settle(cx);
        }
        assert!(
            !shows_a_horizontal_thumb(cx),
            "no row in view is wider than the list, hiding {hides}"
        );
    }
}

/// How far the bottom of the last row of the list with one wide row, at
/// the end of its scroll, is above the bottom of its 100 point pane.
fn last_row_above_the_pane_bottom(cx: &mut TestAppContext, hides: bool) -> f32 {
    let _system = crate::test_support::scrollbars::SystemScrollbars::hiding(hides);
    let cx = draw(cx, Rc::default(), list_with_one_wide_row());
    settle(cx);
    // Row 20 is measured, then the content widens, then the bar's strip
    // comes. The list stays as wide once the row is out of view again.
    wheel_lines_down(cx, 20.0);
    settle(cx);
    settle(cx);
    wheel_lines_down(cx, 20.0);
    let pane = cx.debug_bounds("pane").expect("the pane");
    let last = cx.debug_bounds("w-29").expect("the last row");
    f32::from(pane.bottom() - last.bottom())
}

#[gpui::test]
fn a_list_that_scrolls_sideways_ends_its_rows_above_an_always_shown_bar(cx: &mut TestAppContext) {
    let strip = crate::scroll::scrollbar::TRACK_WIDTH;
    assert_eq!(last_row_above_the_pane_bottom(cx, false), strip);
}

#[gpui::test]
fn a_list_that_scrolls_sideways_fills_its_pane_on_a_hiding_system(cx: &mut TestAppContext) {
    assert_eq!(last_row_above_the_pane_bottom(cx, true), 0.0);
}

#[gpui::test]
fn unwrapped_code_wider_than_its_pane_scrolls_sideways(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::components::{Code, code};
    let text = torchsnap_ui_kit::text::Block::new(format!("short\n{}", "x".repeat(300)))
        .expect("the code fits a block");
    let pane = Sizing {
        size: Dimensions {
            width: Size::Points(200.0),
            height: Size::Points(100.0),
        },
        ..Sizing::default()
    };
    let tree = keyed(
        "pane",
        pane,
        Overflow::default(),
        vec![code(Code::new("code", text.clone()))],
    );
    let (report, cx) = draw_reporting(cx, Rc::default(), tree);
    settle(cx);
    settle(cx);
    assert!(
        shows_a_horizontal_thumb(cx),
        "300 characters are wider than 200 points"
    );
    let handle = report
        .scroll_handle("test/pane/code")
        .expect("the code scrolls");
    wheel_right(cx, 120.0);
    assert!(handle.offset().x < px(0.0), "{:?}", handle.offset());
}

// =========================================================
// When the bars of a tree show
// =========================================================

fn host_with_scrollbars(scrollbars: ScrollbarVisibility) -> Rc<TestHost> {
    Rc::new(TestHost {
        scrollbars,
        ..TestHost::default()
    })
}

fn shows_a_thumb(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(crate::scroll::scrollbar::THUMB_SELECTOR)
        .is_some()
}

/// The width of the viewport of the scrolling `div` `pane` that
/// `scroller` builds, drawn for `host`, and whether its bar shows a thumb.
fn pane_viewport_width(
    cx: &mut TestAppContext,
    host: Rc<TestHost>,
    overflow: Overflow,
) -> (f32, bool) {
    let (report, cx) = draw_reporting(cx, host, scroller("pane", overflow, 100.0, 400.0));
    settle(cx);
    let handle = report.scroll_handle("test/pane").expect("the pane scrolls");
    (f32::from(handle.bounds().size.width), shows_a_thumb(cx))
}

#[gpui::test]
fn the_owner_of_a_tree_makes_the_bars_of_its_scrolling_divs_show_on_hover_only(
    cx: &mut TestAppContext,
) {
    let _system = crate::test_support::scrollbars::SystemScrollbars::hiding(false);
    let strip = crate::scroll::scrollbar::TRACK_WIDTH;
    let follows = host_with_scrollbars(ScrollbarVisibility::FollowSystem);
    let (width, thumb) = pane_viewport_width(cx, follows, scrolls_y(OverflowMode::Auto));
    assert_eq!(width, 100.0 - strip, "a showing system takes the strip");
    assert!(thumb);

    let on_hover = host_with_scrollbars(ScrollbarVisibility::OnHover);
    let (width, thumb) = pane_viewport_width(cx, on_hover, scrolls_y(OverflowMode::Auto));
    assert_eq!(width, 100.0, "on hover takes no strip");
    assert!(!thumb, "and shows no bar at rest");
}

#[gpui::test]
fn a_div_of_overflow_scroll_keeps_its_bar_under_an_owner_that_shows_bars_on_hover_only(
    cx: &mut TestAppContext,
) {
    let _system = crate::test_support::scrollbars::SystemScrollbars::hiding(false);
    let on_hover = host_with_scrollbars(ScrollbarVisibility::OnHover);
    let (width, thumb) = pane_viewport_width(cx, on_hover, scrolls_y(OverflowMode::Scroll));
    assert_eq!(width, 100.0 - crate::scroll::scrollbar::TRACK_WIDTH);
    assert!(thumb);
}

#[gpui::test]
fn an_owner_that_asks_for_no_bars_gets_none_and_the_div_still_scrolls(cx: &mut TestAppContext) {
    for hides in [false, true] {
        let _system = crate::test_support::scrollbars::SystemScrollbars::hiding(hides);
        let never = host_with_scrollbars(ScrollbarVisibility::Never);
        let tree = scroller("pane", scrolls_y(OverflowMode::Scroll), 100.0, 400.0);
        let (_, cx) = draw_reporting(cx, never, tree);
        assert!(!shows_a_thumb(cx), "system hiding {hides}");
        let start = top_of(cx, "tall");
        wheel_down(cx, 40.0);
        assert_eq!(top_of(cx, "tall"), start - 40.0, "system hiding {hides}");
    }
}

#[gpui::test]
fn a_list_under_an_owner_that_shows_bars_on_hover_only_shows_none_at_rest(cx: &mut TestAppContext) {
    let _system = crate::test_support::scrollbars::SystemScrollbars::hiding(false);
    let follows = host_with_scrollbars(ScrollbarVisibility::FollowSystem);
    let cx = draw(cx, follows, rows_in_pane(30, 20.0, 100.0, Vec::new()));
    settle(cx);
    assert!(shows_a_thumb(cx), "a showing system shows the bar");

    let on_hover = host_with_scrollbars(ScrollbarVisibility::OnHover);
    let cx = draw(cx, on_hover, rows_in_pane(30, 20.0, 100.0, Vec::new()));
    settle(cx);
    assert!(!shows_a_thumb(cx), "on hover shows none at rest");
}

#[gpui::test]
fn a_grid_under_an_owner_that_shows_bars_on_hover_only_keeps_the_whole_width(
    cx: &mut TestAppContext,
) {
    // Four columns of 50 point cells fill the 200 point pane; a strip makes
    // the cells narrower.
    let _system = crate::test_support::scrollbars::SystemScrollbars::hiding(false);
    let cell_width = |cx: &mut VisualTestContext| {
        f32::from(
            cx.debug_bounds("face-0")
                .expect("the first cell")
                .size
                .width,
        )
    };
    let follows = host_with_scrollbars(ScrollbarVisibility::FollowSystem);
    let cx = draw(cx, follows, grid_of_cells(40));
    for _ in 0..4 {
        settle(cx);
    }
    assert!(cell_width(cx) < 50.0, "a showing system takes a strip");

    let on_hover = host_with_scrollbars(ScrollbarVisibility::OnHover);
    let cx = draw(cx, on_hover, grid_of_cells(40));
    for _ in 0..4 {
        settle(cx);
    }
    assert_eq!(cell_width(cx), 50.0);
    assert!(!shows_a_thumb(cx));
}

// =========================================================
// The longest list the host takes
// =========================================================

#[gpui::test]
fn the_longest_list_the_host_takes_draws_its_last_row_in_bounded_time(cx: &mut TestAppContext) {
    // 707 899 rows of 23.7 points are just under the 2^24 points the
    // host takes; the last three are sent.
    let total = 707_899_u32;
    let rows = (total - 3..total)
        .map(|n| {
            keyed(
                &format!("row-{n}"),
                width(10.0),
                Overflow::default(),
                Vec::new(),
            )
        })
        .collect();
    let list = Primitive::from(VirtualListProps {
        key: "list".into(),
        label: line("Rows"),
        row_height: 23.7,
        section_height: None,
        total,
        offset: total - 3,
        rows,
        sections: Vec::new(),
        placeholder: keyed("placeholder", width(10.0), Overflow::default(), Vec::new()),
        scroll_x: false,
        reading: false,
        active: false,
    });
    let pane = Sizing {
        size: Dimensions {
            width: Size::Points(200.0),
            height: Size::Points(100.0),
        },
        ..Sizing::default()
    };
    let host = Rc::new(TestHost::default());
    host.select_by_key(total - 1);
    let started = std::time::Instant::now();
    let (_, cx) = draw_reporting(
        cx,
        host,
        keyed("pane", pane, Overflow::default(), vec![list]),
    );
    for _ in 0..10 {
        cx.update(|window, _| window.refresh());
        settle(cx);
    }
    let elapsed = started.elapsed();
    let bottom = below_the_pane_top(cx, "row-707898") + 23.7;
    assert!(
        (bottom - 100.0).abs() <= 2.0,
        "the last row ends {bottom} points below the pane's top"
    );
    assert!(
        elapsed < std::time::Duration::from_secs(2),
        "eleven frames took {elapsed:?}"
    );
}

#[path = "state_key_tests.rs"]
mod state_key;

#[path = "sizing_tests.rs"]
mod sizing;

#[path = "colour_tests.rs"]
mod colour;

#[path = "corner_tests.rs"]
mod corners;

#[path = "facts_tests.rs"]
mod facts_rows;

#[path = "one_line_tests.rs"]
mod one_line;
