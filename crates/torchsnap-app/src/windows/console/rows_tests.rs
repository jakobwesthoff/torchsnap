// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::Duration;

use super::*;
use torchsnap_core::console::{Origin, ThreadKind};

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
        (Colors::light(), AppColors::light()),
        (Colors::dark(), AppColors::dark()),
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
    for palette in [Colors::light(), Colors::dark()] {
        // A multi-byte key and a value with a space: the lengths are bytes.
        let (key, text) = ("schlüssel", "schlüssel=38.0 ms");
        let runs = field_runs(key.len(), text.len(), &font, &palette);
        let lens: Vec<_> = runs.iter().map(|run| run.len).collect();
        assert_eq!(lens, [key.len(), 1, "38.0 ms".len()]);
        let colors: Vec<_> = runs.iter().map(|run| run.color).collect();
        assert_eq!(
            colors,
            [palette.text_muted, palette.text_muted, palette.text_muted]
        );
        // The muted tone shares the secondary text's step, so the fields
        // stand apart from the message only.
        for color in colors {
            assert_ne!(color, palette.text);
        }
        assert!(runs.iter().all(|run| run.font == font));
    }
}

#[test]
fn an_empty_key_or_value_leaves_no_empty_run() {
    let font = gpui::font("Test Mono");
    let palette = Colors::dark();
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
    let palette = Colors::light();
    let colors = AppColors::light();
    let at = |ms: u64| duration_color(&palette, &colors, Duration::from_millis(ms));
    assert_eq!(at(0), palette.placeholder);
    assert_eq!(at(1), palette.text_secondary);
    assert_eq!(at(10), colors.log_warn);
    assert_eq!(at(100), colors.log_error);
}

#[test]
fn under_one_millisecond_reads_fainter_than_one_to_ten() {
    for (palette, colors) in [
        (Colors::light(), AppColors::light()),
        (Colors::dark(), AppColors::dark()),
    ] {
        let at = |micros: u64| duration_color(&palette, &colors, Duration::from_micros(micros));
        assert_eq!(at(999), palette.placeholder);
        assert_ne!(at(999), at(1_000));
        assert_ne!(at(0), at(5_000));
    }
}

#[test]
fn a_row_reads_its_threads_after_the_operation() {
    let mut record = record();
    record.op = Some(7);
    record.threads = vec![
        ThreadKey::new(ThreadKind::Request, 12),
        ThreadKey::new(ThreadKind::Session, 3),
    ];

    assert_eq!(
        row_label(&record, ClockZone::Local),
        format!(
            "Info, {}, Torchsnap, Loaded, version=0.2.0 compile=38.0 ms, operation 7, thread request:12, thread session:3",
            clock(&record, ClockZone::Local)
        )
    );
}

#[test]
fn a_thread_cell_names_the_filter_it_sets() {
    assert_eq!(
        thread_accessible(&ThreadKey::new(ThreadKind::Install, "abc")),
        Accessible::labelled(Role::Button, "Only show thread install:abc")
    );
}
