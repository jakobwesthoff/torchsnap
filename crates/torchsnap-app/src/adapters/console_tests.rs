// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::time::Duration;

use super::*;

#[tokio::test]
async fn the_logger_follows_the_log_file_level_and_survives_a_bad_value() {
    let notifier = SettingsNotifier::new();
    let (told, mut levels) = tokio::sync::mpsc::unbounded_channel();
    follow_file_level(&notifier, Some(Level::Warn), move |level| {
        told.send(level).expect("the test listens");
    });
    let mut next = async || {
        tokio::time::timeout(Duration::from_secs(10), levels.recv())
            .await
            .expect("the follower answers")
            .expect("the channel is open")
    };

    notifier.notify("log_file.level", serde_json::json!("debug"));
    assert_eq!(next().await, Some(Level::Debug));
    notifier.notify("log_file.level", serde_json::json!("verbose"));
    assert_eq!(next().await, Some(Level::Warn));
    notifier.notify("log_file.level", serde_json::Value::Null);
    assert_eq!(next().await, Some(Level::Warn));
    notifier.notify("log_file.level", serde_json::json!("trace"));
    assert_eq!(
        next().await,
        Some(Level::Trace),
        "the follower is still alive"
    );
    notifier.notify("log_file.level", serde_json::json!("off"));
    assert_eq!(next().await, None, "off reaches the logger as no level");
}

fn console(dir: &tempfile::TempDir, enabled: bool) -> CoreConsole {
    CoreConsole::new(Collector::new(enabled), dir.path().to_path_buf())
}

const REPORT: &str = "Torchsnap 0.16.0 crashed\n\
        time: 2026-11-14T23:10:04+01:00\n\
        thread: main\n\
        location: src/app/start.rs:97:9\n\
        message: index out of bounds\nsecond line\n\
        \n\
        backtrace:\nframe 0\n";

fn write_crash(dir: &tempfile::TempDir) {
    std::fs::write(crate::logging::crash::crash_file(dir.path()), REPORT).expect("write");
}

fn notes(console: &CoreConsole) -> Vec<Arc<torchsnap_base::console::Record>> {
    console
        .collector
        .records()
        .into_iter()
        .filter(|record| record.target == "app.crash")
        .collect()
}

#[test]
fn an_unreadable_crash_report_is_logged_with_the_cause_and_still_noted() {
    let dir = tempfile::tempdir().expect("tempdir");
    // A directory has a modification time but cannot be read as text.
    std::fs::create_dir(crate::logging::crash::crash_file(dir.path())).expect("mkdir");
    let console = console(&dir, true);

    let records = crate::test_support::log_capture::logged_during(|| {
        assert!(console.take_crash_note_now().is_some());
    });

    let warning = records
        .iter()
        .find(|record| record.level == log::Level::Warn)
        .unwrap_or_else(|| panic!("a warning about the report: {records:?}"));
    assert!(
        warning
            .message
            .starts_with("Could not read the crash report "),
        "{}",
        warning.message
    );
}

#[test]
fn the_note_names_the_crash_time_and_the_report() {
    let (message, first_line) = note_text(REPORT, Path::new("/data/crash.log"));
    assert_eq!(
        message,
        "Torchsnap crashed on 2026-11-14 at 23:10. The report is in /data/crash.log"
    );
    assert_eq!(first_line, "index out of bounds");
}

#[test]
fn the_note_keeps_the_wall_clock_of_the_crash_in_any_offset() {
    for (time, when) in [
        ("2026-11-14T23:10:04+00:00", "2026-11-14 at 23:10"),
        ("2026-01-01T00:00:59-05:00", "2026-01-01 at 00:00"),
        ("2026-06-30T23:59:59+05:45", "2026-06-30 at 23:59"),
    ] {
        let (message, _) = note_text(
            &format!("Torchsnap 0.17.0 crashed\ntime: {time}\n"),
            Path::new("/data/crash.log"),
        );
        assert_eq!(
            message,
            format!("Torchsnap crashed on {when}. The report is in /data/crash.log")
        );
    }
}

#[test]
fn a_time_that_does_not_parse_is_left_out_of_the_note() {
    for time in ["yesterday", "2026-11-14T23:10:04", "2026-13-14T23:10:04Z"] {
        let (message, _) = note_text(&format!("time: {time}\n"), Path::new("/data/crash.log"));
        assert_eq!(
            message, "Torchsnap crashed. The report is in /data/crash.log",
            "{time}"
        );
    }
}

#[test]
fn a_report_without_a_time_gives_a_note_without_one() {
    let (message, first_line) = note_text("garbage", Path::new("/data/crash.log"));
    assert_eq!(
        message,
        "Torchsnap crashed. The report is in /data/crash.log"
    );
    assert_eq!(first_line, "");
}

#[test]
fn an_unseen_crash_becomes_one_error_record_and_a_stamp() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_crash(&dir);
    let console = console(&dir, true);

    let note = console.take_crash_note_now().expect("an unseen crash");

    let held = notes(&console);
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].level, Level::Error);
    assert!(
        held[0]
            .message
            .starts_with("Torchsnap crashed on 2026-11-14")
    );
    assert!(!note.stamp.is_empty());
}

#[test]
fn a_crash_marked_seen_is_not_shown_again() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_crash(&dir);
    let console = console(&dir, true);
    let note = console.take_crash_note_now().expect("an unseen crash");
    console.mark_crash_seen_now(&note);

    assert_eq!(console.take_crash_note_now(), None);
    assert_eq!(notes(&console).len(), 1, "no second record");
}

#[test]
fn a_crash_without_the_mark_shows_again_until_it_is_written() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_crash(&dir);
    let console = console(&dir, true);
    console.take_crash_note_now().expect("first");
    assert!(console.take_crash_note_now().is_some(), "still unseen");
}

#[test]
fn a_newer_crash_shows_even_after_an_older_one_was_seen() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_crash(&dir);
    let console = console(&dir, true);
    let note = console.take_crash_note_now().expect("first");
    console.mark_crash_seen_now(&note);

    write_crash(&dir);
    let later = std::time::SystemTime::now() + Duration::from_secs(60);
    std::fs::File::options()
        .write(true)
        .open(crate::logging::crash::crash_file(dir.path()))
        .expect("open")
        .set_modified(later)
        .expect("set the modification time");

    assert!(console.take_crash_note_now().is_some());
}

#[test]
fn with_the_console_off_the_note_waits_and_nothing_is_written() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_crash(&dir);
    let console = console(&dir, false);

    assert_eq!(console.take_crash_note_now(), None);
    assert!(!dir.path().join(SEEN_FILE).exists());

    console.collector.set_enabled(true);
    assert!(console.take_crash_note_now().is_some(), "shown once on");
}

#[test]
fn without_a_crash_file_there_is_no_note() {
    let dir = tempfile::tempdir().expect("tempdir");
    assert_eq!(console(&dir, true).take_crash_note_now(), None);
}

#[test]
fn there_is_no_stream_while_the_console_is_off() {
    let dir = tempfile::tempdir().expect("tempdir");
    assert!(console(&dir, false).stream().is_none());
}

#[test]
fn the_stream_gives_the_history_first_and_ends_when_collection_stops() {
    let dir = tempfile::tempdir().expect("tempdir");
    let console = console(&dir, true);
    console
        .collector
        .log()
        .write(Level::Info, "t", "held before", vec![], None);
    let mut stream = console.stream().expect("on");

    let first = futures::executor::block_on(stream.next()).expect("history");
    assert!(first.records.iter().any(|r| r.message == "held before"));

    console.collector.set_enabled(false);
    assert!(futures::executor::block_on(stream.next()).is_none());
}

#[test]
fn dropping_the_stream_ends_the_subscription() {
    let dir = tempfile::tempdir().expect("tempdir");
    let console = console(&dir, true);
    let stream = console.stream().expect("on");
    assert_eq!(console.collector.subscriber_count(), 1);
    drop(stream);
    assert_eq!(console.collector.subscriber_count(), 0);
}

#[test]
fn copy_text_resolves_the_details_of_a_record_off_the_calling_thread() {
    let _serial = crate::test_support::log_capture::stack_serial();
    let dir = tempfile::tempdir().expect("tempdir");
    let console = console(&dir, true);
    let mut record = torchsnap_base::console::Record::new(
        Level::Error,
        torchsnap_base::console::Origin::Host,
        "t",
        "copied record",
    );
    record.details = vec![torchsnap_base::console::Detail::stack(
        Stack::capture_unbudgeted(),
    )];

    let text = futures::executor::block_on(console.copy_text(Arc::new(record)));

    let mut lines = text.lines();
    assert!(lines.next().expect("a line").contains("copied record"));
    assert_eq!(lines.next(), Some("  stack:"));
    assert!(
        text.contains("copy_text_resolves_the_details_of_a_record"),
        "{text}"
    );
}

#[test]
fn detail_texts_resolve_every_detail_of_a_record_in_order() {
    let _serial = crate::test_support::log_capture::stack_serial();
    let dir = tempfile::tempdir().expect("tempdir");
    let console = console(&dir, true);
    let mut record = torchsnap_base::console::Record::new(
        Level::Error,
        torchsnap_base::console::Origin::Host,
        "t",
        "detailed record",
    );
    record.details = vec![
        torchsnap_base::console::Detail::text_named("request", "GET /"),
        torchsnap_base::console::Detail::stack(Stack::capture_unbudgeted()),
    ];

    let texts = futures::executor::block_on(console.detail_texts(Arc::new(record)));

    assert_eq!(texts.len(), 2);
    assert_eq!(&*texts[0], "GET /");
    assert!(
        texts[1].contains("detail_texts_resolve_every_detail"),
        "{}",
        texts[1]
    );
}

#[test]
fn the_sink_keeps_the_stack_of_a_record_as_a_detail() {
    let dir = tempfile::tempdir().expect("tempdir");
    let console = console(&dir, true);
    console.record_log(
        &log::Record::builder()
            .level(log::Level::Error)
            .target("torchsnap_app::app::tray")
            .args(format_args!("tray broke"))
            .build(),
        Some(Stack::capture_unbudgeted()),
    );
    let record = console
        .collector
        .records()
        .into_iter()
        .find(|r| r.message == "tray broke")
        .expect("the record");
    assert_eq!(record.details.len(), 1);
    assert_eq!(record.details[0].name(), "stack");
}

#[test]
fn the_sink_hands_log_records_to_the_collector() {
    let dir = tempfile::tempdir().expect("tempdir");
    let console = console(&dir, true);
    console.record_log(
        &log::Record::builder()
            .level(log::Level::Warn)
            .target("torchsnap_app::app::tray")
            .args(format_args!("tray trouble"))
            .build(),
        None,
    );
    assert!(
        console
            .collector
            .records()
            .iter()
            .any(|r| r.message == "tray trouble")
    );
}

fn store_with(dir: &tempfile::TempDir, enabled: Option<bool>) -> Arc<dyn SettingsStore> {
    let store: Arc<dyn SettingsStore> = Arc::new(
        torchsnap_base::settings::FileSettingsStore::open(
            dir.path().join("settings.json"),
            torchsnap_base::settings::Durability::Synced,
        )
        .expect("opens"),
    );
    if let Some(enabled) = enabled {
        store.set(
            torchsnap_base::settings::console_start::SETTING_KEY,
            serde_json::json!(enabled),
        );
    }
    store
}

#[gpui::test]
fn the_start_step_with_the_setting_on_collects_from_the_first_record(
    cx: &mut gpui::TestAppContext,
) {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = store_with(&dir, Some(true));

    cx.update(|cx| install(dir.path(), store.as_ref(), cx));

    let early = cx.update(|cx| cx.global::<EarlyConsole>().collector.clone());
    early
        .log()
        .write(Level::Error, "app.start", "first step", vec![], None);
    assert!(early.records().iter().any(|r| r.message == "first step"));
    assert!(cx.update(|cx| cx.global::<ConsoleHandle>().0.enabled()));
}

#[gpui::test]
fn the_start_step_with_the_setting_off_or_unset_collects_nothing(cx: &mut gpui::TestAppContext) {
    for stored in [Some(false), None] {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = store_with(&dir, stored);

        cx.update(|cx| install(dir.path(), store.as_ref(), cx));

        let early = cx.update(|cx| cx.global::<EarlyConsole>().collector.clone());
        early
            .log()
            .write(Level::Error, "app.start", "first step", vec![], None);
        assert!(early.is_empty(), "{stored:?}");
        assert!(!cx.update(|cx| cx.global::<ConsoleHandle>().0.enabled()));
    }
}

#[test]
fn clear_empties_the_buffer() {
    let dir = tempfile::tempdir().expect("tempdir");
    let console = console(&dir, true);
    console.clear();
    assert!(console.collector.records().is_empty());
}
