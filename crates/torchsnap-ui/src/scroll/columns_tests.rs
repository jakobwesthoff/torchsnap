// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{Bounds, Modifiers, MouseDownEvent, TestAppContext, VisualTestContext, point};

use super::*;

fn specs() -> Vec<ColumnSpec> {
    vec![
        ColumnSpec::new("time", "Time", Resize::Fixed),
        ColumnSpec::new("source", "Source", Resize::Drag),
        ColumnSpec::new("message", "Message", Resize::Fill),
    ]
}

fn layout() -> ColumnLayout {
    layout_with_lead(px(0.))
}

/// The layout with `lead` in front of the source cells, as the console's
/// dot takes it.
fn layout_with_lead(lead: Pixels) -> ColumnLayout {
    let mut specs = specs();
    specs[1] = specs[1].clone().lead(lead);
    let mut layout = ColumnLayout::new(specs);
    layout.set_fits(&[("time", px(80.)), ("source", px(60.))]);
    layout.set_limits("source", px(30.), px(200.));
    layout
}

// ---- widths ----

#[test]
fn a_column_takes_its_content_width_and_the_filling_one_has_none() {
    let layout = layout();
    assert_eq!(layout.width("time"), Some(px(80.)));
    assert_eq!(layout.width("source"), Some(px(60.)));
    assert_eq!(layout.width("message"), None);
}

#[test]
fn a_dragged_width_beats_the_content_width_until_fitted() {
    let mut layout = layout();
    layout.begin_drag("source", px(100.));
    layout.drag_to(px(130.), 1.0);
    assert_eq!(layout.width("source"), Some(px(90.)));
    assert!(layout.is_dragged("source"));

    layout.set_fits(&[("source", px(70.))]);
    assert_eq!(
        layout.width("source"),
        Some(px(90.)),
        "a new fit keeps the drag"
    );

    layout.fit("source");
    assert_eq!(layout.width("source"), Some(px(70.)));
    assert!(!layout.is_dragged("source"));
}

#[test]
fn a_width_stays_inside_the_limits_whether_it_comes_from_the_content_or_the_user() {
    let mut layout = layout();
    layout.set_fits(&[("source", px(500.))]);
    assert_eq!(
        layout.width("source"),
        Some(px(200.)),
        "a fit above the maximum"
    );

    layout.fit("source");
    layout.set_fits(&[("source", px(60.))]);
    layout.begin_drag("source", px(0.));
    layout.drag_to(px(400.), 1.0);
    assert_eq!(
        layout.width("source"),
        Some(px(200.)),
        "a drag above the maximum"
    );
    layout.drag_to(px(-400.), 1.0);
    assert_eq!(
        layout.width("source"),
        Some(px(30.)),
        "a drag below the minimum"
    );
}

#[test]
fn a_minimum_above_the_maximum_wins_and_does_not_panic() {
    let mut layout = layout();
    layout.set_limits("source", px(120.), px(50.));
    assert_eq!(layout.width("source"), Some(px(120.)));
}

#[test]
fn a_drag_moves_by_whole_device_pixels() {
    let mut layout = layout();
    layout.begin_drag("source", px(100.));
    layout.drag_to(px(110.3), 2.0);
    assert_eq!(
        layout.width("source"),
        Some(px(70.5)),
        "60 plus 10.3 at scale 2"
    );
}

#[test]
fn only_a_column_that_can_be_dragged_starts_a_drag() {
    let mut layout = layout();
    layout.begin_drag("time", px(10.));
    layout.drag_to(px(50.), 1.0);
    assert_eq!(layout.width("time"), Some(px(80.)));
    layout.begin_drag("message", px(10.));
    layout.drag_to(px(50.), 1.0);
    assert_eq!(layout.width("source"), Some(px(60.)));
}

#[test]
fn moving_without_a_drag_changes_nothing() {
    let mut layout = layout();
    let revision = layout.revision();
    layout.drag_to(px(300.), 1.0);
    assert_eq!(layout.width("source"), Some(px(60.)));
    assert_eq!(layout.revision(), revision);
}

#[test]
fn fitting_ends_the_drag_so_a_later_move_does_not_undo_it() {
    let mut layout = layout();
    layout.begin_drag("source", px(100.));
    layout.drag_to(px(130.), 1.0);
    layout.fit("source");
    layout.drag_to(px(160.), 1.0);
    assert_eq!(layout.width("source"), Some(px(60.)));
    assert!(!layout.is_dragged("source"));
}

#[test]
fn the_revision_moves_only_when_a_width_changes() {
    let mut layout = layout();
    let start = layout.revision();
    layout.set_fits(&[("time", px(80.)), ("source", px(60.))]);
    layout.set_limits("source", px(30.), px(200.));
    assert_eq!(layout.revision(), start, "the same values again");

    layout.set_fits(&[("time", px(81.))]);
    assert_eq!(layout.revision(), start + 1, "a new fit");
    layout.set_limits("source", px(30.), px(40.));
    assert_eq!(layout.revision(), start + 2, "a limit that clamps");
    layout.set_limits("source", px(30.), px(45.));
    assert_eq!(layout.revision(), start + 3);
    layout.set_limits("source", px(70.), px(200.));
    layout.set_limits("source", px(60.), px(200.));
    layout.set_fits(&[("source", px(59.))]);
    assert_eq!(
        layout.revision(),
        start + 5,
        "a limit change that moves no width is not one"
    );
}

#[test]
#[should_panic(expected = "at most one column")]
fn two_filling_columns_are_refused() {
    ColumnLayout::new([
        ColumnSpec::new("a", "A", Resize::Fill),
        ColumnSpec::new("b", "B", Resize::Fill),
    ]);
}

#[test]
#[should_panic(expected = "fills the row")]
fn the_filling_column_takes_no_content_width() {
    layout().set_fits(&[("message", px(10.))]);
}

// ---- the lead ----

#[test]
fn a_column_has_no_lead_unless_its_spec_sets_one() {
    let layout = layout();
    assert_eq!(layout.lead("source"), px(0.));
    assert_eq!(layout.width("source"), Some(px(60.)));
}

#[test]
fn the_lead_of_a_column_is_the_one_its_spec_set() {
    let layout = layout_with_lead(px(14.));
    assert_eq!(layout.lead("source"), px(14.));
    assert_eq!(layout.lead("time"), px(0.));
}

#[test]
#[should_panic(expected = "no column")]
fn the_lead_of_a_column_the_layout_lacks_is_refused() {
    layout().lead("nope");
}

#[test]
fn the_content_width_comes_on_top_of_the_lead() {
    let layout = layout_with_lead(px(14.));
    assert_eq!(layout.width("source"), Some(px(74.)));
}

#[test]
fn a_dragged_width_is_the_whole_cell_and_gets_no_lead_on_top() {
    let mut layout = layout_with_lead(px(14.));
    layout.begin_drag("source", px(100.));
    layout.drag_to(px(130.), 1.0);
    assert_eq!(
        layout.width("source"),
        Some(px(104.)),
        "the drag starts at the whole cell, 74, and the lead is not added again"
    );
}

#[test]
fn the_limits_clamp_the_whole_width_with_the_lead() {
    let mut layout = layout_with_lead(px(14.));
    layout.set_fits(&[("source", px(190.))]);
    assert_eq!(
        layout.width("source"),
        Some(px(200.)),
        "204 held to the maximum"
    );
    layout.set_fits(&[("source", px(10.))]);
    assert_eq!(
        layout.width("source"),
        Some(px(30.)),
        "24 raised to the minimum"
    );
}

// ---- measuring ----

#[test]
fn a_width_is_rounded_up_to_whole_device_pixels() {
    assert_eq!(ceil_to_device(px(86.4), 2.0), px(86.5));
    assert_eq!(ceil_to_device(px(86.4), 1.0), px(87.));
    assert_eq!(ceil_to_device(px(86.5), 2.0), px(86.5));
    assert_eq!(ceil_to_device(px(0.), 2.0), px(0.));
    assert!(ceil_to_device(px(10.01), 3.0) >= px(10.01));
}

fn mono() -> Font {
    gpui::font(crate::assets::MONO_FONT_FAMILY)
}

fn measure(cx: &mut TestAppContext, scale: f32, size: f32, texts: &[&str]) -> Pixels {
    let (_, cx) = cx.add_window_view(|_, _| Empty2);
    cx.simulate_scale_factor_change(scale);
    let texts: Vec<SharedString> = texts
        .iter()
        .map(|t| SharedString::from(t.to_string()))
        .collect();
    cx.update(|window, _| widest(window, &mono(), px(size), &texts))
}

struct Empty2;
impl Render for Empty2 {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
    }
}

#[gpui::test]
fn the_widest_text_sets_the_width_and_nothing_measures_zero(cx: &mut TestAppContext) {
    let one = measure(cx, 2.0, 12., &["00:00:00.000"]);
    let wider = measure(cx, 2.0, 12., &["00:00", "00:00:00.000", "00"]);
    assert_eq!(one, wider);
    assert!(one > px(80.), "{one:?}");
    assert_eq!(measure(cx, 2.0, 12., &[]), px(0.));
}

#[gpui::test]
fn the_measured_width_is_never_narrower_than_the_text_at_any_scale(cx: &mut TestAppContext) {
    // The fake text system is 0.6 em per character: 12 px gives 7.2 px.
    let raw = px(7.2 * 12.0);
    for scale in [1.0, 1.5, 2.0] {
        let width = measure(cx, scale, 12., &["00:00:00.000"]);
        assert!(width >= raw, "{width:?} at scale {scale}");
        assert!(
            width - raw < px(1.0 / scale + 0.01),
            "{width:?} at scale {scale}"
        );
    }
}

#[gpui::test]
fn measuring_follows_the_font_size(cx: &mut TestAppContext) {
    let small = measure(cx, 2.0, 12., &["00:00:00.000"]);
    let large = measure(cx, 2.0, 18., &["00:00:00.000"]);
    assert_eq!(small, ceil_to_device(px(7.2 * 12.0), 2.0));
    assert_eq!(large, ceil_to_device(px(10.8 * 12.0), 2.0));
}

// ---- the header ----

const INSETS: ColumnInsets = ColumnInsets {
    leading: px(14.),
    gap: px(8.),
};

struct Root {
    layouts: Vec<Entity<ColumnLayout>>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div().w(px(600.)).children(
            self.layouts
                .iter()
                .map(|layout| ColumnHeader::new(layout.clone(), INSETS)),
        )
    }
}

fn mount(
    cx: &mut TestAppContext,
    count: usize,
) -> (Vec<Entity<ColumnLayout>>, &mut VisualTestContext) {
    let layouts: Vec<_> = (0..count).map(|_| cx.new(|_| layout())).collect();
    let shared = layouts.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Root { layouts: shared });
    cx.run_until_parked();
    (layouts, cx)
}

fn width(layout: &Entity<ColumnLayout>, cx: &mut VisualTestContext, id: &str) -> Option<Pixels> {
    cx.update(|_, cx| layout.read(cx).width(id))
}

fn handle(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds("column-handle-source")
        .expect("the source handle")
}

fn mouse_down(cx: &mut VisualTestContext, at: gpui::Point<Pixels>, clicks: usize) {
    cx.simulate_event(MouseDownEvent {
        position: at,
        modifiers: Modifiers::default(),
        button: MouseButton::Left,
        click_count: clicks,
        first_mouse: false,
    });
}

#[test]
fn a_column_title_is_a_label_node_keyed_by_header_and_column() {
    use gpui::{Element, accesskit::Node};

    let layout = EntityId::from(7_u64);
    let title = title_text(layout, "source", "Source".into());
    assert_eq!(Element::a11y_role(&title), Some(Role::Label));
    let mut node = Node::new(Role::Label);
    Element::write_a11y_info(&title, &mut node);
    assert_eq!(node.value(), Some("Source"));
    assert_eq!(
        title.id(),
        Some(&ElementId::from((
            ElementId::from(("column-header", layout.as_u64())),
            "source"
        )))
    );
}

#[test]
fn titles_of_different_columns_and_different_headers_have_different_ids() {
    let ids = [
        title_text(EntityId::from(1_u64), "time", "Time".into()),
        title_text(EntityId::from(1_u64), "source", "Source".into()),
        title_text(EntityId::from(2_u64), "time", "Time".into()),
    ]
    .map(|title| title.id().cloned());
    assert_ne!(ids[0], ids[1]);
    assert_ne!(ids[0], ids[2]);
    assert_ne!(ids[1], ids[2]);
}

#[gpui::test]
fn the_titles_sit_after_the_leading_inset_in_the_widths_and_gaps(cx: &mut TestAppContext) {
    let (_, cx) = mount(cx, 1);
    let header = cx.debug_bounds("column-header").expect("the header");
    // time: 14 + 80 + 8 gap, source 60, then 8 gap and the filling title.
    let handle = handle(cx);
    let source_right = f32::from(header.left()) + 14. + 80. + 8. + 60.;
    let centre = f32::from(handle.center().x);
    assert!(
        (centre - (source_right + 4.)).abs() < 0.6,
        "the handle straddles the gap after the source column: {centre} against {}",
        source_right + 4.
    );
}

#[gpui::test]
fn a_title_starts_after_the_lead_of_its_column_and_not_before(cx: &mut TestAppContext) {
    struct Leading(Entity<ColumnLayout>);
    impl Render for Leading {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div()
                .w(px(600.))
                .child(ColumnHeader::new(self.0.clone(), INSETS))
        }
    }
    let layout = cx.new(|_| layout_with_lead(px(14.)));
    let (_, cx) = cx.add_window_view(|_, _| Leading(layout));
    cx.run_until_parked();
    let header = cx.debug_bounds("column-header").expect("the header");
    let time = cx
        .debug_bounds("column-title-time")
        .expect("the time title");
    let source = cx
        .debug_bounds("column-title-source")
        .expect("the source title");
    assert_eq!(
        time.left(),
        header.left() + INSETS.leading,
        "no lead, no shift"
    );
    // 14 inset, the time column's 80, a gap of 8, then the source's lead.
    let cell_left = header.left() + px(14. + 80. + 8.);
    assert_eq!(source.left(), cell_left + px(14.));
}

#[gpui::test]
fn the_handle_of_a_column_with_a_lead_stays_on_the_edge_of_the_whole_cell(cx: &mut TestAppContext) {
    struct Leading(Entity<ColumnLayout>);
    impl Render for Leading {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div()
                .w(px(600.))
                .child(ColumnHeader::new(self.0.clone(), INSETS))
        }
    }
    let layout = cx.new(|_| layout_with_lead(px(14.)));
    let (_, cx) = cx.add_window_view(|_, _| Leading(layout));
    cx.run_until_parked();
    let header = cx.debug_bounds("column-header").expect("the header");
    let right = f32::from(header.left()) + 14. + 80. + 8. + 74.;
    let centre = f32::from(handle(cx).center().x);
    assert!(
        (centre - (right + 4.)).abs() < 0.6,
        "{centre} against {}",
        right + 4.
    );
}

#[gpui::test]
fn a_cell_takes_the_width_of_its_column_and_does_not_shrink(cx: &mut TestAppContext) {
    struct Cells(ColumnLayout);
    impl Render for Cells {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div().w(px(100.)).flex().child(
                self.0
                    .cell("time")
                    .debug_selector(|| "cell".into())
                    .child("a long cell that wants more than its column"),
            )
        }
    }
    let (_, cx) = cx.add_window_view(|_, _| Cells(layout()));
    let cell = cx.debug_bounds("cell").expect("laid out");
    assert_eq!(
        cell.size.width,
        px(80.),
        "the column's width, in a row of 100"
    );
}

#[gpui::test]
fn only_a_draggable_column_has_a_handle(cx: &mut TestAppContext) {
    let (_, cx) = mount(cx, 1);
    assert!(cx.debug_bounds("column-handle-source").is_some());
    assert!(cx.debug_bounds("column-handle-time").is_none());
    assert!(cx.debug_bounds("column-handle-message").is_none());
}

#[gpui::test]
fn dragging_the_handle_changes_the_width(cx: &mut TestAppContext) {
    let (layouts, cx) = mount(cx, 1);
    let start = handle(cx).center();
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        point(start.x + px(25.), start.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_move(
        point(start.x + px(30.), start.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(
        point(start.x + px(30.), start.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    assert_eq!(width(&layouts[0], cx, "source"), Some(px(90.)));
}

#[gpui::test]
fn a_double_click_fits_the_column_and_the_hand_shaking_after_it_changes_nothing(
    cx: &mut TestAppContext,
) {
    let (layouts, cx) = mount(cx, 1);
    let start = handle(cx).center();
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        point(start.x + px(25.), start.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_move(
        point(start.x + px(30.), start.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(
        point(start.x + px(30.), start.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    assert_eq!(width(&layouts[0], cx, "source"), Some(px(90.)));

    let at = handle(cx).center();
    mouse_down(cx, at, 1);
    mouse_down(cx, at, 2);
    cx.simulate_mouse_move(
        point(at.x + px(6.), at.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_move(
        point(at.x + px(10.), at.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    assert_eq!(width(&layouts[0], cx, "source"), Some(px(60.)));
    assert!(!cx.update(|_, cx| layouts[0].read(cx).is_dragged("source")));
}

#[gpui::test]
fn pressing_a_handle_leaves_the_focus_where_it_was(cx: &mut TestAppContext) {
    // The window root takes focus on a press anywhere inside it, as the
    // console's does, while the focus sits on a list below the header.
    struct Focused {
        layout: Entity<ColumnLayout>,
        root: gpui::FocusHandle,
        list: gpui::FocusHandle,
    }
    impl Render for Focused {
        fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
            div()
                .id("root")
                .w(px(600.))
                .track_focus(&self.root)
                .child(ColumnHeader::new(self.layout.clone(), INSETS))
                .child(
                    div()
                        .id("list")
                        .h(px(40.))
                        .track_focus(&self.list)
                        .child("rows"),
                )
        }
    }
    let layout = cx.new(|_| layout());
    let (owner, cx) = cx.add_window_view(|_, cx| Focused {
        layout: layout.clone(),
        root: cx.focus_handle(),
        list: cx.focus_handle(),
    });
    cx.run_until_parked();
    let list = owner.read_with(cx, |owner, _| owner.list.clone());
    cx.update(|window, cx| window.focus(&list, cx));

    let at = handle(cx).center();
    // GPUI hit-tests a press against the hover state of the last move.
    cx.simulate_mouse_move(at, None, Modifiers::default());
    for clicks in [1, 2] {
        mouse_down(cx, at, clicks);
        assert!(
            cx.update(|window, _| list.is_focused(window)),
            "the focus left the list after press {clicks}"
        );
    }
}

#[gpui::test]
fn a_drag_moves_only_the_layout_of_its_own_header(cx: &mut TestAppContext) {
    let (layouts, cx) = mount(cx, 2);
    let revisions: Vec<u64> = layouts
        .iter()
        .map(|layout| cx.update(|_, cx| layout.read(cx).revision()))
        .collect();
    let start = cx
        .debug_bounds("column-handle-source")
        .expect("a handle")
        .center();
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        point(start.x + px(25.), start.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_move(
        point(start.x + px(30.), start.y),
        MouseButton::Left,
        Modifiers::default(),
    );
    let dragged: Vec<bool> = layouts
        .iter()
        .map(|layout| cx.update(|_, cx| layout.read(cx).is_dragged("source")))
        .collect();
    assert_eq!(dragged.iter().filter(|dragged| **dragged).count(), 1);
    let other = dragged
        .iter()
        .position(|dragged| !dragged)
        .expect("one stays");
    assert_eq!(
        cx.update(|_, cx| layouts[other].read(cx).revision()),
        revisions[other],
        "the other layout was not touched"
    );
}
