// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Columns for the rows of a [`VirtualList`](super::VirtualList): their
//! widths, a header that names them and lets the user drag a column's edge.
//!
//! A virtual list lays out each row on its own, so rows cannot share a flex
//! width. The owner of the list measures what each column needs with
//! [`widest`], hands the widths to a [`ColumnLayout`], and builds every row
//! cell through [`ColumnLayout::cell`], so a width that changes changes all
//! rows at once. The owner calls
//! [`VirtualList::rows_changed`](super::VirtualList::rows_changed) when
//! [`ColumnLayout::revision`] moves, because the width of the column that
//! takes the rest changes with the others.
//!
//! The drag handle follows the pattern of `gpui-component` 0.8.1
//! (`table/state.rs`, Apache-2.0, see `THIRD-PARTY-NOTICES`): a handle that
//! starts a GPUI drag with an empty drag view, a drag-move listener that
//! reads the pointer, and a double click that fits the column.

use gpui::{
    App, AppContext as _, Div, ElementId, Empty, Entity, EntityId, Font, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Pixels, Render, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Text, TextRun, Window, div, px,
};

use crate::a11y::{Accessible, Role};
use crate::a11y_text;
use crate::theme;

// =========================================================
// Widths
// =========================================================

/// How a column gets its width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resize {
    /// The width of the content. The user cannot change it.
    Fixed,
    /// The width of the content until the user drags the column's right
    /// edge.
    Drag,
    /// Whatever is left of the row. At most one column per layout, with no
    /// width of its own and no handle.
    Fill,
}

/// One column: the id the owner names it by, the title its header shows
/// and how it gets its width.
#[derive(Debug, Clone)]
pub struct ColumnSpec {
    pub id: &'static str,
    pub title: SharedString,
    pub resize: Resize,
}

impl ColumnSpec {
    pub fn new(id: &'static str, title: impl Into<SharedString>, resize: Resize) -> Self {
        Self {
            id,
            title: title.into(),
            resize,
        }
    }
}

struct Column {
    spec: ColumnSpec,
    /// The width the content needs, set by the owner.
    fit: Pixels,
    min: Pixels,
    max: Pixels,
    /// The width the user dragged the column to.
    dragged: Option<Pixels>,
}

impl Column {
    /// The dragged width, else the content's, kept inside the limits. A
    /// minimum above the maximum wins, so the limits cannot panic.
    fn width(&self) -> Pixels {
        self.dragged.unwrap_or(self.fit).min(self.max).max(self.min)
    }
}

/// A drag in progress: where the pointer went down and how wide the column
/// was then, so a move needs no cell bounds.
#[derive(Clone, Copy)]
struct Drag {
    id: &'static str,
    start_x: Pixels,
    start_width: Pixels,
}

/// The widths of the columns of one list. The owner keeps it in an
/// `Entity`, sets the content widths and limits on every render and reads
/// the widths when it builds a row.
pub struct ColumnLayout {
    columns: Vec<Column>,
    drag: Option<Drag>,
    /// The widths as of the last change, to tell whether a call changed
    /// any.
    settled: Vec<Pixels>,
    revision: u64,
}

impl ColumnLayout {
    /// Columns in the order of `specs`. At most one is [`Resize::Fill`].
    pub fn new(specs: impl IntoIterator<Item = ColumnSpec>) -> Self {
        let columns: Vec<Column> = specs
            .into_iter()
            .map(|spec| Column {
                spec,
                fit: px(0.),
                min: px(0.),
                max: Pixels::MAX,
                dragged: None,
            })
            .collect();
        assert!(
            columns
                .iter()
                .filter(|column| column.spec.resize == Resize::Fill)
                .count()
                <= 1,
            "a layout has at most one column that fills the row"
        );
        let mut layout = Self {
            columns,
            drag: None,
            settled: Vec::new(),
            revision: 0,
        };
        layout.settled = layout.widths();
        layout
    }

    fn column_mut(&mut self, id: &str) -> &mut Column {
        self.columns
            .iter_mut()
            .find(|column| column.spec.id == id)
            .unwrap_or_else(|| panic!("the layout has no column {id:?}"))
    }

    fn widths(&self) -> Vec<Pixels> {
        self.columns.iter().map(Column::width).collect()
    }

    /// Bumps the revision when a width differs from the last call's.
    fn settle(&mut self) {
        let widths = self.widths();
        if widths != self.settled {
            self.settled = widths;
            self.revision += 1;
        }
    }

    /// Sets the content width of the columns named. A column that fills
    /// the row has none.
    pub fn set_fits(&mut self, fits: &[(&str, Pixels)]) {
        for (id, fit) in fits {
            let column = self.column_mut(id);
            assert!(
                column.spec.resize != Resize::Fill,
                "the column {id:?} fills the row and has no content width"
            );
            column.fit = *fit;
        }
        self.settle();
    }

    /// Sets the smallest and the largest width of a column, for a dragged
    /// width as much as a content width.
    pub fn set_limits(&mut self, id: &str, min: Pixels, max: Pixels) {
        let column = self.column_mut(id);
        column.min = min;
        column.max = max;
        self.settle();
    }

    /// The width of a column, `None` for the one that fills the row.
    pub fn width(&self, id: &str) -> Option<Pixels> {
        self.columns
            .iter()
            .find(|column| column.spec.id == id)
            .filter(|column| column.spec.resize != Resize::Fill)
            .map(Column::width)
    }

    /// Whether the user dragged the column away from its content width.
    pub fn is_dragged(&self, id: &str) -> bool {
        self.columns
            .iter()
            .any(|column| column.spec.id == id && column.dragged.is_some())
    }

    /// Moves whenever the width of any column changes: through the content,
    /// the limits or the user. A call that leaves every width as it was
    /// leaves the revision alone, so the owner can set fits and limits on
    /// every render.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The columns in order, with the width of each.
    pub fn columns(&self) -> impl Iterator<Item = (&ColumnSpec, Option<Pixels>)> {
        self.columns.iter().map(|column| {
            let width = (column.spec.resize != Resize::Fill).then(|| column.width());
            (&column.spec, width)
        })
    }

    /// A cell of the column `id`: the width of the column and no shrinking.
    /// Rows put each cell's content into it. The column that fills the row
    /// takes a `flex_1` element of the row's own.
    pub fn cell(&self, id: &str) -> Div {
        let width = self
            .width(id)
            .unwrap_or_else(|| panic!("the column {id:?} has no width of its own"));
        div().flex_none().w(width)
    }

    // ---- dragging ----

    /// The pointer went down on the handle of column `id` at `pointer_x`.
    /// Only a column that can be dragged starts a drag.
    pub fn begin_drag(&mut self, id: &'static str, pointer_x: Pixels) {
        let column = self.column_mut(id);
        if column.spec.resize != Resize::Drag {
            return;
        }
        let start_width = column.width();
        self.drag = Some(Drag {
            id,
            start_x: pointer_x,
            start_width,
        });
    }

    /// The pointer moved to `pointer_x` with the button down. The column
    /// follows by the distance moved since the pointer went down, in whole
    /// device pixels at `scale_factor`, so a trackpad's fractions do not
    /// change a width. Without a drag, nothing happens: a drag that GPUI
    /// starts after a double click finds none.
    pub fn drag_to(&mut self, pointer_x: Pixels, scale_factor: f32) {
        let Some(Drag {
            id,
            start_x,
            start_width,
        }) = self.drag
        else {
            return;
        };
        let wanted = start_width + (pointer_x - start_x);
        let snapped = px((f32::from(wanted) * scale_factor).round() / scale_factor);
        self.column_mut(id).dragged = Some(snapped);
        self.settle();
    }

    /// Returns the column to the width of its content and ends a drag in
    /// progress, so that the pointer's next moves do not undo it.
    pub fn fit(&mut self, id: &str) {
        self.column_mut(id).dragged = None;
        self.drag = None;
        self.settle();
    }
}

// =========================================================
// Measuring
// =========================================================

/// The width of `width` rounded up to whole device pixels. GPUI rounds the
/// width it is given to the nearest device pixel but rounds text up, so a
/// cell sized from a raw measurement can be a device pixel narrower than its
/// text and cut it off.
pub fn ceil_to_device(width: Pixels, scale_factor: f32) -> Pixels {
    let mut device_pixels = (f32::from(width) * scale_factor).ceil();
    // Dividing back can land one ulp below the width at a fractional scale,
    // and the text is cut for that ulp too.
    if px(device_pixels / scale_factor) < width {
        device_pixels += 1.0;
    }
    px(device_pixels / scale_factor)
}

/// The width of the widest of `texts` in `font` at `size`, ready to size a
/// cell with: rounded up to whole device pixels. Nothing to measure gives
/// zero.
pub fn widest(window: &Window, font: &Font, size: Pixels, texts: &[SharedString]) -> Pixels {
    let text_system = window.text_system();
    let widest = texts
        .iter()
        .map(|text| {
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color: gpui::Hsla::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            text_system.layout_line(text, size, &[run], None).width
        })
        .fold(px(0.), Pixels::max);
    ceil_to_device(widest, window.scale_factor())
}

// =========================================================
// The header
// =========================================================

/// Where the cells of a row start and how far apart they are. The header
/// and the rows take the same value, so their cells line up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnInsets {
    /// Everything left of the first cell: a stripe, the padding.
    pub leading: Pixels,
    /// The space between two cells.
    pub gap: Pixels,
}

/// The width of the area on a column's right edge that starts a drag.
const HANDLE_WIDTH: f32 = 8.0;

/// What a drag of a handle carries: the layout it belongs to, so two
/// headers in one window do not move each other's columns (GPUI calls every
/// drag-move listener for every drag of its type).
#[derive(Clone)]
struct ColumnDrag {
    layout: EntityId,
}

impl Render for ColumnDrag {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The row of titles over a list's columns, with a handle on the right
/// edge of each [`Resize::Drag`] column. Dragging the handle changes the
/// column's width, a double click fits it to its content.
///
/// The handles take no focus, and pressing one leaves the focus where it
/// was. They are hidden from assistive technology: the pointer action has a
/// keyboard counterpart in [`ColumnLayout::fit`], which the owner binds to a
/// key. The header is one group named "Column headers", and each title in
/// it is a text node keyed by the header and the column.
#[derive(IntoElement)]
pub struct ColumnHeader {
    layout: Entity<ColumnLayout>,
    insets: ColumnInsets,
}

impl ColumnHeader {
    pub fn new(layout: Entity<ColumnLayout>, insets: ColumnInsets) -> Self {
        Self { layout, insets }
    }
}

/// The title of the column `column` in the header of `layout`. Headers of
/// several lists in one window have columns of the same name, so the
/// layout's entity makes the id unique.
fn title_text(layout: EntityId, column: &'static str, title: SharedString) -> Text {
    a11y_text::text(
        &ElementId::from(("column-header", layout.as_u64())),
        column,
        title,
    )
}

impl RenderOnce for ColumnHeader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let layout_id = self.layout.entity_id();
        let insets = self.insets;

        let cells: Vec<_> = self
            .layout
            .read(cx)
            .columns()
            .map(|(spec, width)| (spec.id, spec.title.clone(), spec.resize, width))
            .collect();

        let mut row = Accessible::labelled(Role::Group, "Column headers")
            .apply(div().id(("column-header", layout_id.as_u64())))
            .debug_selector(|| "column-header".into())
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .gap(insets.gap)
            .pl(insets.leading)
            .text_color(palette.text_tertiary);

        for (id, title, resize, width) in cells {
            let mut cell = div().flex().items_center().relative();
            cell = match width {
                Some(width) => cell.flex_none().w(width),
                None => cell.flex_1().min_w_0(),
            };
            let label = div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(title_text(layout_id, id, title));
            cell = cell.child(label);
            if resize == Resize::Drag {
                cell = cell.child(self.handle(id, insets.gap, &palette));
            }
            row = row.child(cell);
        }

        let layout = self.layout.clone();
        row.on_drag_move::<ColumnDrag>(move |event, window, cx| {
            let drag = event.drag(cx);
            if drag.layout != layout_id {
                return;
            }
            let x = event.event.position.x;
            let scale = window.scale_factor();
            layout.update(cx, |layout, cx| {
                let revision = layout.revision();
                layout.drag_to(x, scale);
                if layout.revision() != revision {
                    cx.notify();
                }
            });
        })
    }
}

impl ColumnHeader {
    /// The handle on the right edge of column `id`, straddling the gap to
    /// the next column.
    fn handle(&self, id: &'static str, gap: Pixels, palette: &theme::Palette) -> impl IntoElement {
        let layout = self.layout.clone();
        let layout_id = layout.entity_id();
        let hairline = palette.border;
        let hairline_hover = palette.text_muted;
        Accessible::new(Role::Group)
            .hidden()
            .apply(div().id(ElementId::Name(
                format!("column-handle-{id}-{}", layout_id.as_u64()).into(),
            )))
            .debug_selector(move || format!("column-handle-{id}"))
            .absolute()
            .top_0()
            .bottom_0()
            .right(-(gap / 2.0 + px(HANDLE_WIDTH / 2.0)))
            .w(px(HANDLE_WIDTH))
            .flex()
            .justify_center()
            .cursor_col_resize()
            .child(
                div()
                    .w(px(1.))
                    .h_full()
                    .bg(hairline)
                    .hover(move |style| style.bg(hairline_hover)),
            )
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                // A press on a focusable ancestor would move the focus to
                // it. Resizing a column must leave the focus on the list
                // the keys act on.
                window.prevent_default();
                layout.update(cx, |layout, cx| {
                    match event.click_count {
                        1 => layout.begin_drag(id, event.position.x),
                        2 => {
                            let revision = layout.revision();
                            layout.fit(id);
                            if layout.revision() != revision {
                                cx.notify();
                            }
                        }
                        _ => {}
                    };
                });
            })
            .on_drag(ColumnDrag { layout: layout_id }, |drag, _, _, cx| {
                cx.new(|_| drag.clone())
            })
    }
}

#[cfg(test)]
mod tests {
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
        let mut layout = ColumnLayout::new(specs());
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

    fn width(
        layout: &Entity<ColumnLayout>,
        cx: &mut VisualTestContext,
        id: &str,
    ) -> Option<Pixels> {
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
}
