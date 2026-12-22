// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::gid;
use gpui::TestAppContext;

use super::*;
use crate::test_support::maintenance::MaintenanceStores;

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
        by_gadget: vec![
            (gid("app-torchsnap-calculator"), 8),
            (gid("app-torchsnap-bangs"), 4),
        ],
        oldest_event_unix_ms: oldest,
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
            ("app-torchsnap-calculator", "8"),
            ("app-torchsnap-bangs", "4"),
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
        oldest_event_unix_ms: None,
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

fn model(stores: &MaintenanceStores) -> MaintenanceModel {
    MaintenanceModel::with_pool(
        stores.frecency.clone(),
        stores.metadata.clone(),
        BlockingPool::TEST_EXECUTOR,
        || NOW,
    )
}

#[gpui::test]
async fn a_job_the_pool_lost_fails_with_its_sentence_and_the_background_task_text(
    cx: &mut TestAppContext,
) {
    let stores = MaintenanceStores::new();
    stores.add_event("app-torchsnap-calculator", "x", days_ago(1));
    let model = MaintenanceModel::with_pool(
        stores.frecency.clone(),
        stores.metadata.clone(),
        BlockingPool::FAILING,
        || NOW,
    );

    let error = cx
        .update(|cx| model.clear_frecency(cx))
        .await
        .expect_err("the job is lost");

    assert_eq!(error.message, "Could not clear the frecency history");
    assert_eq!(
        error.to_string(),
        "Could not clear the frecency history: a background task failed"
    );
    let lines = cx
        .update(|cx| self::model(&stores).frecency_stats(cx))
        .await
        .expect("the store answers");
    assert_eq!(
        labels(&lines)[0],
        ("Total events", "1"),
        "nothing was cleared"
    );
}

#[gpui::test]
async fn frecency_stats_list_the_busiest_gadget_first_and_age_the_oldest_event(
    cx: &mut TestAppContext,
) {
    let stores = MaintenanceStores::new();
    for (gadget, item, age) in [
        ("app-torchsnap-bangs", "a", 45),
        ("app-torchsnap-calculator", "x", 3),
        ("app-torchsnap-calculator", "y", 2),
    ] {
        stores.add_event(gadget, item, days_ago(age));
    }
    let model = model(&stores);

    let lines = cx
        .update(|cx| model.frecency_stats(cx))
        .await
        .expect("the store answers");

    assert_eq!(
        labels(&lines),
        [
            ("Total events", "3"),
            ("Unique items", "3"),
            ("app-torchsnap-calculator", "2"),
            ("app-torchsnap-bangs", "1"),
            ("Oldest event", "1 month ago"),
        ]
    );
}

#[gpui::test]
async fn gadgets_with_equal_counts_are_listed_by_id(cx: &mut TestAppContext) {
    let stores = MaintenanceStores::new();
    for gadget in ["zeta", "alpha"] {
        stores.add_event(gadget, "item", days_ago(1));
    }
    let model = model(&stores);

    let lines = cx
        .update(|cx| model.frecency_stats(cx))
        .await
        .expect("the store answers");

    let ids: Vec<&str> = labels(&lines)[2..4].iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, ["alpha", "zeta"]);
}

#[gpui::test]
async fn a_broken_frecency_store_fails_the_stats_with_a_sentence_and_its_cause(
    cx: &mut TestAppContext,
) {
    let stores = MaintenanceStores::new();
    stores.break_frecency();
    let model = model(&stores);

    let error = cx
        .update(|cx| model.frecency_stats(cx))
        .await
        .expect_err("the store fails");

    assert_eq!(error.message, "Could not read the frecency statistics");
    assert!(error.cause.is_some(), "the store's error is the cause");
}

#[gpui::test]
async fn clearing_empties_the_frecency_store_and_the_next_stats_show_it(cx: &mut TestAppContext) {
    let stores = MaintenanceStores::new();
    stores.add_event("app-torchsnap-calculator", "x", days_ago(1));
    let model = model(&stores);

    cx.update(|cx| model.clear_frecency(cx))
        .await
        .expect("the store clears");
    let lines = cx
        .update(|cx| model.frecency_stats(cx))
        .await
        .expect("the store answers");

    assert_eq!(
        labels(&lines),
        [("Total events", "0"), ("Unique items", "0")]
    );
}

#[gpui::test]
async fn the_metadata_stats_count_the_domains_and_the_favicon_bytes(cx: &mut TestAppContext) {
    let stores = MaintenanceStores::new();
    stores.add_domains(3);
    stores.add_favicon(2 * 1024 * 1024);
    let model = model(&stores);

    let lines = cx
        .update(|cx| model.website_metadata_stats(cx))
        .await
        .expect("the service answers");

    assert_eq!(
        labels(&lines),
        [("Cached domains", "3"), ("Favicon storage", "2.0 MB")]
    );
}

#[gpui::test]
async fn clearing_the_cache_empties_the_domains_and_the_favicons(cx: &mut TestAppContext) {
    let stores = MaintenanceStores::new();
    stores.add_domains(3);
    stores.add_favicon(1024);
    let model = model(&stores);

    cx.update(|cx| model.clear_website_metadata(cx))
        .await
        .expect("the service clears");
    let lines = cx
        .update(|cx| model.website_metadata_stats(cx))
        .await
        .expect("the service answers");

    assert_eq!(
        labels(&lines),
        [("Cached domains", "0"), ("Favicon storage", "0 B")]
    );
}

#[gpui::test]
async fn a_failing_clear_reports_a_sentence_and_its_cause(cx: &mut TestAppContext) {
    let stores = MaintenanceStores::new();
    stores.break_frecency();
    stores.break_metadata();
    let model = model(&stores);

    let metadata = cx
        .update(|cx| model.clear_website_metadata(cx))
        .await
        .expect_err("the cache fails");
    let frecency = cx
        .update(|cx| model.clear_frecency(cx))
        .await
        .expect_err("the store fails");

    assert_eq!(
        metadata.message,
        "Could not clear the website metadata cache"
    );
    assert!(metadata.cause.is_some());
    assert_eq!(frecency.message, "Could not clear the frecency history");
    assert!(frecency.cause.is_some());
}
