// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;
use torchsnap_core::error::SharedError;

use super::*;
use crate::test_support::maintenance::FakeMaintenance;

const NOW: i64 = 1_800_000_000_000;

fn days_ago(days: i64) -> i64 {
    NOW - days * DAY_MS
}

#[test]
fn ages_are_whole_days_then_whole_months() {
    let cases = [
        (days_ago(0), "today"),
        (NOW - DAY_MS + 1, "today"),
        (days_ago(1), "1 day ago"),
        (NOW - 2 * DAY_MS + 1, "1 day ago"),
        (days_ago(2), "2 days ago"),
        (days_ago(29), "29 days ago"),
        (days_ago(30), "1 month ago"),
        (days_ago(59), "1 month ago"),
        (days_ago(60), "2 months ago"),
        (days_ago(365), "12 months ago"),
    ];
    for (then, expected) in cases {
        assert_eq!(
            format_age(NOW, then),
            expected,
            "{} ms before now",
            NOW - then
        );
    }
}

#[test]
fn an_event_in_the_future_counts_as_today() {
    assert_eq!(format_age(NOW, NOW + 5 * DAY_MS), "today");
}

#[test]
fn byte_counts_use_the_largest_unit_they_reach() {
    let cases = [
        (0, "0 B"),
        (1023, "1023 B"),
        (1024, "1.0 KB"),
        (1536, "1.5 KB"),
        (1024 * 1024 - 1, "1024.0 KB"),
        (1024 * 1024, "1.0 MB"),
        (5 * 1024 * 1024 + 512 * 1024, "5.5 MB"),
        (1024 * 1024 * 1024, "1.0 GB"),
        (3 * 1024 * 1024 * 1024, "3.0 GB"),
    ];
    for (bytes, expected) in cases {
        assert_eq!(format_bytes(bytes), expected, "{bytes} bytes");
    }
}

fn usage(oldest: Option<i64>) -> FrecencyUsage {
    FrecencyUsage {
        total_events: 12,
        unique_items: 5,
        by_gadget: vec![("calculator".to_owned(), 8), ("bangs".to_owned(), 4)],
        oldest_event_ms: oldest,
    }
}

fn labels(lines: &[Line]) -> Vec<(&str, &str)> {
    lines
        .iter()
        .map(|line| (line.label.as_str(), line.value.as_str()))
        .collect()
}

#[test]
fn frecency_rows_list_the_totals_the_gadgets_and_the_oldest_event() {
    let lines = frecency_lines(&usage(Some(days_ago(3))), NOW);
    assert_eq!(
        labels(&lines),
        [
            ("Total events", "12"),
            ("Unique items", "5"),
            ("calculator", "8"),
            ("bangs", "4"),
            ("Oldest event", "3 days ago"),
        ]
    );
}

#[test]
fn an_empty_frecency_store_has_no_oldest_event_row() {
    let empty = FrecencyUsage {
        total_events: 0,
        unique_items: 0,
        by_gadget: Vec::new(),
        oldest_event_ms: None,
    };
    assert_eq!(
        labels(&frecency_lines(&empty, NOW)),
        [("Total events", "0"), ("Unique items", "0")]
    );
}

#[test]
fn metadata_rows_show_the_domains_and_the_favicon_size() {
    let lines = metadata_lines(&MetadataUsage {
        domains: 42,
        favicon_bytes: 2 * 1024 * 1024,
    });
    assert_eq!(
        labels(&lines),
        [("Cached domains", "42"), ("Favicon storage", "2.0 MB")]
    );
}

fn model(fake: &Arc<FakeMaintenance>) -> MaintenanceModel {
    MaintenanceModel::with_pool(fake.clone(), BlockingPool::TestExecutor, || NOW)
}

#[gpui::test]
async fn a_job_the_pool_lost_fails_with_its_sentence_and_the_background_task_text(
    cx: &mut TestAppContext,
) {
    let fake = FakeMaintenance::new();
    let model = MaintenanceModel::with_pool(fake.clone(), BlockingPool::Failing, || NOW);

    let error = cx
        .update(|cx| model.clear_frecency(cx))
        .await
        .expect_err("the job is lost");

    assert_eq!(error.message, "Could not clear the frecency history");
    assert_eq!(
        error.to_string(),
        "Could not clear the frecency history: a background task failed"
    );
    assert!(fake.calls().is_empty());
}

#[gpui::test]
async fn stats_ask_the_port_and_age_the_oldest_event_from_the_clock(cx: &mut TestAppContext) {
    let fake = FakeMaintenance::new();
    fake.set_frecency(Ok(usage(Some(days_ago(45)))));
    let model = model(&fake);

    let lines = cx
        .update(|cx| model.frecency_stats(cx))
        .await
        .expect("the port answers");

    assert_eq!(lines.last(), Some(&line("Oldest event", "1 month ago")));
    assert_eq!(fake.calls(), ["frecency_usage"]);
}

#[gpui::test]
async fn a_failing_port_fails_the_stats_with_its_own_error(cx: &mut TestAppContext) {
    let fake = FakeMaintenance::new();
    fake.set_metadata(Err(PortError::new("The cache is locked")));
    let model = model(&fake);

    let error = cx
        .update(|cx| model.website_metadata_stats(cx))
        .await
        .expect_err("the port fails");

    assert_eq!(error, PortError::new("The cache is locked"));
}

#[gpui::test]
async fn clearing_empties_the_store_and_the_next_stats_show_it(cx: &mut TestAppContext) {
    let fake = FakeMaintenance::new();
    fake.set_frecency(Ok(usage(None)));
    let model = model(&fake);

    cx.update(|cx| model.clear_frecency(cx))
        .await
        .expect("the port clears");
    let lines = cx
        .update(|cx| model.frecency_stats(cx))
        .await
        .expect("the port answers");

    assert_eq!(labels(&lines)[0], ("Total events", "0"));
    assert_eq!(fake.calls(), ["clear_frecency", "frecency_usage"]);
}

#[gpui::test]
async fn a_failing_clear_reports_the_port_error(cx: &mut TestAppContext) {
    let fake = FakeMaintenance::new();
    let failure = PortError::caused_by("Could not clear", SharedError::msg("disk full"));
    fake.fail_clears(failure.clone());
    let model = model(&fake);

    let metadata = cx.update(|cx| model.clear_website_metadata(cx)).await;
    let frecency = cx.update(|cx| model.clear_frecency(cx)).await;

    assert_eq!(metadata, Err(failure.clone()));
    assert_eq!(frecency, Err(failure));
}
