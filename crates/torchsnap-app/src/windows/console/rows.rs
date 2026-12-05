// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One row of the console list: a record or the marker for records that
//! were dropped. Rows are flat. Everything a record says is on screen,
//! so a row never expands.

use chrono::{DateTime, FixedOffset, Local};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, ElementId, Entity, Font, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledText, TextRun, div, px,
};
use torchsnap_core::console::{Level, Origin, Record, Row, Source, Value, View, format_duration};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::assets::HeroIconAssets;
use torchsnap_ui::controls::{Button, ButtonVariant, CopyButton};
use torchsnap_ui::focus_ring::RingGroup;
use torchsnap_ui::icon::{Icon, IconTone};
use torchsnap_ui::prelude::*;
use torchsnap_ui::scroll::{ColumnInsets, ColumnLayout};
use torchsnap_ui::theme::{self, Palette};

use crate::tokens::AppColors;

use super::model::ConsoleModel;

/// The row at `index` of the visible list.
pub(super) fn row(
    model: &Entity<ConsoleModel>,
    columns: &Entity<ColumnLayout>,
    zone: ClockZone,
    index: usize,
    ring_group: &RingGroup,
    cx: &mut App,
) -> AnyElement {
    let (row, previous, hovered, selected) = {
        let model = model.read(cx);
        (
            model.row(index).cloned(),
            model.previous_record(index).cloned(),
            model.hovered(),
            model.selected(),
        )
    };
    match row {
        Some(Row::Record(record)) => {
            let hovered = hovered == Some(record.seq);
            let selected = selected == Some(record.seq);
            let element = record_row(
                model,
                columns,
                zone,
                &record,
                RowState { hovered, selected },
                ring_group,
                cx,
            );
            // The divider is part of the record's list item, so the row
            // indices that selection and scrolling use stay those of the
            // records and gap markers.
            let day = zone.day(record.time);
            match previous {
                Some(previous) if zone.day(previous.time) != day => div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(day_divider(record.seq, &day, cx))
                    .child(element)
                    .into_any_element(),
                _ => element,
            }
        }
        Some(Row::Gap { missed }) => gap_row(index, missed, cx),
        None => div().into_any_element(),
    }
}

/// The text colour of a level, which also paints the row's left edge and
/// tints the level's filter pill.
pub(super) fn level_color(colors: &AppColors, level: Level) -> gpui::Hsla {
    match level {
        Level::Error => colors.log_error,
        Level::Warn => colors.log_warn,
        Level::Info => colors.log_info,
        Level::Debug => colors.log_debug,
        Level::Trace => colors.log_trace,
    }
}

/// The diameter of the dot before a source's name.
pub(super) const SOURCE_DOT: f32 = 8.0;
/// The space between that dot and the name.
pub(super) const SOURCE_DOT_GAP: f32 = 6.0;

/// The colour of the dot before a source's name. A gadget takes the colour
/// of its position among the gadgets seen. The host is not one of them and
/// gets a neutral dot, so that its name still lines up with the others.
pub(super) fn source_dot_color(
    palette: &Palette,
    colors: &AppColors,
    position: Option<usize>,
) -> gpui::Hsla {
    position.map_or(palette.text_muted, |position| colors.gadget_dot(position))
}

/// The fill of a row: the selection's while the keyboard has it selected,
/// so it reads as marked in either theme, the hover fill while the pointer
/// is over it, and none otherwise, which leaves the window's surface.
pub(super) fn row_background(
    palette: &Palette,
    selected: bool,
    hovered: bool,
) -> Option<gpui::Hsla> {
    if selected {
        Some(palette.selection)
    } else {
        hovered.then_some(palette.row_hover)
    }
}

/// The time zone the clock column shows. The machine's own, unless a window
/// is opened with a fixed offset, which tests and screenshots do so that the
/// same record reads the same everywhere.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ClockZone {
    #[default]
    Local,
    Fixed(FixedOffset),
}

impl gpui::Global for ClockZone {}

impl ClockZone {
    fn format_with(self, time: std::time::SystemTime, pattern: &str) -> String {
        match self {
            ClockZone::Local => DateTime::<Local>::from(time).format(pattern).to_string(),
            ClockZone::Fixed(offset) => DateTime::<chrono::Utc>::from(time)
                .with_timezone(&offset)
                .format(pattern)
                .to_string(),
        }
    }

    /// `HH:MM:SS.mmm` of `time` in this zone.
    fn format(self, time: std::time::SystemTime) -> String {
        self.format_with(time, "%H:%M:%S%.3f")
    }

    /// `YYYY-MM-DD` of `time` in this zone, the date form of a copied line.
    /// It names the divider and tells whether two records share a day.
    fn day(self, time: std::time::SystemTime) -> String {
        self.format_with(time, "%Y-%m-%d")
    }
}

/// What the divider says, and what its node is named. The text is a string
/// child that assistive technology does not see, so the node carries it as
/// its name.
fn day_label(day: &str) -> String {
    format!("Date changed: {day}")
}

/// The divider's node, named by the text it shows.
fn day_accessible(day: &str) -> Accessible {
    Accessible::labelled(Role::Group, day_label(day))
}

/// `HH:MM:SS.mmm` of the record in `zone`.
fn clock(record: &Record, zone: ClockZone) -> String {
    zone.format(record.time)
}

/// The fields of a record as `key=value`, in the order they were written.
fn fields_text(record: &Record) -> String {
    record
        .fields
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A duration's colour step: dim under 1 ms, then plain, amber from
/// 10 ms and red from 100 ms.
fn duration_color(
    palette: &Palette,
    colors: &AppColors,
    duration: std::time::Duration,
) -> gpui::Hsla {
    let millis = duration.as_secs_f64() * 1000.0;
    if millis >= 100.0 {
        colors.log_error
    } else if millis >= 10.0 {
        colors.log_warn
    } else if millis >= 1.0 {
        palette.text_secondary
    } else {
        palette.text_muted
    }
}

/// The width of the colour stripe at a row's left edge.
pub(super) const ROW_STRIPE: f32 = 2.0;
/// The padding between the stripe or the window edge and the cells.
const ROW_PAD: f32 = 12.0;
/// Where the cells of a row start and how far apart they are, which the
/// header above the list takes as well.
pub(super) const INSETS: ColumnInsets = ColumnInsets {
    leading: px(ROW_STRIPE + ROW_PAD),
    gap: px(8.0),
};

/// The height of one line of the row's text.
const LINE_HEIGHT: f32 = 16.0;

/// The size of the row's text in points. The column widths are measured at
/// this size, so it is the one value that has to match the row.
pub(super) const ROW_TEXT_SIZE: f32 = 12.0;

/// `INFO` as `Info`, so a reader says a word instead of spelling capitals.
fn level_word(level: Level) -> String {
    let label = level.label();
    let mut chars = label.chars();
    chars
        .next()
        .map(|first| {
            first
                .to_uppercase()
                .chain(chars.flat_map(char::to_lowercase))
                .collect()
        })
        .unwrap_or_default()
}

/// One record as a list option. The cells are drawn text no reader sees,
/// so the label spells out the whole line: level, time, source, message,
/// duration, fields, operation and the names of the details.
fn row_accessible(record: &Record, zone: ClockZone) -> Accessible {
    Accessible::labelled(Role::ListBoxOption, row_label(record, zone))
}

/// The text of [`row_accessible`].
pub(super) fn row_label(record: &Record, zone: ClockZone) -> String {
    let mut parts = vec![
        level_word(record.level),
        clock(record, zone),
        Source::of(record).label().to_owned(),
        record.message.clone(),
    ];
    parts.extend(record.duration.map(format_duration));
    let fields = fields_text(record);
    if !fields.is_empty() {
        parts.push(fields);
    }
    parts.extend(record.op.map(|op| format!("operation {op}")));
    if !record.details.is_empty() {
        let names: Vec<_> = record.details.iter().map(|d| d.name()).collect();
        parts.push(format!("includes {}", names.join(" and ")));
    }
    parts.join(", ")
}

/// The source cell filters the list to that source.
fn source_accessible(source: &Source) -> Accessible {
    Accessible::labelled(Role::Button, format!("Only show source {}", source.label()))
}

/// The operation cell filters the list to that operation.
fn operation_accessible(op: torchsnap_core::console::OpId) -> Accessible {
    Accessible::labelled(Role::Button, format!("Only show operation {op}"))
}

/// The sentence the marker for dropped records draws.
fn gap_text(missed: u64) -> String {
    let noun = if missed == 1 {
        "record was"
    } else {
        "records were"
    };
    format!("{missed} {noun} dropped before this point")
}

/// The text runs of a field text `key=value`. Key and sign are the dimmest
/// tone and the value one step above it, so a field reads as detail under
/// the message, which is in the primary tone.
///
/// The tones are runs of their own instead of highlights: a highlight
/// blends its colour over the element's, and the dark palette's text tones
/// are translucent white, which blends back to the primary tone.
fn field_runs(key_len: usize, text_len: usize, font: &Font, palette: &Palette) -> Vec<TextRun> {
    let run = |len, color| TextRun {
        len,
        font: font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let value_len = text_len - key_len - 1;
    [
        (key_len, palette.text_muted),
        (1, palette.text_muted),
        (value_len, palette.text_tertiary),
    ]
    .into_iter()
    .filter(|(len, _)| *len > 0)
    .map(|(len, color)| run(len, color))
    .collect()
}

/// One field as `key=value` in one text, so the value can break inside a
/// word at the item's width. The key, the sign and the value take a tone
/// each.
fn field_item(
    seq: u64,
    key: &str,
    value: &Value,
    font: &Font,
    palette: &Palette,
) -> impl IntoElement {
    let text = format!("{key}={value}");
    let runs = field_runs(key.len(), text.len(), font, palette);
    let selector = format!("console-field-{key}-{seq}");
    div()
        .debug_selector(move || selector.clone())
        .max_w_full()
        .child(StyledText::new(text).with_runs(runs))
}

/// The Heroicon of the chip that marks a record with details.
const DETAIL_ICON: &str = "document-text";
/// The side of that icon.
const DETAIL_ICON_SIZE: f32 = 12.0;

/// The chip of one detail: its icon and name in a border, after the
/// fields. It marks that a copy of the record holds more than the line the
/// row shows. It is no field, so it has no `=`; and it is not a control: the
/// copy button and `c` are the action. The row's label names the details,
/// so the chip itself is hidden from readers.
fn detail_chip(seq: u64, name: &str, palette: &Palette) -> impl IntoElement {
    let selector = format!("console-detail-{name}-{seq}");
    div()
        .debug_selector(move || selector.clone())
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.))
        .px(px(6.))
        .h(px(LINE_HEIGHT))
        .rounded(px(4.))
        .border_1()
        .border_color(palette.border)
        .text_color(palette.text_muted)
        .child(
            Icon::hero(&HeroIconAssets::new(), DETAIL_ICON)
                .size(DETAIL_ICON_SIZE)
                .tone(IconTone::Muted),
        )
        .child(SharedString::from(name.to_owned()))
}

/// The debug selector of a cell of record `seq`, which tests find it by.
fn cell_selector(name: &'static str, seq: u64) -> impl Fn() -> String + 'static {
    move || format!("{name}-{seq}")
}

fn gap_row(index: usize, missed: u64, cx: &App) -> AnyElement {
    let palette = theme::palette(cx);
    let theme = theme::Theme::of(cx);
    let text = SharedString::from(gap_text(missed));
    Accessible::labelled(Role::Group, text.clone())
        .apply(div().id(ElementId::NamedInteger("console-gap".into(), index as u64)))
        .debug_selector(|| "console-gap".into())
        .flex()
        .items_center()
        .justify_center()
        .h(px(28.))
        .mx(px(12.))
        .border_t_1()
        .border_b_1()
        .border_color(palette.border_divider)
        .font_family(theme.fonts.mono)
        .text_size(px(11.))
        .text_color(palette.text_tertiary)
        .child(text)
        .into_any_element()
}

/// The line between two records that lie on different days.
fn day_divider(seq: u64, day: &str, cx: &App) -> AnyElement {
    let palette = theme::palette(cx);
    let theme = theme::Theme::of(cx);
    let app_colors = AppColors::of(cx);
    let text = SharedString::from(day_label(day));
    day_accessible(day)
        .apply(div().id(ElementId::NamedInteger("console-day".into(), seq)))
        .debug_selector(cell_selector("console-day", seq))
        .flex()
        .items_center()
        .justify_center()
        .h(px(28.))
        .border_t_1()
        .border_b_1()
        .border_color(palette.border_divider)
        .bg(app_colors.console_day_divider)
        .font_family(theme.fonts.mono)
        .text_size(px(11.))
        .text_color(palette.text_secondary)
        .child(text)
        .into_any_element()
}

#[cfg(test)]
thread_local! {
    /// How many record rows this thread built, for the tests that bound the
    /// work a column drag causes.
    pub(super) static ROWS_BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What the pointer and the keyboard did to a row.
#[derive(Clone, Copy)]
struct RowState {
    hovered: bool,
    selected: bool,
}

fn record_row(
    model: &Entity<ConsoleModel>,
    columns: &Entity<ColumnLayout>,
    zone: ClockZone,
    record: &Record,
    RowState { hovered, selected }: RowState,
    ring_group: &RingGroup,
    cx: &App,
) -> AnyElement {
    let show_copy = hovered || selected;
    // The button is taller than the row's text line, so its ring reaches
    // the rows above and below, and a row's fill would cover it. The list's
    // container draws it. The selected row's button is the keyboard's, and
    // a hovered row's the pointer's.
    let copy_member = usize::from(!selected);
    #[cfg(test)]
    ROWS_BUILT.with(|built| built.set(built.get() + 1));
    let theme = theme::Theme::of(cx);
    let palette = theme.colors;
    let app_colors = AppColors::of(cx);
    let seq = record.seq;
    let selector = format!("console-row-{seq}");
    let source = Source::of(record);
    let source_label: SharedString = source.label().to_owned().into();
    let host_tag = record.origin == Origin::Host && record.gadget.is_some();

    let hover_model = model.clone();
    let source_model = model.clone();
    let source_target = source.clone();
    let id = ElementId::NamedInteger("console-row".into(), seq);

    let dot_color = source_dot_color(&palette, &app_colors, model.read(cx).dot_position(&source));

    let columns = columns.read(cx);
    let source_cell = source_accessible(&source)
        .apply(
            columns
                .cell("source")
                .id(ElementId::NamedInteger("console-source".into(), seq)),
        )
        .debug_selector(cell_selector("console-source", seq))
        .flex()
        .items_center()
        .gap(px(SOURCE_DOT_GAP))
        .overflow_hidden()
        .cursor_pointer()
        .text_color(palette.text_secondary)
        .hover(|style| style.text_color(palette.text_primary))
        .on_click(move |_, _, cx| {
            source_model.update(cx, |model, cx| model.only_source(&source_target, cx));
        })
        .child(
            div()
                .debug_selector(cell_selector("console-source-dot", seq))
                .size(px(SOURCE_DOT))
                .flex_none()
                .rounded_full()
                .bg(dot_color),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(source_label),
        );

    // The message wraps inside its column, so the duration, the operation
    // and the copy slot beside it always keep their room.
    let mut head = div().flex().flex_row().items_start().gap(INSETS.gap).child(
        div()
            .debug_selector(cell_selector("console-message", seq))
            .flex_1()
            .min_w_0()
            .child(SharedString::from(record.message.clone())),
    );
    if let Some(duration) = record.duration {
        head = head.child(
            div()
                .flex_none()
                .text_color(duration_color(&palette, &app_colors, duration))
                .child(SharedString::from(format_duration(duration))),
        );
    }
    if let Some(op) = record.op {
        let op_model = model.clone();
        head = head.child(
            operation_accessible(op)
                .apply(div().id(ElementId::NamedInteger("console-op".into(), seq)))
                .debug_selector(cell_selector("console-op", seq))
                .flex_none()
                .cursor_pointer()
                .text_color(palette.accent)
                .on_click(move |_, _, cx| {
                    op_model.update(cx, |model, cx| model.set_operation(Some(op), cx));
                })
                .child(SharedString::from(format!("#{op}"))),
        );
    }

    // Each field is an item of its own, so a long value wraps inside its
    // item and the items wrap inside the column.
    let mono = gpui::font(theme.fonts.mono);
    let detail = div()
        .debug_selector(cell_selector("console-fields", seq))
        .flex()
        .flex_row()
        .flex_wrap()
        .gap_x(px(12.))
        .gap_y(px(2.))
        .children(
            record
                .fields
                .iter()
                .map(|(key, value)| field_item(seq, key, value, &mono, &palette)),
        )
        .children(
            record
                .details
                .iter()
                .map(|detail| detail_chip(seq, detail.name(), &palette)),
        );
    let has_detail = !record.fields.is_empty() || !record.details.is_empty();

    let mut row = row_accessible(record, zone)
        .apply(div().id(id))
        .aria_selected(selected)
        .when(selected, |row| row.aria_active_descendant())
        .when_some(row_background(&palette, selected, hovered), |row, fill| {
            row.bg(fill)
        })
        .debug_selector(move || selector.clone())
        .relative()
        .flex()
        .flex_row()
        .items_start()
        .gap(INSETS.gap)
        .w_full()
        .px(px(ROW_PAD))
        .py(px(4.))
        .border_l(px(ROW_STRIPE))
        .border_color(level_color(&app_colors, record.level))
        .font_family(theme.fonts.mono)
        .text_size(px(ROW_TEXT_SIZE))
        .line_height(px(LINE_HEIGHT))
        .text_color(palette.text_primary)
        .on_hover(move |hovered, _, cx| {
            hover_model.update(cx, |model, cx| model.set_hovered(seq, *hovered, cx));
        })
        .child(
            columns
                .cell("time")
                .debug_selector(cell_selector("console-time", seq))
                .whitespace_nowrap()
                .text_color(palette.text_tertiary)
                .child(SharedString::from(clock(record, zone))),
        )
        .child(
            columns
                .cell("level")
                .debug_selector(cell_selector("console-level", seq))
                .whitespace_nowrap()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(level_color(&app_colors, record.level))
                .child(record.level.label()),
        )
        .child(source_cell)
        .child(
            columns
                .cell("host")
                .whitespace_nowrap()
                .text_color(palette.text_muted)
                .child(if host_tag { "host" } else { "" }),
        );
    // The button exists only under the pointer or on the selected row: an
    // invisible control would still be a tab stop, and the list is one
    // tab stop with `c` as the keyboard's copy. Its slot is always there, so
    // the message is as wide with the button as without, and as high as a
    // line of text: the button is taller than the line and overflows its
    // slot into the row's padding.
    head = head.child(
        div()
            .debug_selector(cell_selector("console-copy-slot", seq))
            .flex_none()
            .w(px(Button::SMALL_HEIGHT))
            .h(px(LINE_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .when(show_copy, |slot| {
                if record.details.is_empty() {
                    return slot.child(
                        CopyButton::new(
                            ElementId::NamedInteger("console-copy".into(), seq),
                            View::copy_line(record),
                            "Copy",
                            "Copied",
                        )
                        .icon()
                        .small()
                        .ring_group(ring_group, copy_member),
                    );
                }
                // The text of a detail is resolved off the thread that
                // draws, so the button asks the window to copy the record.
                let copy_model = model.clone();
                slot.child(
                    Button::icon(
                        ElementId::NamedInteger("console-copy".into(), seq),
                        Icon::hero(&HeroIconAssets::new(), "clipboard-document")
                            .size(CopyButton::ICON_SIZE)
                            .tone(IconTone::Muted),
                        "Copy with details",
                    )
                    .variant(ButtonVariant::Quiet)
                    .small()
                    .ring_group(ring_group, copy_member)
                    .on_click(move |_, cx| {
                        copy_model.update(cx, |model, cx| model.request_copy(seq, cx));
                    }),
                )
            }),
    );

    let mut body = div().flex().flex_col().flex_1().min_w_0().child(head);
    if has_detail {
        body = body.child(detail);
    }
    // The rule lies over the row's bottom pixel instead of adding to its
    // height. A border could not do it: the row's one border colour is the
    // level stripe's.
    let rule = div()
        .debug_selector(cell_selector("console-row-rule", seq))
        .absolute()
        .bottom_0()
        .left_0()
        .right_0()
        .h(px(1.))
        .bg(palette.border_divider);
    row = row.child(body).child(rule);
    row.into_any_element()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use torchsnap_core::console::Origin;

    fn record() -> Record {
        let mut record = Record::new(Level::Info, Origin::Host, "gadget.load", "Loaded");
        record.fields = vec![
            (
                "version".into(),
                torchsnap_core::console::Value::Text("0.2.0".into()),
            ),
            (
                "compile".into(),
                torchsnap_core::console::Value::Duration(Duration::from_millis(38)),
            ),
        ];
        record
    }

    #[test]
    fn a_row_is_an_option_that_reads_the_whole_line() {
        let mut record = record();
        record.op = Some(7);
        record.duration = Some(Duration::from_millis(38));
        assert_eq!(
            row_accessible(&record, ClockZone::Local),
            Accessible::labelled(
                Role::ListBoxOption,
                format!(
                    "Info, {}, Torchsnap, Loaded, 38.0 ms, version=0.2.0 compile=38.0 ms, operation 7",
                    clock(&record, ClockZone::Local)
                )
            )
        );
    }

    #[test]
    fn a_minimal_row_leaves_out_what_the_record_lacks() {
        let record = Record::new(Level::Warn, Origin::Host, "gadget.load", "Slow");
        assert_eq!(
            row_accessible(&record, ClockZone::Local),
            Accessible::labelled(
                Role::ListBoxOption,
                format!(
                    "Warn, {}, Torchsnap, Slow",
                    clock(&record, ClockZone::Local)
                )
            )
        );
    }

    #[test]
    fn the_cells_name_the_filter_they_set() {
        assert_eq!(
            source_accessible(&Source::Gadget("clipboard".into())),
            Accessible::labelled(Role::Button, "Only show source clipboard")
        );
        assert_eq!(
            operation_accessible(12),
            Accessible::labelled(Role::Button, "Only show operation 12")
        );
    }

    #[test]
    fn a_gadgets_dot_follows_its_position_and_the_hosts_is_neutral() {
        for (palette, colors) in [
            (Palette::light(), AppColors::light()),
            (Palette::dark(), AppColors::dark()),
        ] {
            let dot = |position| source_dot_color(&palette, &colors, position);
            assert_ne!(dot(Some(0)), dot(Some(1)));
            assert_eq!(dot(Some(0)), dot(Some(16)));
            assert_eq!(dot(Some(3)), colors.gadget_dot(3));
            assert_eq!(dot(None), palette.text_muted);
            assert!(!colors.gadget_dots.contains(&palette.text_muted));
        }
    }

    #[test]
    fn the_gap_marker_counts_its_records() {
        assert_eq!(gap_text(1), "1 record was dropped before this point");
        assert_eq!(gap_text(5), "5 records were dropped before this point");
    }

    #[test]
    fn field_runs_cover_key_sign_and_value_in_dimmed_tones() {
        let font = gpui::font("Test Mono");
        for palette in [Palette::light(), Palette::dark()] {
            // A multi-byte key and a value with a space: the lengths are bytes.
            let (key, text) = ("schlüssel", "schlüssel=38.0 ms");
            let runs = field_runs(key.len(), text.len(), &font, &palette);
            let lens: Vec<_> = runs.iter().map(|run| run.len).collect();
            assert_eq!(lens, [key.len(), 1, "38.0 ms".len()]);
            let colors: Vec<_> = runs.iter().map(|run| run.color).collect();
            assert_eq!(
                colors,
                [
                    palette.text_muted,
                    palette.text_muted,
                    palette.text_tertiary
                ]
            );
            for color in colors {
                assert_ne!(color, palette.text_primary);
                assert_ne!(color, palette.text_secondary);
            }
            assert!(runs.iter().all(|run| run.font == font));
        }
    }

    #[test]
    fn an_empty_key_or_value_leaves_no_empty_run() {
        let font = gpui::font("Test Mono");
        let palette = Palette::dark();
        let lens = |key_len, text_len| -> Vec<usize> {
            field_runs(key_len, text_len, &font, &palette)
                .iter()
                .map(|run| run.len)
                .collect()
        };
        assert_eq!(lens(0, 4), [1, 3]);
        assert_eq!(lens(3, 4), [3, 1]);
        assert_eq!(lens(0, 1), [1]);
    }

    #[test]
    fn fields_read_as_key_value_pairs_in_write_order() {
        assert_eq!(fields_text(&record()), "version=0.2.0 compile=38.0 ms");
    }

    #[test]
    fn durations_change_colour_at_one_ten_and_one_hundred_milliseconds() {
        let palette = Palette::light();
        let colors = AppColors::light();
        let at = |ms: u64| duration_color(&palette, &colors, Duration::from_millis(ms));
        assert_eq!(at(0), palette.text_muted);
        assert_eq!(at(1), palette.text_secondary);
        assert_eq!(at(10), colors.log_warn);
        assert_eq!(at(100), colors.log_error);
    }
}

#[cfg(test)]
mod zone_tests {
    use super::*;

    fn utc() -> FixedOffset {
        FixedOffset::east_opt(0).expect("zero is an offset")
    }

    fn at_millis(millis: u64) -> std::time::SystemTime {
        std::time::UNIX_EPOCH + std::time::Duration::from_millis(millis)
    }

    const DAY: u64 = 24 * 3600 * 1000;

    #[test]
    fn the_day_follows_the_zone() {
        let last_of_the_first_day = at_millis(DAY - 1);
        let first_of_the_second_day = at_millis(DAY);
        assert_eq!(
            ClockZone::Fixed(utc()).day(last_of_the_first_day),
            "1970-01-01"
        );
        assert_eq!(
            ClockZone::Fixed(utc()).day(first_of_the_second_day),
            "1970-01-02"
        );
        let five_hours_east = FixedOffset::east_opt(5 * 3600).expect("five hours is an offset");
        assert_eq!(
            ClockZone::Fixed(five_hours_east).day(last_of_the_first_day),
            "1970-01-02",
            "23:59 UTC is already the next day five hours east"
        );
    }

    #[test]
    fn the_divider_says_that_the_date_changed() {
        assert_eq!(day_label("1970-01-02"), "Date changed: 1970-01-02");
    }

    #[test]
    fn the_divider_is_a_group_named_by_its_text() {
        assert_eq!(
            day_accessible("1970-01-02"),
            Accessible::labelled(Role::Group, "Date changed: 1970-01-02")
        );
    }

    #[test]
    fn the_clock_shows_the_time_in_the_zone_it_is_given() {
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_millis(24 * 3600 * 1000 - 1);
        let utc = FixedOffset::east_opt(0).expect("zero is an offset");
        let five_hours_east = FixedOffset::east_opt(5 * 3600).expect("five hours is an offset");
        assert_eq!(ClockZone::Fixed(utc).format(time), "23:59:59.999");
        assert_eq!(
            ClockZone::Fixed(five_hours_east).format(time),
            "04:59:59.999"
        );
    }
}
