// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{AppContext, TestAppContext, VisualTestContext, px};
use torchsnap_ui_kit::primitives::{Layout, Sizing};
use torchsnap_ui_kit::text::Line;
use torchsnap_ui_kit::tokens::{Axis, Color, Overflow, OverflowMode, Step, TextSize};
use torchsnap_ui_kit::{Actions, Dimensions, Primitive, Size};

use super::animate::SLIDE_LEAD;
use super::look::{in_state, look_in};
use super::text::highlight_ranges;
use super::time::LiveTime;
use super::*;
use crate::controls::testing::{click_selector, paints_background};
use crate::test_support::probe;
use crate::theme::{Colors, Metrics, Theme};
use torchsnap_ui_kit::tokens::{Look, Scale, States, Style};

fn line(text: &str) -> Line {
    Line::new(text).expect("a test's line fits")
}

/// A host that records the commands it runs, with the path and slot they
/// came from, and reports `selected` for the keys it is given and
/// `selected_row` for every list or grid.
#[derive(Default)]
struct TestHost {
    ran: RefCell<Vec<String>>,
    ran_at: RefCell<Vec<(String, torchsnap_ui_kit::Slot)>>,
    selected: Vec<String>,
    selected_row: std::cell::Cell<Option<u32>>,
    /// Seconds the clock stands past its start.
    later: std::cell::Cell<i64>,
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
            ..ActionableState::default()
        }
    }

    fn selected_index(&self, _: &str) -> Option<u32> {
        self.selected_row.get()
    }

    fn image(&self, _: &ImageSource) -> Option<Arc<RenderImage>> {
        None
    }

    fn icon_image(&self, _: &Icon) -> Option<Arc<RenderImage>> {
        None
    }

    fn open_link(&self, _: &str, _: usize, _: &str, _: &mut Window, _: &mut App) {}

    fn now(&self) -> Now {
        Now {
            unix_seconds: 1_764_201_600 + self.later.get(),
            utc_offset_seconds: 0,
        }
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
        TreeElement::new("test", Rc::new(tree.clone()), owner).into_any_element()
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
        TreeElement::new("test", Rc::new(self.tree.borrow().clone()), owner)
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
    assert_eq!(f32::from(vertical.size.height), 25.0);
    assert_eq!(f32::from(horizontal.size.width), 25.0);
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
        fn run(
            &self,
            _: &str,
            _: torchsnap_ui_kit::Slot,
            _: &torchsnap_ui_kit::Action<String>,
            _: &mut Window,
            _: &mut App,
        ) {
        }
        fn dismiss(&self, _: &str, _: &String, _: &mut Window, _: &mut App) {}
        fn actionable_state(&self, path: &str) -> ActionableState {
            ActionableState {
                selected: path == "test/root/second/entry",
                ..ActionableState::default()
            }
        }
        fn selected_index(&self, _: &str) -> Option<u32> {
            None
        }
        fn image(&self, _: &ImageSource) -> Option<Arc<RenderImage>> {
            None
        }
        fn icon_image(&self, _: &Icon) -> Option<Arc<RenderImage>> {
            None
        }
        fn open_link(&self, _: &str, _: usize, _: &str, _: &mut Window, _: &mut App) {}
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
        TreeElement::new("test", Rc::new(tree.clone()), owner).into_any_element()
    });
    let selection = Colors::light().selection;
    let painted = cx.update(|window, _| {
        window
            .painted_quads()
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
        group: None,
        state: ActionableState {
            selected,
            focused,
            disabled,
        },
        spin: None,
        selected_item: false,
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
        assert_eq!(
            style::text_step(size).of(&metrics).size,
            px(points),
            "{size:?}"
        );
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
        assert_eq!(
            style::colour(Color::TextSecondary, &theme),
            palette.text_secondary
        );
        assert_eq!(
            style::colour(Color::Divider, &theme),
            palette.border_divider
        );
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
        .advance_clock(crate::loading::LOADING_AFTER + std::time::Duration::from_millis(50));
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
                border: torchsnap_ui_kit::Edges {
                    left: Some(torchsnap_ui_kit::tokens::Color::Clear),
                    ..torchsnap_ui_kit::Edges::default()
                },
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
        total: Some(1_000),
        offset: 0,
        rows,
        sections: Vec::new(),
        placeholder,
        scroll_x: false,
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
            radius: Some(Radius::Md),
            ..Style::default()
        },
        selected: Some(Style {
            fill: Some(Color::Selection),
            border: torchsnap_ui_kit::Edges {
                left: Some(Color::Accent(Step::of(9))),
                ..torchsnap_ui_kit::Edges::default()
            },
            ..Style::default()
        }),
        disabled: Some(Style {
            fill: Some(Color::SurfaceSubtle),
            ..Style::default()
        }),
        ..Look::default()
    };
    let selected = ActionableState {
        selected: true,
        ..ActionableState::default()
    };
    let style = look_in(&look, selected);
    assert_eq!(style.fill, Some(Color::Selection));
    assert_eq!(style.radius, Some(Radius::Md), "the base's radius stays");
    assert_eq!(style.border.left, Some(Color::Accent(Step::of(9))));
    let both = ActionableState {
        disabled: true,
        ..selected
    };
    let style = look_in(&look, both);
    assert_eq!(style.fill, Some(Color::SurfaceSubtle), "disabled wins");
    assert_eq!(
        style.border.left,
        Some(Color::Accent(Step::of(9))),
        "and keeps the selected edge"
    );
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
        TreeElement::new("test", Rc::new(tree.clone()), owner)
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
        TreeElement::new("test", Rc::new(swapped.borrow().clone()), owner)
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

    host.selected_row.set(Some(10));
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
        total: None,
        offset: 0,
        rows: (0..3).map(row).collect(),
        sections: Vec::new(),
        placeholder: keyed("placeholder", width(10.0), Overflow::default(), Vec::new()),
        scroll_x: false,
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
        let painted = window
            .painted_quads()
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
    cx.update(|cx| cx.bind_keys(crate::overlay::modal::bindings()));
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
        total: None,
        offset: 0,
        rows,
        sections: Vec::new(),
        placeholder: keyed("placeholder", width(10.0), Overflow::default(), Vec::new()),
        scroll_x,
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
    // The content widens only after a frame drew the widest row, so the
    // bar shows a frame later than a div's does.
    settle(cx);
    settle(cx);
    assert!(
        cx.debug_bounds(crate::scroll::scrollbar::THUMB_SELECTOR_HORIZONTAL)
            .is_some(),
        "500 point rows in a 200 point pane need a horizontal thumb"
    );
}
