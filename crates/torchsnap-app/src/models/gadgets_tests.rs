// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::gid;
use std::cell::Cell;
use std::rc::Rc;

use gpui::TestAppContext;
use serde_json::json;
use torchsnap_base::error::SharedError;

use super::*;
use crate::ports::settings::SettingsPort;
use crate::test_support::gadgets::{FakeGadgets, bundled, load_failure};
use crate::test_support::settings::FakeSettings;

/// The click on an action's button.
#[expect(
    clippy::disallowed_methods,
    reason = "the test stands in for the user's click"
)]
fn click() -> UserActivation {
    UserActivation::from_user_input(crate::test_support::interaction::stamp())
}

struct Rig {
    gadgets: Arc<FakeGadgets>,
    settings: Entity<SettingsModel>,
    model: Entity<GadgetsModel>,
    notified: Rc<Cell<usize>>,
    _observer: Subscription,
}

fn rig(settings: &[(&'static str, serde_json::Value)], cx: &mut TestAppContext) -> Rig {
    let gadgets = FakeGadgets::new(vec![
        bundled("app-torchsnap-clipboard-manager", "Clipboard"),
        bundled("app-torchsnap-launcher", "App Launcher"),
    ]);
    let store: Arc<dyn SettingsPort> = FakeSettings::new(settings.iter().cloned());
    let port: Arc<dyn GadgetsPort> = gadgets.clone();
    let notified = Rc::new(Cell::new(0));
    let counter = notified.clone();
    cx.update(|cx| {
        let settings =
            cx.new(|cx| SettingsModel::with_pool(store, BlockingPool::TEST_EXECUTOR, cx));
        let model = cx.new(|cx| {
            GadgetsModel::with_pool(port, settings.clone(), BlockingPool::TEST_EXECUTOR, cx)
        });
        let _observer = cx.observe(&model, move |_, _| counter.set(counter.get() + 1));
        Rig {
            gadgets,
            settings,
            model,
            notified,
            _observer,
        }
    })
}

#[gpui::test]
fn the_list_comes_from_the_port(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    let ids = rig.model.read_with(cx, |model, _| {
        model
            .gadgets()
            .iter()
            .map(|gadget| gadget.id.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        ids,
        ["app-torchsnap-clipboard-manager", "app-torchsnap-launcher"]
    );
}

#[gpui::test]
fn enabled_follows_the_settings_key_and_unset_means_on(cx: &mut TestAppContext) {
    let rig = rig(
        &[("enabled.app-torchsnap-clipboard-manager", json!(false))],
        cx,
    );
    let read = |rig: &Rig, cx: &mut TestAppContext| {
        cx.update(|cx| {
            let model = rig.model.read(cx);
            (
                model.is_enabled(&gid("app-torchsnap-clipboard-manager"), cx),
                model.is_enabled(&gid("app-torchsnap-launcher"), cx),
            )
        })
    };
    assert_eq!(read(&rig, cx), (false, true));

    rig.settings.update(cx, |settings, cx| {
        settings.set_raw("enabled.app-torchsnap-clipboard-manager", json!(true), cx);
    });
    cx.run_until_parked();
    assert_eq!(read(&rig, cx), (true, true));
    assert_eq!(rig.notified.get(), 1, "a switch re-renders the gadget list");
}

#[gpui::test]
fn other_settings_do_not_notify(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.settings.update(cx, |settings, cx| {
        settings.set_raw("mascot_mode", json!("off"), cx);
    });
    cx.run_until_parked();
    assert_eq!(rig.notified.get(), 0);
}

#[gpui::test]
fn a_failure_announced_by_the_host_shows(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.gadgets
        .set_failures([("app-torchsnap-clipboard-manager", "the pasteboard is gone")]);
    cx.run_until_parked();
    assert_eq!(
        rig.model.read_with(cx, |model, _| model
            .enable_failure(&gid("app-torchsnap-clipboard-manager"))
            .map(str::to_owned)),
        Some("the pasteboard is gone".to_owned())
    );
}

#[gpui::test]
fn crashed_gadgets_are_named_by_the_list_and_follow_the_hosts_notes(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.gadgets.set_crashes([
        ("app-torchsnap-clipboard-manager", "wasm trap"),
        ("ghost", "gone"),
    ]);
    cx.run_until_parked();

    rig.model.read_with(cx, |model, _| {
        assert_eq!(
            model.crashed_gadgets(),
            [
                (
                    gid("app-torchsnap-clipboard-manager"),
                    "Clipboard".to_owned()
                ),
                (gid("ghost"), "ghost".to_owned()),
            ]
        );
        assert_eq!(
            model.crash(&gid("app-torchsnap-clipboard-manager")),
            Some("wasm trap")
        );
        assert_eq!(model.crash(&gid("app-torchsnap-launcher")), None);
    });

    rig.gadgets.set_crashes([]);
    cx.run_until_parked();
    rig.model
        .read_with(cx, |model, _| assert!(model.crashed_gadgets().is_empty()));
}

#[gpui::test]
fn reported_problems_follow_the_hosts_notes(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.gadgets
        .set_problems([("app-torchsnap-clipboard-manager", "token expired")]);
    cx.run_until_parked();

    rig.model.read_with(cx, |model, _| {
        assert_eq!(
            model.problem(&gid("app-torchsnap-clipboard-manager")),
            Some("token expired")
        );
        assert_eq!(model.problem(&gid("app-torchsnap-launcher")), None);
    });

    rig.gadgets.set_problems([]);
    cx.run_until_parked();
    rig.model.read_with(cx, |model, _| {
        assert_eq!(model.problem(&gid("app-torchsnap-clipboard-manager")), None)
    });
}

#[gpui::test]
fn host_notes_follow_the_hosts_notes_in_kind_order(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.model.read_with(cx, |model, _| {
        assert!(
            model
                .host_notes(&gid("app-torchsnap-clipboard-manager"))
                .is_empty()
        );
    });

    rig.gadgets.set_host_notes([(
        "app-torchsnap-clipboard-manager",
        vec!["pictures are off", "a call ran long"],
    )]);
    cx.run_until_parked();
    rig.model.read_with(cx, |model, _| {
        assert_eq!(
            model.host_notes(&gid("app-torchsnap-clipboard-manager")),
            ["pictures are off", "a call ran long"]
        );
        assert!(model.host_notes(&gid("app-torchsnap-launcher")).is_empty());
    });

    rig.gadgets.set_host_notes([]);
    cx.run_until_parked();
    rig.model.read_with(cx, |model, _| {
        assert!(
            model
                .host_notes(&gid("app-torchsnap-clipboard-manager"))
                .is_empty()
        );
    });
}

#[gpui::test]
fn the_prefixes_of_a_gadget_are_what_the_host_says_it_claims(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.gadgets.set_prefixes(
        "app-torchsnap-clipboard-manager",
        &[("clip:", None), ("!", Some("app-torchsnap-bangs"))],
    );
    cx.run_until_parked();

    rig.model.read_with(cx, |model, _| {
        let claims = model.prefixes(&gid("app-torchsnap-clipboard-manager"));
        assert_eq!(claims.len(), 2);
        assert_eq!(claims[1].prefix, "!");
        assert_eq!(claims[1].lost_to, Some(gid("app-torchsnap-bangs")));
        assert!(model.prefixes(&gid("app-torchsnap-launcher")).is_empty());
    });
}

#[test]
fn the_conflict_text_names_the_gadget_that_owns_the_prefix() {
    assert_eq!(
        prefix_conflict_text("Bangs"),
        "Bangs owns this prefix, so this gadget is not asked for it"
    );
}

#[test]
fn the_problem_text_says_that_the_gadget_reported_it() {
    assert_eq!(
        problem_banner_text("token expired"),
        "The gadget reported a problem: token expired"
    );
}

#[test]
fn the_crash_texts_name_the_gadget_and_send_the_cause_to_the_log() {
    assert_eq!(crash_notice_text("Clipboard"), "Clipboard crashed");
    assert_eq!(
        crash_banner_text("Clipboard"),
        "Clipboard crashed. Details in the log file."
    );
}

#[gpui::test]
fn failed_gadgets_are_named_by_the_list_and_fall_back_to_the_id(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.gadgets.set_failures([
        ("app-torchsnap-clipboard-manager", "broken"),
        ("ghost", "gone"),
    ]);
    cx.run_until_parked();
    assert_eq!(
        rig.model.read_with(cx, |model, _| model.failed_gadgets()),
        [
            (
                gid("app-torchsnap-clipboard-manager"),
                "Clipboard".to_owned()
            ),
            (gid("ghost"), "ghost".to_owned()),
        ]
    );
}

#[gpui::test]
fn the_gadgets_the_loader_skipped_come_from_the_port_and_reading_the_list_again_reads_them_again(
    cx: &mut TestAppContext,
) {
    let rig = rig(&[], cx);
    rig.gadgets
        .set_load_failures(vec![load_failure("Weather", "no such file")]);
    rig.model.update(cx, |model, cx| model.reread_list(cx));
    cx.run_until_parked();
    let skipped: Vec<(String, String)> = rig.model.read_with(cx, |model, _| {
        model
            .load_failures()
            .iter()
            .map(|failure| (failure.name.clone(), failure.reason()))
            .collect()
    });
    assert_eq!(skipped, [("Weather".to_owned(), "no such file".to_owned())]);
}

#[test]
fn a_skipped_gadget_reads_name_could_not_be_loaded_reason() {
    assert_eq!(
        load_failure_text(&load_failure("Weather", "no such file")),
        "Weather could not be loaded: no such file"
    );
}

#[test]
fn a_skipped_gadget_reads_the_root_cause_not_the_loader_steps() {
    let failure = LoadFailure::new(
        "Weather".to_owned(),
        "/gadgets/weather".into(),
        anyhow::anyhow!("manifest.toml is not valid").context("build the bridge"),
    );

    assert_eq!(
        load_failure_text(&failure),
        "Weather could not be loaded: manifest.toml is not valid"
    );
}

#[gpui::test]
fn retrying_shows_for_at_least_600_ms(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.gadgets
        .set_failures([("app-torchsnap-clipboard-manager", "broken")]);
    rig.gadgets
        .script_retry("app-torchsnap-clipboard-manager", Ok(()), None);
    cx.run_until_parked();

    rig.model.update(cx, |model, cx| {
        model.retry_enable(&gid("app-torchsnap-clipboard-manager"), cx)
    });
    let retrying = |cx: &mut TestAppContext| {
        rig.model.read_with(cx, |model, _| {
            model.is_retrying(&gid("app-torchsnap-clipboard-manager"))
        })
    };
    cx.run_until_parked();
    assert!(retrying(cx), "the host answered at once, the label stays");
    assert_eq!(
        rig.gadgets.calls().last().map(String::as_str),
        Some("retry_enable app-torchsnap-clipboard-manager")
    );

    cx.executor()
        .advance_clock(MIN_RETRY_DISPLAY_DURATION - Duration::from_millis(1));
    cx.run_until_parked();
    assert!(retrying(cx));

    cx.executor().advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert!(!retrying(cx));
    assert_eq!(
        rig.model.read_with(cx, |model, _| model
            .enable_failure(&gid("app-torchsnap-clipboard-manager"))
            .map(str::to_owned)),
        None
    );
}

#[gpui::test]
fn a_second_retry_while_one_runs_does_nothing(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.model.update(cx, |model, cx| {
        model.retry_enable(&gid("app-torchsnap-launcher"), cx);
        model.retry_enable(&gid("app-torchsnap-launcher"), cx);
    });
    cx.executor().advance_clock(MIN_RETRY_DISPLAY_DURATION);
    cx.run_until_parked();
    let retries = rig
        .gadgets
        .calls()
        .iter()
        .filter(|call| call.starts_with("retry_enable"))
        .count();
    assert_eq!(retries, 1);
}

#[gpui::test]
fn a_failed_retry_shows_the_hosts_reason(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.gadgets.script_retry(
        "app-torchsnap-clipboard-manager",
        Err(PortError::new("enable failed")),
        Some("still broken"),
    );
    rig.model.update(cx, |model, cx| {
        model.retry_enable(&gid("app-torchsnap-clipboard-manager"), cx)
    });
    cx.executor().advance_clock(MIN_RETRY_DISPLAY_DURATION);
    cx.run_until_parked();
    assert_eq!(
        rig.model.read_with(cx, |model, _| model
            .enable_failure(&gid("app-torchsnap-clipboard-manager"))
            .map(str::to_owned)),
        Some("still broken".to_owned())
    );
}

#[gpui::test]
fn a_failed_retry_without_a_host_reason_shows_the_error(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.gadgets.script_retry(
        "nonexistent",
        Err(PortError::new("unknown gadget source: nonexistent")),
        None,
    );
    rig.model
        .update(cx, |model, cx| model.retry_enable(&gid("nonexistent"), cx));
    cx.executor().advance_clock(MIN_RETRY_DISPLAY_DURATION);
    cx.run_until_parked();
    assert_eq!(
        rig.model.read_with(cx, |model, _| model
            .enable_failure(&gid("nonexistent"))
            .map(str::to_owned)),
        Some("unknown gadget source: nonexistent".to_owned())
    );
}

#[gpui::test]
fn the_error_of_a_retry_joins_the_notice_and_goes_with_the_next_status(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.gadgets.script_retry(
        "nonexistent",
        Err(PortError::new("unknown gadget source: nonexistent")),
        None,
    );
    rig.model
        .update(cx, |model, cx| model.retry_enable(&gid("nonexistent"), cx));
    cx.executor().advance_clock(MIN_RETRY_DISPLAY_DURATION);
    cx.run_until_parked();
    assert_eq!(
        rig.model.read_with(cx, |model, _| model.problem_keys()),
        [start_failure_key(&gid("nonexistent"))]
    );

    rig.gadgets.announce();
    cx.run_until_parked();
    rig.model.read_with(cx, |model, _| {
        assert_eq!(model.enable_failure(&gid("nonexistent")), None);
        assert!(model.problem_keys().is_empty());
    });
}

#[gpui::test]
fn a_retry_whose_job_is_lost_shows_that_a_background_task_failed(cx: &mut TestAppContext) {
    let rig = rig_on(BlockingPool::FAILING, BlockingPool::TEST_EXECUTOR, cx);
    rig.model.update(cx, |model, cx| {
        model.retry_enable(&gid("app-torchsnap-clipboard-manager"), cx)
    });
    cx.executor().advance_clock(MIN_RETRY_DISPLAY_DURATION);
    cx.run_until_parked();
    assert_eq!(
        rig.model.read_with(cx, |model, _| model
            .enable_failure(&gid("app-torchsnap-clipboard-manager"))
            .map(str::to_owned)),
        Some("a background task failed".to_owned())
    );
}

#[gpui::test]
async fn a_stats_call_reaches_the_gadget_and_returns_its_rows(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    let rows = crate::windows::settings::page_view::stats_tree([("Lists", "3")]);
    rig.gadgets
        .script_stats("app-torchsnap-launcher", "settings_stats", Ok(rows.clone()));
    let task = rig.model.read_with(cx, |model, cx| {
        model.stats(&gid("app-torchsnap-launcher"), "settings_stats", cx)
    });
    cx.run_until_parked();
    assert_eq!(task.await, Ok(rows));
    assert_eq!(
        rig.gadgets.calls().last().map(String::as_str),
        Some("stats app-torchsnap-launcher settings_stats")
    );
}

#[gpui::test]
async fn an_action_call_reaches_the_gadget_and_says_that_it_worked(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.gadgets
        .script_action("app-torchsnap-launcher", "settings_refresh", Ok(()));
    let task = rig.model.read_with(cx, |model, cx| {
        model.settings_action(
            &gid("app-torchsnap-launcher"),
            "settings_refresh",
            click(),
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(task.await, Ok(()));
    assert_eq!(
        rig.gadgets.calls().last().map(String::as_str),
        Some("settings_action app-torchsnap-launcher settings_refresh")
    );
}

#[gpui::test]
async fn a_gadget_error_comes_back_as_the_error(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    let failure = PortError::caused_by("The gadget did not answer", SharedError::msg("no network"));
    rig.gadgets.script_action(
        "app-torchsnap-launcher",
        "settings_refresh",
        Err(failure.clone()),
    );
    let task = rig.model.read_with(cx, |model, cx| {
        model.settings_action(
            &gid("app-torchsnap-launcher"),
            "settings_refresh",
            click(),
            cx,
        )
    });
    assert_eq!(task.await, Err(failure));
}

#[gpui::test]
async fn a_call_without_an_answer_fails_after_ten_seconds(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let rig = rig_on(BlockingPool::Core, BlockingPool::TEST_EXECUTOR, cx);
    let (gate, arrivals) = Gate::new();
    rig.gadgets.hold_answers(gate.clone());
    let task = rig.model.read_with(cx, |model, cx| {
        model.settings_action(
            &gid("app-torchsnap-launcher"),
            "settings_refresh",
            click(),
            cx,
        )
    });
    arrivals.wait(1);
    cx.executor()
        .advance_clock(MESSAGE_TIMEOUT - Duration::from_millis(1));
    cx.run_until_parked();
    assert!(!task.is_ready(), "still waiting just before the limit");

    cx.executor().advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert!(task.is_ready(), "the limit is exactly ten seconds");
    assert_eq!(
        task.await,
        Err(PortError::new("The gadget did not answer in time"))
    );
    gate.open();
}

#[gpui::test]
async fn a_stats_call_without_an_answer_fails_after_ten_seconds(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let rig = rig_on(BlockingPool::Core, BlockingPool::TEST_EXECUTOR, cx);
    let (gate, arrivals) = Gate::new();
    rig.gadgets.hold_answers(gate.clone());
    let task = rig.model.read_with(cx, |model, cx| {
        model.stats(&gid("app-torchsnap-launcher"), "settings_stats", cx)
    });
    arrivals.wait(1);
    cx.executor().advance_clock(MESSAGE_TIMEOUT);
    cx.run_until_parked();
    assert!(task.is_ready(), "the limit has passed");
    assert_eq!(
        task.await,
        Err(PortError::new("The gadget did not answer in time"))
    );
    gate.open();
}

#[gpui::test]
async fn a_call_whose_job_is_lost_shows_its_sentence_and_the_error(cx: &mut TestAppContext) {
    let rig = rig_on(BlockingPool::FAILING, BlockingPool::TEST_EXECUTOR, cx);
    let id = gid("app-torchsnap-launcher");
    let (stats, action) = rig.model.read_with(cx, |model, cx| {
        (
            model.stats(&id, "settings_stats", cx),
            model.settings_action(&id, "settings_refresh", click(), cx),
        )
    });
    let lost = "The gadget did not answer: a background task failed";
    assert_eq!(stats.await.expect_err("the job is lost").to_string(), lost);
    assert_eq!(action.await.expect_err("the job is lost").to_string(), lost);
}

#[gpui::test]
fn rereading_the_list_asks_the_port_again(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.model.update(cx, |model, cx| model.reread_list(cx));
    cx.run_until_parked();
    let lists = rig
        .gadgets
        .calls()
        .iter()
        .filter(|call| *call == "list")
        .count();
    assert_eq!(lists, 2);
}

#[gpui::test]
fn the_pump_ends_with_the_model(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    cx.run_until_parked();
    assert_eq!(rig.gadgets.listening(), 1);
    let gadgets = rig.gadgets.clone();
    drop(rig);
    // GPUI releases a dropped entity when it next flushes its effects.
    cx.update(|_| {});
    cx.run_until_parked();
    assert_eq!(gadgets.listening(), 0);
}

fn png(edge: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(edge, edge, image::Rgba([10, 20, 30, 255]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("encoding to memory cannot fail");
    bytes
}

fn icon_image(rig: &Rig, id: &str, pixel_size: u32, cx: &mut TestAppContext) -> Option<(u32, u32)> {
    rig.model
        .update(cx, |model, cx| model.icon_image(&gid(id), pixel_size, cx))
        .map(|image| {
            let size = image.size(0);
            (size.width.0 as u32, size.height.0 as u32)
        })
}

#[gpui::test]
fn an_icon_image_arrives_decoded_after_the_read_and_notifies(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.gadgets
        .script_icon("app-torchsnap-clipboard-manager", png(64));

    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx),
        None
    );
    cx.run_until_parked();

    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx),
        Some((36, 36))
    );
    assert_eq!(rig.notified.get(), 1, "the view draws the image");
    let reads = rig
        .gadgets
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("icon_image"))
        .count();
    assert_eq!(reads, 1, "asking again reads nothing");
}

#[gpui::test]
fn each_pixel_size_is_decoded_on_its_own(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.gadgets
        .script_icon("app-torchsnap-clipboard-manager", png(64));
    icon_image(&rig, "app-torchsnap-clipboard-manager", 16, cx);
    icon_image(&rig, "app-torchsnap-clipboard-manager", 40, cx);
    cx.run_until_parked();
    // The second size waited for the first and is asked for again.
    icon_image(&rig, "app-torchsnap-clipboard-manager", 40, cx);
    cx.run_until_parked();

    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 16, cx),
        Some((16, 16))
    );
    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 40, cx),
        Some((40, 40))
    );
}

#[gpui::test]
fn a_file_that_is_no_image_stays_without_a_picture_and_is_not_read_again(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    rig.gadgets
        .script_icon("app-torchsnap-clipboard-manager", b"not an image".to_vec());
    icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx);
    cx.run_until_parked();

    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx),
        None
    );
    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx),
        None
    );
    let reads = rig
        .gadgets
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("icon_image"))
        .count();
    assert_eq!(reads, 1);
}

#[gpui::test]
fn a_gadget_without_an_icon_file_stays_without_a_picture(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    icon_image(&rig, "app-torchsnap-launcher", 36, cx);
    cx.run_until_parked();
    assert_eq!(icon_image(&rig, "app-torchsnap-launcher", 36, cx), None);
}

// ---------------------------------------------------------
// Icons on the image pool
// ---------------------------------------------------------

use std::time::Duration;

use torchsnap_base::runtime::IMAGE_DECODE_THREAD;
use torchsnap_gadget_services::images::image_pool::{DecodeSource, HUNG_THRESHOLD, MAX_PENDING};

use crate::test_support::gate::{Gate, HANDOVER_TIMEOUT};
use crate::test_support::pools::PrivatePool;

/// A rig whose retries run on `pool` and whose icon reads run on
/// `decode_pool`.
fn rig_on(pool: BlockingPool, decode_pool: BlockingPool, cx: &mut TestAppContext) -> Rig {
    let gadgets = FakeGadgets::new(vec![
        bundled("app-torchsnap-clipboard-manager", "Clipboard"),
        bundled("app-torchsnap-launcher", "App Launcher"),
        bundled("app-torchsnap-bangs", "Bangs"),
    ]);
    let store: Arc<dyn SettingsPort> = FakeSettings::new([]);
    let port: Arc<dyn GadgetsPort> = gadgets.clone();
    let notified = Rc::new(Cell::new(0));
    let counter = notified.clone();
    cx.update(|cx| {
        let settings =
            cx.new(|cx| SettingsModel::with_pool(store, BlockingPool::TEST_EXECUTOR, cx));
        let model =
            cx.new(|cx| GadgetsModel::with_pools(port, settings.clone(), pool, decode_pool, cx));
        let _observer = cx.observe(&model, move |_, _| counter.set(counter.get() + 1));
        Rig {
            gadgets,
            settings,
            model,
            notified,
            _observer,
        }
    })
}

/// `receiver`'s answer, or a panic after ten seconds of the test clock.
async fn within_ten_seconds<T>(
    receiver: futures::channel::oneshot::Receiver<T>,
    cx: &TestAppContext,
) -> T {
    let timer = cx.executor().timer(Duration::from_secs(10));
    match futures::future::select(receiver, timer).await {
        futures::future::Either::Left((Ok(answer), _)) => answer,
        futures::future::Either::Left((Err(_), _)) => panic!("the sender went away"),
        futures::future::Either::Right(((), _)) => panic!("the wait ended without an answer"),
    }
}

/// Resolves at the model's next notification.
fn next_notification(
    rig: &Rig,
    cx: &mut TestAppContext,
) -> futures::channel::oneshot::Receiver<()> {
    let (sender, receiver) = futures::channel::oneshot::channel();
    let mut sender = Some(sender);
    let subscription = cx.update(|cx| {
        cx.observe(&rig.model, move |_, _| {
            if let Some(sender) = sender.take() {
                torchsnap_base::best_effort::discard(sender.send(()), "the test may be over");
            }
        })
    });
    // The test ends with the model; the observation goes with it.
    std::mem::forget(subscription);
    receiver
}

#[gpui::test]
async fn an_icon_read_runs_on_the_image_pool(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let rig = rig_on(BlockingPool::Core, BlockingPool::ImageDecode, cx);
    rig.gadgets
        .script_icon("app-torchsnap-clipboard-manager", png(64));
    let drawn = next_notification(&rig, cx);
    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx),
        None
    );
    within_ten_seconds(drawn, cx).await;

    assert_eq!(
        rig.gadgets.icon_read_threads(),
        vec![Some(IMAGE_DECODE_THREAD.to_owned())]
    );
}

#[gpui::test]
async fn a_queued_icon_read_falls_back_at_the_deadline_and_is_asked_for_again(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let private = PrivatePool::new(2);
    let rig = rig_on(BlockingPool::TEST_EXECUTOR, private.blocking(), cx);
    for id in [
        "app-torchsnap-clipboard-manager",
        "app-torchsnap-launcher",
        "app-torchsnap-bangs",
    ] {
        rig.gadgets.script_icon(id, png(64));
    }
    let (gate, arrivals) = Gate::new();
    rig.gadgets.hold_icon_reads(gate.clone());
    // Deadlines real time cannot reach: the test moves the clock.
    rig.model.update(cx, |model, _| {
        model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
    });
    // Two gadgets hang both threads, the third waits in the queue.
    for id in ["app-torchsnap-clipboard-manager", "app-torchsnap-launcher"] {
        icon_image(&rig, id, 24, cx);
    }
    arrivals.wait(2);
    icon_image(&rig, "app-torchsnap-bangs", 24, cx);

    cx.executor().advance_clock(Duration::from_secs(3601));
    cx.run_until_parked();

    let reads = |rig: &Rig| {
        rig.gadgets
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("icon_image"))
            .count()
    };
    assert_eq!(icon_image(&rig, "app-torchsnap-bangs", 24, cx), None);
    gate.open();
    private.wait_idle();
    // The pool is idle, so a queued read that
    // was not cancelled has run by now.
    assert_eq!(reads(&rig), 2, "the queued read never started");
    let before = rig.notified.get();

    cx.executor().advance_clock(Duration::from_secs(601));
    cx.run_until_parked();

    assert!(rig.notified.get() > before, "the page is told to ask again");
    let arrived = next_notification(&rig, cx);
    assert_eq!(icon_image(&rig, "app-torchsnap-bangs", 24, cx), None);
    within_ten_seconds(arrived, cx).await;
    assert_eq!(
        icon_image(&rig, "app-torchsnap-bangs", 24, cx),
        Some((24, 24)),
        "the new request found the pool free"
    );
}

#[gpui::test]
async fn a_full_image_pool_is_asked_again_after_the_retry_delay(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let private = PrivatePool::new(2);
    let (hold, _held_arrivals) = Gate::new();
    let held: Vec<_> = (0..MAX_PENDING)
        .map(|_| {
            let hold = hold.clone();
            private
                .pool()
                .spawn(move || hold.pass())
                .expect("the pool has room")
        })
        .collect();
    let rig = rig_on(BlockingPool::TEST_EXECUTOR, private.blocking(), cx);
    rig.gadgets
        .script_icon("app-torchsnap-clipboard-manager", png(64));
    rig.model.update(cx, |model, _| {
        model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
    });

    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx),
        None
    );
    cx.run_until_parked();
    assert!(
        rig.gadgets
            .calls()
            .iter()
            .all(|call| !call.starts_with("icon_image")),
        "a refused read never reached the port"
    );

    hold.open();
    for job in held {
        job.await.expect("the held job ends");
    }
    cx.executor().advance_clock(Duration::from_secs(601));
    cx.run_until_parked();
    let arrived = next_notification(&rig, cx);
    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx),
        None
    );
    within_ten_seconds(arrived, cx).await;
    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx),
        Some((36, 36))
    );
}

#[gpui::test]
async fn an_undecodable_icon_is_not_asked_for_again(cx: &mut TestAppContext) {
    let rig = rig_on(BlockingPool::TEST_EXECUTOR, BlockingPool::TEST_EXECUTOR, cx);
    rig.gadgets
        .script_icon("app-torchsnap-clipboard-manager", b"not a picture".to_vec());
    rig.model.update(cx, |model, _| {
        model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
    });
    icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx);
    cx.run_until_parked();

    cx.executor().advance_clock(Duration::from_secs(7200));
    cx.run_until_parked();
    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx),
        None
    );
    cx.run_until_parked();

    let reads = rig
        .gadgets
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("icon_image"))
        .count();
    assert_eq!(reads, 1, "a picture that cannot be decoded is read once");
}

#[gpui::test]
async fn a_decode_that_started_and_did_not_end_is_not_asked_for_again(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let private = PrivatePool::new(2);
    let rig = rig_on(BlockingPool::TEST_EXECUTOR, private.blocking(), cx);
    rig.gadgets
        .script_icon("app-torchsnap-clipboard-manager", png(64));
    let (gate, arrivals) = Gate::new();
    rig.gadgets.hold_icon_reads(gate.clone());
    rig.model.update(cx, |model, _| {
        model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
    });
    icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx);
    arrivals.wait(1);

    cx.executor().advance_clock(Duration::from_secs(3601));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(601));
    cx.run_until_parked();
    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx),
        None
    );
    gate.open();
    // No job is left in the pool: a queued one that was not cancelled has run.
    private.wait_idle();

    let reads = rig
        .gadgets
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("icon_image"))
        .count();
    assert_eq!(
        reads, 1,
        "a picture that hangs its decoder is submitted once"
    );
}

#[gpui::test]
async fn a_panicked_icon_read_is_not_asked_for_again(cx: &mut TestAppContext) {
    let rig = rig_on(BlockingPool::TEST_EXECUTOR, BlockingPool::Core, cx);
    cx.executor().allow_parking();
    rig.gadgets
        .script_icon("app-torchsnap-clipboard-manager", png(64));
    rig.gadgets.panic_on_icon_reads();
    rig.model.update(cx, |model, _| {
        model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
    });
    let failed = next_notification(&rig, cx);
    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx),
        None
    );
    within_ten_seconds(failed, cx).await;

    cx.executor().advance_clock(Duration::from_secs(7200));
    cx.run_until_parked();
    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 36, cx),
        None
    );
    cx.run_until_parked();

    let reads = rig
        .gadgets
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("icon_image"))
        .count();
    assert_eq!(reads, 1, "a read that panics is not repeated");
}

#[gpui::test]
async fn two_sizes_of_one_icon_are_not_submitted_together_and_a_hang_marks_all_sizes(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let private = PrivatePool::new(2);
    let rig = rig_on(BlockingPool::TEST_EXECUTOR, private.blocking(), cx);
    rig.gadgets
        .script_icon("app-torchsnap-clipboard-manager", png(64));
    let (gate, arrivals) = Gate::new();
    rig.gadgets.hold_icon_reads(gate.clone());
    rig.model.update(cx, |model, _| {
        model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
    });

    icon_image(&rig, "app-torchsnap-clipboard-manager", 16, cx);
    icon_image(&rig, "app-torchsnap-clipboard-manager", 20, cx);

    assert_eq!(
        private.pool().pending(),
        1,
        "the same bytes were submitted at two sizes"
    );
    arrivals.wait(1);
    cx.executor().advance_clock(Duration::from_secs(3601));
    cx.run_until_parked();
    assert_eq!(
        icon_image(&rig, "app-torchsnap-clipboard-manager", 20, cx),
        None
    );
    assert_eq!(
        private.pool().pending(),
        1,
        "a hanging icon was submitted again at another size"
    );
    gate.open();
    private.wait_idle();
    let reads = rig
        .gadgets
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("icon_image"))
        .count();
    assert_eq!(reads, 1);
}

/// The pool's only turn is held by one gadget's hung decode and
/// another gadget's icon waits for it. The hung icon's deadline passes
/// first; its waiter has the pool judge its jobs, and the waiting icon
/// gets the turn.
#[gpui::test]
async fn an_icon_queued_behind_a_hung_decode_loads_once_the_hung_ones_deadline_passed(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (private, clock) = PrivatePool::on_manual_clock(1);
    let rig = rig_on(BlockingPool::TEST_EXECUTOR, private.blocking(), cx);
    for id in ["app-torchsnap-clipboard-manager", "app-torchsnap-launcher"] {
        rig.gadgets.script_icon(id, png(64));
    }
    let (hang, hung_arrivals) = Gate::new();
    rig.gadgets
        .hold_icon_reads_of("app-torchsnap-clipboard-manager", hang.clone());
    let (waiting, waiting_arrivals) = Gate::new();
    rig.gadgets
        .hold_icon_reads_of("app-torchsnap-launcher", waiting.clone());
    rig.model.update(cx, |model, _| {
        model.set_icon_timing(Duration::from_secs(10), Duration::from_secs(600));
    });
    icon_image(&rig, "app-torchsnap-clipboard-manager", 24, cx);
    hung_arrivals.wait(1);
    rig.model.update(cx, |model, _| {
        model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
    });
    icon_image(&rig, "app-torchsnap-launcher", 24, cx);

    clock.advance(HUNG_THRESHOLD + Duration::from_secs(1));
    cx.executor().advance_clock(Duration::from_secs(11));
    cx.run_until_parked();

    waiting_arrivals.wait_within(1, HANDOVER_TIMEOUT);
    let drawn = next_notification(&rig, cx);
    waiting.open();
    within_ten_seconds(drawn, cx).await;
    assert_eq!(
        icon_image(&rig, "app-torchsnap-launcher", 24, cx),
        Some((24, 24))
    );
    hang.open();
    private.wait_idle();
}

/// An icon that waited in the queue until its deadline has the pool
/// judge its jobs: the hung decode that held the only turn gives it to
/// the next queued job.
#[gpui::test]
async fn an_icon_that_waited_past_its_deadline_hands_on_the_turn_of_a_hung_decode(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let (private, clock) = PrivatePool::on_manual_clock(1);
    let rig = rig_on(BlockingPool::TEST_EXECUTOR, private.blocking(), cx);
    for id in ["app-torchsnap-clipboard-manager", "app-torchsnap-launcher"] {
        rig.gadgets.script_icon(id, png(64));
    }
    let (hang, hung_arrivals) = Gate::new();
    rig.gadgets
        .hold_icon_reads_of("app-torchsnap-clipboard-manager", hang.clone());
    rig.model.update(cx, |model, _| {
        model.set_icon_timing(Duration::from_secs(3600), Duration::from_secs(600));
    });
    icon_image(&rig, "app-torchsnap-clipboard-manager", 24, cx);
    hung_arrivals.wait(1);
    let (next, next_arrivals) = Gate::new();
    next.open();
    let queued = private
        .pool()
        .spawn_for(DecodeSource::Website("c.example".to_owned()), move || {
            next.pass();
        })
        .expect("the pool has room");
    rig.model.update(cx, |model, _| {
        model.set_icon_timing(Duration::from_secs(10), Duration::from_secs(600));
    });
    icon_image(&rig, "app-torchsnap-launcher", 24, cx);

    clock.advance(HUNG_THRESHOLD + Duration::from_secs(1));
    cx.executor().advance_clock(Duration::from_secs(11));
    cx.run_until_parked();

    next_arrivals.wait_within(1, HANDOVER_TIMEOUT);
    hang.open();
    queued.await.expect("the queued job ends");
    private.wait_idle();
}

#[gpui::test]
fn a_start_under_way_when_the_model_is_built_turns_slow_too(cx: &mut TestAppContext) {
    let rig = rig(&[], cx);
    let id = gid("app-torchsnap-launcher");
    rig.gadgets.set_starting(["app-torchsnap-launcher"]);
    let port: Arc<dyn GadgetsPort> = rig.gadgets.clone();
    let model = cx.new(|cx| {
        GadgetsModel::with_pool(port, rig.settings.clone(), BlockingPool::TEST_EXECUTOR, cx)
    });
    let starting = |cx: &mut TestAppContext| {
        model.read_with(cx, |model, _| {
            (model.is_starting(&id), model.starts_slowly(&id))
        })
    };
    assert_eq!(starting(cx), (true, false));

    cx.executor().advance_clock(SLOW_START);
    cx.run_until_parked();

    assert_eq!(starting(cx), (true, true));
}
