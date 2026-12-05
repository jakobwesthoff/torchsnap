// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;

use super::*;
use crate::testing::Fakes;

fn set_min_level(min: Option<Level>) {
    Fakes::current().set_log_level(min);
}

fn set_enabled(enabled: bool) {
    set_min_level(enabled.then_some(Level::Trace));
}

fn take() -> Vec<crate::testing::LogRecord> {
    Fakes::current().take_logs()
}

fn fresh() {
    set_enabled(true);
    take();
}

/// The generated types derive no `PartialEq`, so tests compare
/// what they print.
fn shown(value: impl std::fmt::Debug) -> String {
    format!("{value:?}")
}

#[test]
fn unsigned_values_above_i64_max_become_text() {
    assert_eq!(shown(5u64.to_value()), shown(Value::Int(5)));
    assert_eq!(
        shown(u64::MAX.to_value()),
        shown(Value::Text(u64::MAX.to_string()))
    );
}

#[test]
fn a_duration_is_written_in_microseconds() {
    assert_eq!(
        shown(Duration::from_millis(3).to_value()),
        shown(Value::DurationUs(3_000))
    );
}

#[test]
fn display_wraps_anything_that_prints() {
    assert_eq!(
        shown(display(2.5f64).to_value()),
        shown(Value::Text("2.5".into()))
    );
}

#[test]
fn a_macro_writes_typed_fields_in_order_with_the_formatted_message() {
    fresh();
    crate::warn!(url = "https://x", status = 503, cached = true; "Fetch of {} failed", "list");
    let written = take();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].level, Level::Warn);
    assert_eq!(written[0].message, "Fetch of list failed");
    assert_eq!(
        shown(&written[0].fields),
        shown(vec![
            field("url", &"https://x"),
            field("status", &503),
            field("cached", &true),
        ])
    );
    assert_eq!(written[0].duration, None);
}

#[test]
fn a_macro_without_fields_takes_a_plain_format_string() {
    fresh();
    crate::info!("Enabled with {} petnames", 3);
    crate::trace!("t");
    crate::debug!("d");
    crate::error!("e");
    let levels: Vec<_> = take().into_iter().map(|w| w.level).collect();
    assert_eq!(
        levels,
        [Level::Info, Level::Trace, Level::Debug, Level::Error]
    );
}

#[test]
fn a_macro_formats_nothing_while_the_host_does_not_collect() {
    struct Counts<'a>(&'a Cell<u32>);
    impl Display for Counts<'_> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            self.0.set(self.0.get() + 1);
            f.write_str("x")
        }
    }
    fresh();
    let formatted = Cell::new(0);
    set_enabled(false);
    crate::info!(n = 1; "{}", Counts(&formatted));
    assert_eq!(formatted.get(), 0);
    assert!(take().is_empty());
    set_enabled(true);
}

#[test]
fn finish_writes_one_info_record_with_the_duration_and_fields() {
    fresh();
    op("Generated petnames").field("count", 50_000).finish();
    let written = take();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].level, Level::Info);
    assert_eq!(written[0].message, "Generated petnames");
    assert_eq!(
        shown(&written[0].fields),
        shown(vec![field("count", &50_000)])
    );
    assert!(written[0].duration.is_some());
}

#[test]
fn run_finishes_on_ok_and_fails_with_the_error_on_err() {
    fresh();
    let ok: Result<u32, String> = op("Loaded bookmarks").run(|| Ok(3));
    assert_eq!(ok, Ok(3));
    let err: Result<u32, String> = op("Loaded bookmarks").run(|| Err("no file".into()));
    assert!(err.is_err());
    let written = take();
    assert_eq!(written[0].level, Level::Info);
    assert_eq!(written[1].level, Level::Error);
    assert_eq!(written[1].message, "Loaded bookmarks: no file");
}

#[test]
fn an_operation_dropped_by_an_early_return_writes_one_warn_record() {
    fn work() -> Result<(), &'static str> {
        let op = op("Synced");
        Err("early")?;
        op.finish();
        Ok(())
    }
    fresh();
    assert!(work().is_err());
    let written = take();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].level, Level::Warn);
    assert_eq!(written[0].message, "Synced ended without a result");
}

#[test]
fn an_operation_while_the_host_does_not_collect_writes_nothing() {
    fresh();
    set_enabled(false);
    op("Quiet").field("n", 1).finish();
    let dropped = op("Dropped");
    drop(dropped);
    set_enabled(true);
    assert!(take().is_empty());
}

#[test]
fn a_macro_formats_only_the_levels_the_host_takes() {
    struct Counts<'a>(&'a Cell<u32>);
    impl Display for Counts<'_> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            self.0.set(self.0.get() + 1);
            f.write_str("x")
        }
    }
    fresh();
    let formatted = Cell::new(0);
    set_min_level(Some(Level::Warn));
    crate::trace!("{}", Counts(&formatted));
    crate::debug!("{}", Counts(&formatted));
    crate::info!("{}", Counts(&formatted));
    assert_eq!(formatted.get(), 0);
    assert!(take().is_empty());

    crate::warn!("{}", Counts(&formatted));
    crate::error!("{}", Counts(&formatted));
    assert_eq!(formatted.get(), 2);
    let levels: Vec<_> = take().into_iter().map(|w| w.level).collect();
    assert_eq!(levels, [Level::Warn, Level::Error]);
    set_enabled(true);
}

#[test]
fn an_operation_that_only_warn_and_error_reach_skips_the_info_record_and_keeps_the_rest() {
    fresh();
    set_min_level(Some(Level::Warn));
    op("Quiet").field("n", 1).finish();
    let failed: Result<(), &str> = op("Loaded").run(|| Err("no file"));
    assert!(failed.is_err());
    drop(op("Dropped"));
    let written = take();
    let seen: Vec<_> = written
        .iter()
        .map(|w| (w.level, w.message.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            (Level::Error, "Loaded: no file"),
            (Level::Warn, "Dropped ended without a result"),
        ]
    );
    assert!(written.iter().all(|w| w.duration.is_some()));
    set_enabled(true);
}
