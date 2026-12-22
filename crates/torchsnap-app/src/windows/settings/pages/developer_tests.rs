// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;
use std::path::Path;

use gpui::{ElementId, Modifiers, TestAppContext, VisualTestContext};
use serde_json::json;
use torchsnap_platform::fake::Fake;
use torchsnap_ui::a11y::Role;

use super::*;
use crate::models::settings::QUIET_PERIOD;
use crate::shell::testing::tab_order;
use crate::test_support::settings::{FakeSettings, settings_model};

struct FakeHost(RefCell<Option<PathBuf>>);

impl DeveloperHost for FakeHost {
    fn log_file(&self) -> Option<PathBuf> {
        self.0.borrow().clone()
    }
}

struct Rig {
    fake: Fake,
    settings: Arc<FakeSettings>,
    page: Entity<Developer>,
}

use std::sync::Arc;

/// The page over fakes, with `log_file` as the file the host names.
fn rig<'a>(
    log_file: Option<&Path>,
    stored: &[(&'static str, serde_json::Value)],
    cx: &'a mut TestAppContext,
) -> (Rig, &'a mut VisualTestContext) {
    let fake = Fake::new();
    let platform = fake.platform();
    let settings = FakeSettings::new(stored.iter().cloned());
    let settings_entity = cx.update(|cx| settings_model(settings.clone(), cx));
    let services = Services {
        settings: settings_entity,
        opener: OpenerJobs::on_test_executor(platform.opener),
        host: Rc::new(FakeHost(RefCell::new(log_file.map(Path::to_owned)))),
    };
    let (page, window) = cx.add_window_view(|_, cx| Developer::new(services, cx));
    (
        Rig {
            fake,
            settings,
            page,
        },
        window,
    )
}

impl Rig {
    fn reveals(&self) -> Vec<String> {
        self.fake
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("Opener::reveal_path"))
            .collect()
    }
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(bounds.center(), Modifiers::none());
}

fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(QUIET_PERIOD);
    cx.run_until_parked();
}

#[gpui::test]
fn the_page_has_the_level_the_path_the_button_and_the_three_switches(cx: &mut TestAppContext) {
    let (_rig, cx) = rig(Some(Path::new("/l/torchsnap.log")), &[], cx);
    cx.run_until_parked();

    for selector in [
        "developer-log-level",
        "developer-log-path",
        "developer-show-in-finder",
        "developer-control-api",
        "developer-view-trace",
        "developer-dev-console",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
    }
}

#[gpui::test]
fn the_level_defaults_to_warn_and_shows_a_stored_one(cx: &mut TestAppContext) {
    let (rig, cx) = rig(None, &[], cx);
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| rig.page.read(cx).level(cx)),
        torchsnap_base::settings::keys::FileLevel::Warn
    );

    let (rig, cx) = self::rig(None, &[("log_file.level", json!("trace"))], cx);
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| rig.page.read(cx).level(cx)),
        torchsnap_base::settings::keys::FileLevel::Trace
    );
}

#[gpui::test]
fn choosing_a_level_writes_the_key(cx: &mut TestAppContext) {
    let (rig, cx) = rig(None, &[], cx);
    cx.run_until_parked();

    click(cx, "select-trigger");
    cx.run_until_parked();
    // off, error, warn, info, debug, trace: the fifth.
    click(cx, "select-option-4");
    settle(cx);

    assert_eq!(rig.settings.stored("log_file.level"), Some(json!("debug")));
}

#[gpui::test]
fn the_select_offers_off_first_and_then_the_levels_from_error_to_trace(cx: &mut TestAppContext) {
    let (rig, cx) = rig(None, &[], cx);
    cx.run_until_parked();

    click(cx, "select-trigger");
    cx.run_until_parked();

    for selector in [
        "select-option-0",
        "select-option-1",
        "select-option-2",
        "select-option-3",
        "select-option-4",
        "select-option-5",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
    }
    assert!(cx.debug_bounds("select-option-6").is_none());
    click(cx, "select-option-0");
    settle(cx);
    assert_eq!(
        cx.update(|_, cx| rig.page.read(cx).level(cx)),
        FileLevel::Off
    );
}

#[gpui::test]
fn choosing_off_writes_the_word_off_and_a_stored_off_shows(cx: &mut TestAppContext) {
    let (rig, cx) = rig(None, &[], cx);
    cx.run_until_parked();
    click(cx, "select-trigger");
    cx.run_until_parked();
    click(cx, "select-option-0");
    settle(cx);
    assert_eq!(rig.settings.stored("log_file.level"), Some(json!("off")));

    let (rig, cx) = self::rig(None, &[("log_file.level", json!("off"))], cx);
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| rig.page.read(cx).level(cx)),
        FileLevel::Off
    );
}

#[test]
fn the_description_says_what_off_does() {
    assert!(
        LEVEL_DESCRIPTION.contains("Off writes nothing"),
        "{LEVEL_DESCRIPTION}"
    );
    assert!(
        LEVEL_DESCRIPTION.contains("existing file stays"),
        "{LEVEL_DESCRIPTION}"
    );
}

#[gpui::test]
fn the_control_api_switch_writes_its_key(cx: &mut TestAppContext) {
    let (rig, cx) = rig(None, &[], cx);
    cx.run_until_parked();

    click(cx, "developer-control-api");
    settle(cx);

    assert_eq!(
        rig.settings.stored("control_channel.enabled"),
        Some(json!(true))
    );
}

#[gpui::test]
fn the_view_trace_switch_writes_its_key_while_the_control_api_is_on(cx: &mut TestAppContext) {
    let (rig, cx) = rig(None, &[("control_channel.enabled", json!(true))], cx);
    cx.run_until_parked();

    click(cx, "developer-view-trace");
    settle(cx);

    assert_eq!(
        rig.settings.stored("control_channel.view_trace"),
        Some(json!(true))
    );
}

#[gpui::test]
fn the_view_trace_switch_takes_no_click_while_the_control_api_is_off(cx: &mut TestAppContext) {
    let (rig, cx) = rig(None, &[], cx);
    cx.run_until_parked();

    click(cx, "developer-view-trace");
    settle(cx);

    assert_eq!(rig.settings.stored("control_channel.view_trace"), None);
}

#[gpui::test]
fn turning_the_control_api_off_keeps_the_view_trace_and_disables_its_switch(
    cx: &mut TestAppContext,
) {
    let (rig, cx) = rig(
        None,
        &[
            ("control_channel.enabled", json!(true)),
            ("control_channel.view_trace", json!(true)),
        ],
        cx,
    );
    cx.run_until_parked();

    click(cx, "developer-control-api");
    settle(cx);
    click(cx, "developer-view-trace");
    settle(cx);

    assert_eq!(
        rig.settings.stored("control_channel.enabled"),
        Some(json!(false))
    );
    assert_eq!(
        rig.settings.stored("control_channel.view_trace"),
        Some(json!(true)),
        "the value stays, and the disabled switch did not change it"
    );
}

#[gpui::test]
fn the_console_switch_writes_its_key_and_off_writes_false(cx: &mut TestAppContext) {
    let (rig, cx) = rig(None, &[("dev_console.enabled", json!(true))], cx);
    cx.run_until_parked();

    click(cx, "developer-dev-console");
    settle(cx);

    assert_eq!(
        rig.settings.stored("dev_console.enabled"),
        Some(json!(false))
    );
}

#[gpui::test]
fn a_change_from_elsewhere_reaches_the_switch(cx: &mut TestAppContext) {
    let (rig, cx) = rig(None, &[], cx);
    cx.run_until_parked();
    rig.settings
        .foreign_change("control_channel.enabled", json!(true));
    cx.run_until_parked();

    click(cx, "developer-control-api");
    settle(cx);

    assert_eq!(
        rig.settings.stored("control_channel.enabled"),
        Some(json!(false)),
        "the click turned the shown on state off"
    );
}

#[gpui::test]
fn the_button_shows_the_file_in_finder_when_it_exists(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a temp dir");
    let file = dir.path().join("torchsnap.log");
    std::fs::write(&file, "x\n").expect("a log file");
    let (rig, cx) = rig(Some(&file), &[], cx);
    cx.run_until_parked();

    click(cx, "developer-show-in-finder");
    cx.run_until_parked();

    assert_eq!(
        rig.reveals(),
        [format!("Opener::reveal_path {}", file.display())]
    );
}

#[gpui::test]
fn the_button_shows_the_folder_when_only_it_exists(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a temp dir");
    let logs = dir.path().join("Logs/Torchsnap");
    std::fs::create_dir_all(&logs).expect("the folder");
    let (rig, cx) = rig(Some(&logs.join("torchsnap.log")), &[], cx);
    cx.run_until_parked();

    click(cx, "developer-show-in-finder");
    cx.run_until_parked();

    assert_eq!(
        rig.reveals(),
        [format!("Opener::reveal_path {}", logs.display())]
    );
}

#[gpui::test]
fn the_button_shows_the_nearest_folder_that_exists_on_a_fresh_install(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("a temp dir");
    let (rig, cx) = rig(
        Some(&dir.path().join("Logs/Torchsnap/torchsnap.log")),
        &[],
        cx,
    );
    cx.run_until_parked();

    click(cx, "developer-show-in-finder");
    cx.run_until_parked();

    assert_eq!(
        rig.reveals(),
        [format!("Opener::reveal_path {}", dir.path().display())],
        "the file and its folders are created with the first warning"
    );
}

#[gpui::test]
fn a_build_without_a_log_file_names_no_path_and_the_button_does_nothing(cx: &mut TestAppContext) {
    let (rig, cx) = rig(None, &[], cx);
    cx.run_until_parked();

    click(cx, "developer-show-in-finder");
    cx.run_until_parked();

    assert!(rig.reveals().is_empty());
    assert!(cx.debug_bounds("developer-log-path").is_some());
    assert_eq!(
        cx.update(|_, cx| rig.page.read(cx).path_text()),
        "Debug builds log to stderr and write no file."
    );
}

#[gpui::test]
fn the_path_line_is_a_label_node_that_carries_the_path(cx: &mut TestAppContext) {
    use gpui::{Element, accesskit::Node};

    let path = Path::new("/Users/x/Library/Logs/Torchsnap/torchsnap.log");
    let (rig, cx) = rig(Some(path), &[], cx);
    cx.update(|_, cx| {
        let line = rig.page.read(cx).path_line();
        assert_eq!(Element::a11y_role(&line), Some(Role::Label));
        let mut node = Node::new(Role::Label);
        Element::write_a11y_info(&line, &mut node);
        assert_eq!(node.value(), Some(path.to_str().expect("a UTF-8 path")));
        assert_eq!(
            line.id(),
            Some(&ElementId::from((
                ElementId::from("developer-path"),
                "text"
            )))
        );
    });
}

#[gpui::test]
fn the_path_line_without_a_log_file_is_a_label_node_with_the_note(cx: &mut TestAppContext) {
    use gpui::{Element, accesskit::Node};

    let (rig, cx) = rig(None, &[], cx);
    cx.update(|_, cx| {
        let line = rig.page.read(cx).path_line();
        assert_eq!(Element::a11y_role(&line), Some(Role::Label));
        let mut node = Node::new(Role::Label);
        Element::write_a11y_info(&line, &mut node);
        assert_eq!(
            node.value(),
            Some("Debug builds log to stderr and write no file.")
        );
    });
}

#[gpui::test]
fn the_path_text_is_the_path_of_the_file(cx: &mut TestAppContext) {
    let (rig, cx) = rig(
        Some(Path::new("/Users/x/Library/Logs/Torchsnap/torchsnap.log")),
        &[],
        cx,
    );
    cx.run_until_parked();

    assert_eq!(
        cx.update(|_, cx| rig.page.read(cx).path_text()),
        "/Users/x/Library/Logs/Torchsnap/torchsnap.log"
    );
}

#[gpui::test]
fn tab_visits_the_level_the_button_and_the_two_switches_that_are_enabled(cx: &mut TestAppContext) {
    let (_rig, cx) = rig(Some(Path::new("/l/torchsnap.log")), &[], cx);
    cx.run_until_parked();

    assert_eq!(tab_order(cx, true).len(), 4);
}

#[gpui::test]
fn tab_visits_the_view_trace_switch_while_the_control_api_is_on(cx: &mut TestAppContext) {
    let (_rig, cx) = rig(
        Some(Path::new("/l/torchsnap.log")),
        &[("control_channel.enabled", json!(true))],
        cx,
    );
    cx.run_until_parked();

    assert_eq!(tab_order(cx, true).len(), 5);
}

#[gpui::test]
fn without_a_log_file_the_button_leaves_the_tab_order(cx: &mut TestAppContext) {
    let (_rig, cx) = rig(None, &[], cx);
    cx.run_until_parked();

    assert_eq!(tab_order(cx, true).len(), 3);
}
