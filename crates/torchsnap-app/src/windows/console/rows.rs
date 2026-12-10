// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One row of the console list: a record or the marker for records that
//! were dropped. A record with details expands under its line to show
//! their text.

use chrono::{DateTime, FixedOffset, Local};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, ElementId, Entity, Font, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledText, TextRun, div, px,
};
use torchsnap_base::console::{
    Level, Origin, Record, Row, Source, ThreadKey, Value, View, format_duration,
};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::a11y_text;
use torchsnap_ui::assets::HeroIconAssets;
use torchsnap_ui::controls::{Button, CopyButton};
use torchsnap_ui::flex::{h_flex, v_flex};
use torchsnap_ui::focus_ring::RingGroup;
use torchsnap_ui::icon::Icon;
use torchsnap_ui::prelude::*;
use torchsnap_ui::scroll::{ColumnInsets, ColumnLayout};
use torchsnap_ui::text::label::ScaleStyled;
use torchsnap_ui::theme::{self, Colors, IconStep, Metrics};
use torchsnap_ui_kit::components::ButtonKind;
use torchsnap_ui_kit::tokens::{Color, TextSize};

use crate::tokens::AppColors;

use super::model::{ConsoleModel, Details};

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
/// The room the dot takes at the start of a source cell. The Source column
/// reserves it, so the header's title stands over the names.
pub(super) const SOURCE_LEAD: gpui::Pixels = gpui::px(SOURCE_DOT + SOURCE_DOT_GAP);

/// The colour of the dot before a source's name. A gadget takes the colour
/// of its position among the gadgets seen. The host is not one of them and
/// gets a neutral dot, so that its name still lines up with the others.
pub(super) fn source_dot_color(
    palette: &Colors,
    colors: &AppColors,
    position: Option<usize>,
) -> gpui::Hsla {
    position.map_or(palette.text_muted, |position| colors.gadget_dot(position))
}

/// The fill of a row: the selection's while the keyboard has it selected,
/// so it reads as marked in either theme, the hover fill while the pointer
/// is over it, and none otherwise, which leaves the window's surface.
pub(super) fn row_background(
    palette: &Colors,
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

/// A duration's colour step: the placeholder gray under 1 ms, which sits
/// a step fainter than the secondary text of 1 to 10 ms, then amber from
/// 10 ms and red from 100 ms.
fn duration_color(
    palette: &Colors,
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
        palette.placeholder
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

/// The step of the row's text. The column widths are measured at its size,
/// so the row and the measurement have to take the same one.
pub(super) const ROW_TEXT: TextSize = TextSize::Sm;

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
    parts.extend(
        record
            .threads
            .iter()
            .map(|thread| format!("thread {thread}")),
    );
    if !record.details.is_empty() {
        let names: Vec<_> = record.details.iter().map(|d| d.name()).collect();
        parts.push(format!("includes {}", names.join(" and ")));
    }
    parts.join(", ")
}

/// The chip of a detail toggles its row's details.
pub(super) fn detail_accessible(name: &str, expanded: bool) -> Accessible {
    Accessible::labelled(Role::Button, format!("{name} details")).expanded(expanded)
}

/// The source cell filters the list to that source.
fn source_accessible(source: &Source) -> Accessible {
    Accessible::labelled(Role::Button, format!("Only show source {}", source.label()))
}

/// The operation cell filters the list to that operation.
fn operation_accessible(op: torchsnap_base::console::OpId) -> Accessible {
    Accessible::labelled(Role::Button, format!("Only show operation {op}"))
}

/// A thread cell filters the list to that thread.
fn thread_accessible(thread: &ThreadKey) -> Accessible {
    Accessible::labelled(Role::Button, format!("Only show thread {thread}"))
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

/// The text runs of a field text `key=value`. Key, sign and value all take
/// the muted tone, so a field reads as detail under the message, which is
/// in the primary tone.
///
/// The tones are runs of their own instead of highlights: a highlight
/// blends its colour over the element's, and the dark palette's text tones
/// are translucent white, which blends back to the primary tone.
fn field_runs(key_len: usize, text_len: usize, font: &Font, palette: &Colors) -> Vec<TextRun> {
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
        (value_len, palette.text_muted),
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
    palette: &Colors,
) -> impl IntoElement {
    let text = format!("{key}={value}");
    let runs = field_runs(key.len(), text.len(), font, palette);
    let selector = format!("console-field-{key}-{seq}");
    div()
        .debug_selector(move || selector.clone())
        .max_w_full()
        .child(StyledText::new(text).with_runs(runs))
}

/// The Heroicon in front of every thread item.
const THREAD_ICON: &str = "link";

/// One thread of a record as `kind:id` in the accent tone of the operation
/// number, led by a link icon, which also filters when it is clicked. It
/// follows the fields on their line and wraps with them. The icon is
/// drawing only: the item's accessible label names the thread.
fn thread_item(
    model: &Entity<ConsoleModel>,
    seq: u64,
    index: usize,
    thread: &ThreadKey,
    palette: &Colors,
) -> impl IntoElement {
    let model = model.clone();
    let target = thread.clone();
    let selector = format!("console-thread-{index}-{seq}");
    let icon_selector = format!("console-thread-icon-{index}-{seq}");
    thread_accessible(thread)
        .apply(div().id(ElementId::Name(
            format!("console-thread-{seq}-{index}").into(),
        )))
        .debug_selector(move || selector.clone())
        .max_w_full()
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .gap(Metrics::space(1.))
        .text_color(palette.accent_text)
        .on_click(move |_, _, cx| {
            model.update(cx, |model, cx| model.set_thread(Some(target.clone()), cx));
        })
        .child(
            div()
                .debug_selector(move || icon_selector.clone())
                .flex_none()
                .child(
                    Icon::hero(&HeroIconAssets::new(), THREAD_ICON)
                        .size(IconStep::Xs)
                        .color(Color::TextMuted),
                ),
        )
        .child(SharedString::from(thread.to_string()))
}

/// The Heroicon of the chip that marks a record with details.
const DETAIL_ICON: &str = "document-text";

/// The chip of one detail: its icon and name in a border, after the
/// fields. A click on it shows the text of the record's details under the
/// row or hides it again, and so does Enter on the selected row. It is no
/// field, so it has no `=`. It is no tab stop: the list is one, and Enter
/// is the keyboard's way in.
fn detail_chip(
    model: &Entity<ConsoleModel>,
    seq: u64,
    name: &str,
    expanded: bool,
    palette: &Colors,
    metrics: &Metrics,
) -> impl IntoElement {
    let selector = format!("console-detail-{name}-{seq}");
    let model = model.clone();
    detail_accessible(name, expanded)
        .apply(div().id(ElementId::Name(selector.clone().into())))
        .debug_selector(move || selector.clone())
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.))
        .px(px(6.))
        .h(metrics.text(ROW_TEXT).line_height)
        .rounded(metrics.radius_sm)
        .border_1()
        .border_color(palette.border)
        .text_color(palette.text_muted)
        .cursor_pointer()
        .hover(|style| style.text_color(palette.text))
        .on_click(move |_, _, cx| {
            model.update(cx, |model, cx| model.toggle_details(seq, cx));
        })
        .child(
            Icon::hero(&HeroIconAssets::new(), DETAIL_ICON)
                .size(IconStep::Xs)
                .color(Color::TextMuted),
        )
        .child(SharedString::from(name.to_owned()))
}

/// What an expanded row shows under its fields: a loading note, or each
/// detail's name over its text, as it is written. The texts are text nodes
/// that a reader can walk, so they have ids below the row's.
fn details_block(record: &Record, details: &Details, palette: &Colors) -> impl IntoElement {
    let seq = record.seq;
    let owner = ElementId::NamedInteger("console-details".into(), seq);
    let block = v_flex()
        .gap(Metrics::space(1.))
        .pt(Metrics::space(1.))
        .pl(Metrics::space(2.));
    match details {
        Details::Loading(_) => block
            .debug_selector(cell_selector("console-detail-loading", seq))
            .text_color(palette.text_muted)
            .child(a11y_text::text(&owner, "loading", "Loading details")),
        Details::Ready(texts) => {
            block.children(record.details.iter().enumerate().map(|(index, detail)| {
                let name = detail.name();
                let selector = format!("console-detail-text-{name}-{seq}");
                // The port answers with a text for every detail unless its
                // job did not run.
                let text = texts
                    .get(index)
                    .map_or("Not available", |text| text.as_ref());
                v_flex()
                    .child(div().text_color(palette.text_muted).child(a11y_text::text(
                        &owner,
                        format!("name-{index}"),
                        name.to_owned(),
                    )))
                    .child(
                        div()
                            .debug_selector(move || selector.clone())
                            .pl(Metrics::space(2.))
                            .text_color(palette.text_secondary)
                            .child(a11y_text::text(
                                &owner,
                                format!("text-{index}"),
                                text.to_owned(),
                            )),
                    )
            }))
        }
    }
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
        .border_color(palette.divider)
        .font_family(theme.fonts.mono)
        .text_scale_size(TextSize::Xs, &torchsnap_ui::theme::metrics(cx))
        .text_color(palette.text_muted)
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
        .border_color(palette.divider)
        .bg(app_colors.console_day_divider)
        .font_family(theme.fonts.mono)
        .text_scale_size(TextSize::Xs, &torchsnap_ui::theme::metrics(cx))
        .text_color(palette.text_secondary)
        .child(text)
        .into_any_element()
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
    // The dot sits in the room the column reserves in front of the names,
    // which is also where the header's title starts.
    let lead = columns.lead("source");
    let source_cell = source_accessible(&source)
        .apply(
            columns
                .cell("source")
                .id(ElementId::NamedInteger("console-source".into(), seq)),
        )
        .debug_selector(cell_selector("console-source", seq))
        .flex()
        .items_center()
        .overflow_hidden()
        .cursor_pointer()
        .text_color(palette.text_secondary)
        .hover(|style| style.text_color(palette.text))
        .on_click(move |_, _, cx| {
            source_model.update(cx, |model, cx| model.only_source(&source_target, cx));
        })
        .child(
            div().w(lead).flex_none().child(
                div()
                    .debug_selector(cell_selector("console-source-dot", seq))
                    .size(px(SOURCE_DOT))
                    .rounded_full()
                    .bg(dot_color),
            ),
        )
        .child(
            div()
                .debug_selector(cell_selector("console-source-name", seq))
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(source_label),
        );

    // The message wraps inside its column, so the duration, the operation
    // and the copy slot beside it always keep their room.
    let mut head = h_flex().flex_row().items_start().gap(INSETS.gap).child(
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
                .text_color(palette.accent_text)
                .on_click(move |_, _, cx| {
                    op_model.update(cx, |model, cx| model.set_operation(Some(op), cx));
                })
                .child(SharedString::from(format!("#{op}"))),
        );
    }

    let expansion = model.read(cx).details(seq);

    // Each field, detail chip and thread is an item of its own, so a long
    // value wraps inside its item and the items wrap inside the column.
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
        .children(record.details.iter().map(|detail| {
            detail_chip(
                model,
                seq,
                detail.name(),
                expansion.is_some(),
                &palette,
                &theme.metrics,
            )
        }))
        .children(
            record
                .threads
                .iter()
                .enumerate()
                .map(|(index, thread)| thread_item(model, seq, index, thread, &palette)),
        );
    let has_detail =
        !record.threads.is_empty() || !record.fields.is_empty() || !record.details.is_empty();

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
        .text_scale(ROW_TEXT, &theme.metrics)
        .text_color(palette.text)
        .on_hover(move |hovered, _, cx| {
            hover_model.update(cx, |model, cx| model.set_hovered(seq, *hovered, cx));
        })
        .child(
            columns
                .cell("time")
                .debug_selector(cell_selector("console-time", seq))
                .whitespace_nowrap()
                .text_color(palette.text_muted)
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
            .w(theme.metrics.control_sm)
            .h(theme.metrics.text(ROW_TEXT).line_height)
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
                            .size(IconStep::Sm)
                            .color(Color::TextMuted),
                        "Copy with details",
                    )
                    .kind(ButtonKind::Quiet)
                    .small()
                    .ring_group(ring_group, copy_member)
                    .on_click(move |_, cx| {
                        copy_model.update(cx, |model, cx| model.request_copy(seq, cx));
                    }),
                )
            }),
    );

    let mut body = v_flex().flex_1().min_w_0().child(head);
    if has_detail {
        body = body.child(detail);
    }
    if let Some(details) = expansion {
        body = body.child(details_block(record, details, &palette));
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
        .bg(palette.divider);
    row = row.child(body).child(rule);
    row.into_any_element()
}

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "rows_zone_tests.rs"]
mod zone_tests;
