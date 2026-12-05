// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One row of the console list: a record or the marker for records that
//! were dropped. Rows are flat. Everything a record says is on screen,
//! so a row never expands.

use chrono::{DateTime, Local};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, ElementId, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, px,
};
use torchsnap_core::console::{Level, Origin, Record, Row, Source, View, format_duration};
use torchsnap_ui::controls::{ButtonSize, CopyButton};
use torchsnap_ui::theme::{self, Palette};

use super::model::ConsoleModel;

/// The row at `index` of the visible list.
pub(super) fn row(model: &Entity<ConsoleModel>, index: usize, cx: &mut App) -> AnyElement {
    let (row, hovered) = {
        let model = model.read(cx);
        (model.row(index).cloned(), model.hovered())
    };
    match row {
        Some(Row::Record(record)) => record_row(model, &record, hovered == Some(record.seq), cx),
        Some(Row::Gap { missed }) => gap_row(missed, cx),
        None => div().into_any_element(),
    }
}

/// The text colour of a level, which also paints the row's left edge.
fn level_color(palette: &Palette, level: Level) -> gpui::Hsla {
    match level {
        Level::Error => palette.log_error,
        Level::Warn => palette.log_warn,
        Level::Info => palette.log_info,
        Level::Debug => palette.log_debug,
        Level::Trace => palette.log_trace,
    }
}

/// `HH:MM:SS.mmm` in the local time zone.
fn clock(record: &Record) -> String {
    DateTime::<Local>::from(record.time)
        .format("%H:%M:%S%.3f")
        .to_string()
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
fn duration_color(palette: &Palette, duration: std::time::Duration) -> gpui::Hsla {
    let millis = duration.as_secs_f64() * 1000.0;
    if millis >= 100.0 {
        palette.log_error
    } else if millis >= 10.0 {
        palette.log_warn
    } else if millis >= 1.0 {
        palette.text_secondary
    } else {
        palette.text_muted
    }
}

fn gap_row(missed: u64, cx: &App) -> AnyElement {
    let palette = theme::palette(cx);
    let theme = theme::Theme::of(cx);
    let noun = if missed == 1 {
        "record was"
    } else {
        "records were"
    };
    div()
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
        .child(SharedString::from(format!(
            "{missed} {noun} dropped before this point"
        )))
        .into_any_element()
}

fn record_row(
    model: &Entity<ConsoleModel>,
    record: &Record,
    hovered: bool,
    cx: &App,
) -> AnyElement {
    let theme = theme::Theme::of(cx);
    let palette = theme.colors;
    let seq = record.seq;
    let selector = format!("console-row-{seq}");
    let source = Source::of(record);
    let source_label: SharedString = source.label().to_owned().into();
    let host_tag = record.origin == Origin::Host && record.gadget.is_some();

    let hover_model = model.clone();
    let source_model = model.clone();
    let source_target = source.clone();
    let id = ElementId::NamedInteger("console-row".into(), seq);

    let source_cell = div()
        .id(ElementId::NamedInteger("console-source".into(), seq))
        .flex_none()
        .w(px(96.))
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .cursor_pointer()
        .text_color(palette.text_secondary)
        .hover(|style| style.text_color(palette.text_primary))
        .on_click(move |_, _, cx| {
            source_model.update(cx, |model, cx| model.only_source(&source_target, cx));
        })
        .child(source_label);

    let mut head = div().flex().flex_row().gap(px(8.)).child(
        div()
            .flex_1()
            .min_w_0()
            .child(SharedString::from(record.message.clone())),
    );
    if let Some(duration) = record.duration {
        head = head.child(
            div()
                .flex_none()
                .text_color(duration_color(&palette, duration))
                .child(SharedString::from(format_duration(duration))),
        );
    }

    let fields = fields_text(record);
    let mut detail = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(8.))
        .text_color(palette.text_tertiary);
    if !fields.is_empty() {
        detail = detail.child(SharedString::from(fields));
    }
    if let Some(op) = record.op {
        let op_model = model.clone();
        detail = detail.child(
            div()
                .id(ElementId::NamedInteger("console-op".into(), seq))
                .cursor_pointer()
                .text_color(palette.accent)
                .on_click(move |_, _, cx| {
                    op_model.update(cx, |model, cx| model.set_operation(Some(op), cx));
                })
                .child(SharedString::from(format!("#{op}"))),
        );
    }
    let has_detail = !record.fields.is_empty() || record.op.is_some();

    let mut row = div()
        .id(id)
        .debug_selector(move || selector.clone())
        .flex()
        .flex_row()
        .items_start()
        .gap(px(8.))
        .w_full()
        .px(px(12.))
        .py(px(4.))
        .border_l_2()
        .border_color(level_color(&palette, record.level))
        .font_family(theme.fonts.mono)
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(palette.text_primary)
        .on_hover(move |hovered, _, cx| {
            hover_model.update(cx, |model, cx| model.set_hovered(seq, *hovered, cx));
        })
        .child(
            div()
                .flex_none()
                .w(px(84.))
                .text_color(palette.text_tertiary)
                .child(SharedString::from(clock(record))),
        )
        .child(
            div()
                .flex_none()
                .w(px(44.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(level_color(&palette, record.level))
                .child(record.level.label()),
        )
        .child(source_cell)
        .child(
            div()
                .flex_none()
                .w(px(32.))
                .text_color(palette.text_muted)
                .child(if host_tag { "host" } else { "" }),
        );
    let mut body = div().flex().flex_col().flex_1().min_w_0().child(head);
    if has_detail {
        body = body.child(detail);
    }
    row = row.child(body);

    // The button exists only under the pointer: an invisible control
    // would still be a tab stop. "Copy all" is the keyboard's way out.
    row = row.child(div().flex_none().w(px(56.)).when_some(
        hovered.then(|| View::copy_line(record)),
        |slot, text| {
            slot.child(
                CopyButton::new(
                    ElementId::NamedInteger("console-copy".into(), seq),
                    text,
                    "Copy",
                    "Copied",
                )
                .size(ButtonSize::Small),
            )
        },
    ));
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
    fn fields_read_as_key_value_pairs_in_write_order() {
        assert_eq!(fields_text(&record()), "version=0.2.0 compile=38.0 ms");
    }

    #[test]
    fn durations_change_colour_at_one_ten_and_one_hundred_milliseconds() {
        let palette = Palette::light();
        let at = |ms: u64| duration_color(&palette, Duration::from_millis(ms));
        assert_eq!(at(0), palette.text_muted);
        assert_eq!(at(1), palette.text_secondary);
        assert_eq!(at(10), palette.log_warn);
        assert_eq!(at(100), palette.log_error);
    }
}
