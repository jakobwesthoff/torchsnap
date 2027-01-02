// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::gid;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext};
use serde_json::{Value, json};
use torchsnap_gadget_manifest::Manifest;
use torchsnap_platform::Platform as AppPlatform;

use super::*;
use crate::app::app_state::{AppState, Models};
use crate::models::gadgets::{MIN_RETRY_DISPLAY_DURATION, SLOW_START};
use crate::models::launcher_session::LauncherSession;
use crate::ports::PortError;
use crate::shell::registry;
use crate::shell::spec::OpenRequest;
use crate::test_support::gadgets::{FakeGadgets, bundled, gadgets_model};
use crate::test_support::install::{FakeInstall, install_model, pending_gadget, request};
use crate::test_support::settings::{FakeSettings, settings_model};

#[test]
fn row_texts_are_unique_across_rows_and_parts() {
    let ids: Vec<_> = [
        row_text(&gid("calculator"), "name", "Calculator"),
        row_text(&gid("calculator"), "description", "Calculator"),
        row_text(&gid("bangs"), "name", "Calculator"),
        row_text(&gid("calculator"), "group-0", "Network"),
        row_text(&gid("calculator"), "group-0-entry-0", "Network"),
    ]
    .iter()
    .map(|text| text.id().cloned())
    .collect();
    for (i, id) in ids.iter().enumerate() {
        assert!(id.is_some());
        assert!(!ids[i + 1..].contains(id), "text {i} repeats an id");
    }
}

// =========================================================
// Row data
// =========================================================

fn description(id: &str, name: &str, source: GadgetSourceKind) -> GadgetDescription {
    GadgetDescription {
        source,
        ..bundled(id, name)
    }
}

fn row(source: GadgetSourceKind, change: Option<PendingGadget>) -> GadgetRow {
    GadgetRow {
        id: gid("weather"),
        name: "Weather".to_owned(),
        description: String::new(),
        icon: GadgetIcon::Hero("cube".to_owned()),
        source,
        always_on: false,
        version: Some("1.0.0".to_owned()),
        permissions: Vec::new(),
        loaded: true,
        change,
    }
}

fn change(kind: PendingKind, version: Option<&str>, previous: Option<&str>) -> PendingGadget {
    PendingGadget {
        kind,
        name: "Weather".to_owned(),
        description: "Forecasts".to_owned(),
        version: version.map(str::to_owned),
        previous_version: previous.map(str::to_owned),
    }
}

#[test]
fn loaded_gadgets_come_first_in_the_hosts_order_and_installs_follow_by_name() {
    let gadgets = [
        description("zeta", "Zeta", GadgetSourceKind::System),
        description("alpha", "Alpha", GadgetSourceKind::System),
    ];
    let pending = HashMap::from([
        (gid("yarn"), pending_named("Yarn")),
        (gid("bolt"), pending_named("bolt")),
        (gid("alpha"), pending_named("Alpha")),
    ]);

    let rows = rows(&gadgets, &pending);

    let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["zeta", "alpha", "bolt", "yarn"]);
    assert!(rows[0].loaded && rows[0].change.is_none());
    assert!(rows[1].loaded && rows[1].change.is_some());
    assert!(!rows[2].loaded && rows[2].source == GadgetSourceKind::User);
    assert!(matches!(&rows[2].icon, GadgetIcon::Hero(name) if name == "puzzle-piece"));
}

fn pending_named(name: &str) -> PendingGadget {
    PendingGadget {
        name: name.to_owned(),
        ..pending_gadget(PendingKind::Installed)
    }
}

#[test]
fn a_gadget_the_host_does_not_list_has_no_row() {
    // Core drops a gadget without a source kind from the list, so
    // the page has nothing to show for it.
    assert!(rows(&[], &HashMap::new()).is_empty());
}

#[test]
fn a_loaded_row_has_the_running_version_and_a_waiting_install_has_none() {
    let gadgets = [description("zeta", "Zeta", GadgetSourceKind::System)];
    let pending = HashMap::from([(gid("yarn"), pending_named("Yarn"))]);

    let rows = rows(&gadgets, &pending);

    let versions: Vec<Option<&str>> = rows.iter().map(|row| row.version.as_deref()).collect();
    assert_eq!(versions, [Some("1.0.0"), None]);
}

#[test]
fn a_rows_permissions_come_from_its_manifest() {
    let manifest = Manifest::parse(
        r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            api = "0.20"
            [permissions]
            clipboard = true
            "#,
    )
    .expect("the manifest parses");
    let gadget = GadgetDescription {
        permissions: manifest.permissions,
        ..description("weather", "Weather", GadgetSourceKind::User)
    };

    let rows = rows(&[gadget], &HashMap::new());

    assert_eq!(rows[0].permissions.len(), 1);
}

#[test]
fn the_version_is_the_running_one_or_the_change_of_version() {
    let version =
        |change: Option<PendingGadget>| version_text(&row(GadgetSourceKind::User, change));
    assert_eq!(version(None).as_deref(), Some("1.0.0"));
    assert_eq!(
        version(Some(change(
            PendingKind::Replaced,
            Some("2.0.0"),
            Some("1.0.0")
        )))
        .as_deref(),
        Some("1.0.0 → 2.0.0")
    );
    assert_eq!(
        version(Some(change(PendingKind::Uninstalled, None, Some("1.0.0")))).as_deref(),
        Some("1.0.0")
    );
    assert_eq!(
        version(Some(change(PendingKind::Installed, Some("1.0.0"), None))).as_deref(),
        Some("1.0.0")
    );
}

#[test]
fn each_kind_of_change_says_what_the_restart_does() {
    let text = |kind, version| pending_text(&change(kind, version, Some("1.0.0")));
    assert_eq!(
        text(PendingKind::Installed, Some("1.0.0")),
        "Installs on restart"
    );
    assert_eq!(
        text(PendingKind::Replaced, Some("2.0.0")),
        "Updates to 2.0.0 on restart"
    );
    assert_eq!(
        text(PendingKind::Reinstalled, Some("1.0.0")),
        "Reinstalls 1.0.0 on restart"
    );
    assert_eq!(text(PendingKind::Uninstalled, None), "Removed on restart");
}

#[test]
fn a_gadget_that_is_not_running_or_will_not_is_dimmed_and_one_that_is_replaced_is_not() {
    let dimmed = |kind| is_dimmed(&row(GadgetSourceKind::User, Some(change(kind, None, None))));
    assert!(dimmed(PendingKind::Installed));
    assert!(dimmed(PendingKind::Uninstalled));
    assert!(dimmed(PendingKind::Reinstalled));
    assert!(!dimmed(PendingKind::Replaced));
    assert!(!is_dimmed(&row(GadgetSourceKind::User, None)));
}

#[test]
fn the_switch_is_off_limits_until_the_restart_that_installs_or_removes_the_gadget() {
    let disabled =
        |kind| is_switch_disabled(&row(GadgetSourceKind::User, Some(change(kind, None, None))));
    assert!(disabled(PendingKind::Uninstalled));
    assert!(!disabled(PendingKind::Replaced));
    assert!(!is_switch_disabled(&row(GadgetSourceKind::User, None)));
    let unloaded = GadgetRow {
        loaded: false,
        ..row(GadgetSourceKind::User, None)
    };
    assert!(is_switch_disabled(&unloaded));
}

#[test]
fn the_shared_rule_disables_for_an_unloaded_gadget_or_a_removal_only() {
    let removal = change(PendingKind::Uninstalled, None, None);
    let update = change(PendingKind::Replaced, None, None);
    assert!(!switch_disabled(true, None));
    assert!(!switch_disabled(true, Some(&update)));
    assert!(switch_disabled(true, Some(&removal)));
    assert!(switch_disabled(false, None));
}

#[test]
fn the_trailing_slot_holds_uninstall_or_the_source_badge_and_stays_empty_for_a_removal() {
    for kind in [
        PendingKind::Installed,
        PendingKind::Replaced,
        PendingKind::Reinstalled,
    ] {
        let pending = Some(change(kind, None, None));
        assert_eq!(
            trailing(&row(GadgetSourceKind::User, pending)),
            Trailing::Uninstall,
            "{kind:?}"
        );
    }
    let removal = Some(change(PendingKind::Uninstalled, None, None));
    assert_eq!(
        trailing(&row(GadgetSourceKind::User, removal)),
        Trailing::Nothing
    );
    assert_eq!(
        trailing(&row(GadgetSourceKind::User, None)),
        Trailing::Uninstall
    );
    for (kind, badge) in [
        (GadgetSourceKind::System, Trailing::Bundled),
        (GadgetSourceKind::Dev, Trailing::Dev),
    ] {
        assert_eq!(trailing(&row(kind, None)), badge);
        let fixed = GadgetRow {
            always_on: true,
            ..row(kind, None)
        };
        assert_eq!(trailing(&fixed), Trailing::AlwaysOn);
    }
}

#[test]
fn the_permission_line_names_the_groups_and_flags_broad_access() {
    let manifest = Manifest::parse(
        r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            api = "0.20"
            [permissions]
            clipboard = true
            [[permissions.command]]
            binary = "git"
            "#,
    )
    .expect("the manifest parses");
    let items = declared_permission_items(
        manifest.permissions.as_ref(),
        torchsnap_install::review::database_bytes(&manifest),
    );
    let groups = group_permissions(&items, &[], Platform::MacOs);

    assert_eq!(
        permission_summary(&groups),
        PermissionSummary::Groups {
            titles: vec!["Runs programs", "Clipboard"],
            broad: true,
        }
    );
    assert_eq!(permission_summary(&[]), PermissionSummary::None);
}

// =========================================================
// The page in a window
// =========================================================

struct Rig {
    gadgets: Arc<FakeGadgets>,
    install: Arc<FakeInstall>,
    settings: Entity<SettingsModel>,
}

/// The app state over fakes. `gadgets` are the listed ones.
fn app(
    cx: &mut TestAppContext,
    gadgets: Vec<GadgetDescription>,
    queue: Vec<torchsnap_install::InstallRequestView>,
    pending: Vec<(&'static str, PendingGadget)>,
) -> Rig {
    let gadget_fake = FakeGadgets::new(gadgets);
    let install_fake = FakeInstall::new(queue, pending);
    let (gadget_port, install_port) = (gadget_fake.clone(), install_fake.clone());
    let settings = cx.update(|cx| {
        let settings = settings_model(FakeSettings::new([]), cx);
        let gadgets = gadgets_model(gadget_port, settings.clone(), cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let mut state = AppState::new(AppPlatform::unsupported());
        state.models = Some(Models {
            settings: settings.clone(),
            gadgets,
            launcher_session,
        });
        cx.set_global(state);
        let installs = install_model(install_port, cx);
        crate::models::install::provide(installs, cx);
        crate::models::shortcuts::init(crate::test_support::shortcuts::FakeShortcuts::new([]), cx);
        crate::test_support::app::on_test_executor(cx);
        crate::windows::settings::init(cx);
        crate::app::keymap::bind(gpui::OperatingSystem::Mac, cx);
        settings
    });
    Rig {
        gadgets: gadget_fake,
        install: install_fake,
        settings,
    }
}

fn open_gadgets(cx: &mut TestAppContext) -> VisualTestContext {
    let request = OpenRequest::Settings {
        section: Some("gadgets".to_owned()),
    };
    crate::shell::testing::open(request, cx).expect("opens");
    let handle = cx
        .update(|cx| registry::window_handle::<Settings>(cx))
        .expect("the window is open");
    let visual = VisualTestContext::from_window(handle.into(), cx);
    visual.run_until_parked();
    visual
}

fn leak(selector: String) -> &'static str {
    Box::leak(selector.into_boxed_str())
}

fn has(cx: &mut VisualTestContext, kind: &str, id: &str) -> bool {
    cx.debug_bounds(leak(format!("gadget-{kind}-{id}")))
        .is_some()
}

fn click_on(cx: &mut VisualTestContext, kind: &str, id: &str) {
    let bounds = cx
        .debug_bounds(leak(format!("gadget-{kind}-{id}")))
        .expect("the control is on the page");
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn stored(rig: &Rig, cx: &mut VisualTestContext, key: &str) -> Option<Value> {
    rig.settings
        .read_with(cx, |settings, _| settings.get_raw(key).cloned())
}

#[test]
fn the_empty_line_is_a_text_node_below_the_page() {
    use gpui::{Element, accesskit::Node};
    use torchsnap_ui::a11y::Role;

    let line = empty_text();
    assert_eq!(line.text().as_ref(), "No gadgets registered.");
    assert_eq!(Element::a11y_role(&line), Some(Role::Label));
    let mut node = Node::new(Role::Label);
    Element::write_a11y_info(&line, &mut node);
    assert_eq!(node.value(), Some("No gadgets registered."));
    assert_eq!(
        line.id(),
        Some(&ElementId::from((ElementId::from("gadgets-page"), "empty")))
    );
}

#[gpui::test]
fn the_switch_writes_the_enabled_key_and_a_second_press_turns_it_back_on(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![description(
            "calculator",
            "Calculator",
            GadgetSourceKind::System,
        )],
        Vec::new(),
        Vec::new(),
    );
    let mut cx = open_gadgets(cx);

    click_on(&mut cx, "switch", "calculator");
    assert_eq!(
        stored(&rig, &mut cx, "enabled.calculator"),
        Some(json!(false))
    );

    click_on(&mut cx, "switch", "calculator");
    assert_eq!(
        stored(&rig, &mut cx, "enabled.calculator"),
        Some(json!(true))
    );
}

#[gpui::test]
fn the_switch_of_a_gadget_removed_on_restart_does_nothing(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![description("weather", "Weather", GadgetSourceKind::User)],
        Vec::new(),
        vec![("weather", pending_gadget(PendingKind::Uninstalled))],
    );
    let mut cx = open_gadgets(cx);

    click_on(&mut cx, "switch", "weather");

    assert_eq!(stored(&rig, &mut cx, "enabled.weather"), None);
}

#[gpui::test]
fn a_user_gadget_has_uninstall_and_pressing_it_asks_the_port(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![description("weather", "Weather", GadgetSourceKind::User)],
        Vec::new(),
        Vec::new(),
    );
    let mut cx = open_gadgets(cx);
    assert!(has(&mut cx, "uninstall", "weather"));

    click_on(&mut cx, "uninstall", "weather");

    assert_eq!(rig.install.calls(), ["uninstall weather"]);
}

#[gpui::test]
fn a_gadget_with_a_pending_replace_still_has_uninstall(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![description("weather", "Weather", GadgetSourceKind::User)],
        Vec::new(),
        vec![("weather", pending_gadget(PendingKind::Replaced))],
    );
    let mut cx = open_gadgets(cx);
    assert!(has(&mut cx, "uninstall", "weather"));

    click_on(&mut cx, "uninstall", "weather");

    assert_eq!(rig.install.calls(), ["uninstall weather"]);
}

#[gpui::test]
fn a_gadget_removed_on_restart_has_no_button(cx: &mut TestAppContext) {
    app(
        cx,
        vec![description("weather", "Weather", GadgetSourceKind::User)],
        Vec::new(),
        vec![("weather", pending_gadget(PendingKind::Uninstalled))],
    );
    let mut cx = open_gadgets(cx);

    assert!(has(&mut cx, "switch", "weather"));
    assert!(!has(&mut cx, "uninstall", "weather"));
}

#[gpui::test]
fn gadgets_that_cannot_be_removed_have_a_badge_and_no_button(cx: &mut TestAppContext) {
    app(
        cx,
        vec![
            description("clipboard-manager", "Clipboard", GadgetSourceKind::System),
            description("calculator", "Calculator", GadgetSourceKind::Dev),
        ],
        Vec::new(),
        Vec::new(),
    );
    let mut cx = open_gadgets(cx);
    assert!(has(&mut cx, "badge-Bundled", "clipboard-manager"));
    assert!(has(&mut cx, "badge-Dev", "calculator"));
    for id in ["clipboard-manager", "calculator"] {
        assert!(has(&mut cx, "switch", id));
        assert!(!has(&mut cx, "uninstall", id));
    }
}

#[gpui::test]
fn an_install_waiting_for_the_restart_gets_a_row_without_a_working_switch(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        Vec::new(),
        Vec::new(),
        vec![("forecast", pending_gadget(PendingKind::Installed))],
    );
    let mut cx = open_gadgets(cx);
    assert!(has(&mut cx, "uninstall", "forecast"));

    click_on(&mut cx, "switch", "forecast");

    assert_eq!(stored(&rig, &mut cx, "enabled.forecast"), None);
}

#[gpui::test]
fn an_install_during_the_session_adds_its_row_at_once(cx: &mut TestAppContext) {
    let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
    let mut cx_window = open_gadgets(cx);
    assert!(!has(&mut cx_window, "uninstall", "forecast"));

    rig.install
        .set_pending([("forecast", pending_gadget(PendingKind::Installed))]);
    cx_window.run_until_parked();

    assert!(has(&mut cx_window, "uninstall", "forecast"));
}

#[gpui::test]
fn a_gadget_that_failed_to_start_shows_a_card_whose_retry_starts_it_again(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![description(
            "calculator",
            "Calculator",
            GadgetSourceKind::System,
        )],
        Vec::new(),
        Vec::new(),
    );
    rig.gadgets.set_failures([("calculator", "no memory")]);
    let mut cx = open_gadgets(cx);
    assert!(
        cx.debug_bounds("banner-action").is_some(),
        "the card shows Retry"
    );

    let retry = cx.debug_bounds("banner-action").expect("Retry");
    cx.simulate_click(retry.center(), Modifiers::none());
    cx.run_until_parked();

    assert!(
        rig.gadgets
            .calls()
            .contains(&"retry_enable calculator".to_owned())
    );
    assert!(
        cx.debug_bounds("banner-action").is_none(),
        "Retrying... has no button"
    );
    cx.executor().advance_clock(MIN_RETRY_DISPLAY_DURATION);
    cx.run_until_parked();
    assert!(cx.debug_bounds("banner-action").is_some());
}

#[gpui::test]
fn retrying_stays_while_the_host_has_cleared_the_failure_of_the_running_start(
    cx: &mut TestAppContext,
) {
    let rig = app(
        cx,
        vec![description(
            "calculator",
            "Calculator",
            GadgetSourceKind::System,
        )],
        Vec::new(),
        Vec::new(),
    );
    rig.gadgets.set_failures([("calculator", "no memory")]);
    rig.gadgets.script_retry("calculator", Ok(()), None);
    let mut cx = open_gadgets(cx);

    let retry = cx.debug_bounds("banner-action").expect("Retry");
    cx.simulate_click(retry.center(), Modifiers::none());
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("start-failure-calculator").is_some(),
        "Retrying... shows"
    );

    cx.executor().advance_clock(MIN_RETRY_DISPLAY_DURATION);
    cx.run_until_parked();
    assert!(cx.debug_bounds("start-failure-calculator").is_none());
}

#[gpui::test]
fn each_gadget_the_loader_skipped_gets_a_card_and_a_clean_start_gets_none(cx: &mut TestAppContext) {
    use crate::test_support::gadgets::load_failure;
    let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
    let mut cx_window = open_gadgets(cx);
    assert!(cx_window.debug_bounds("gadget-load-failure-0").is_none());

    rig.gadgets.set_load_failures(vec![
        load_failure("Weather", "manifest.toml is not valid"),
        load_failure("notes.tsgadget", "not a zip archive"),
    ]);
    cx_window.update(|_, cx| crate::test_support::gadgets::reread_list(cx));
    cx_window.run_until_parked();

    assert!(cx_window.debug_bounds("gadget-load-failure-0").is_some());
    assert!(cx_window.debug_bounds("gadget-load-failure-1").is_some());
    assert!(cx_window.debug_bounds("gadget-load-failure-2").is_none());
}

/// Announces the failures the fake host reports, the way a start that
/// skipped gadgets does.
fn fail_to_load(
    rig: &Rig,
    cx: &mut VisualTestContext,
    failures: Vec<torchsnap_gadget_host::LoadFailure>,
) {
    rig.gadgets.set_load_failures(failures);
    cx.update(|_, cx| crate::test_support::gadgets::reread_list(cx));
    cx.run_until_parked();
}

#[gpui::test]
fn the_banner_of_a_failed_load_in_the_gadgets_directory_uninstalls_it(cx: &mut TestAppContext) {
    use crate::test_support::gadgets::load_failure_at;
    use crate::test_support::install::unloaded_archive;
    let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
    let mut cx = open_gadgets(cx);
    let path = unloaded_archive("weather");

    fail_to_load(
        &rig,
        &mut cx,
        vec![load_failure_at("Weather", &path, "version is no semver")],
    );

    let button = cx
        .debug_bounds("load-failure-uninstall-action")
        .expect("the banner offers Uninstall");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        rig.install.calls(),
        ["uninstall-unloaded /data/gadgets/weather.torchsnap"]
    );
}

#[gpui::test]
fn a_double_click_on_the_uninstall_of_a_failed_load_makes_one_call(cx: &mut TestAppContext) {
    use crate::test_support::gadgets::load_failure_at;
    use crate::test_support::install::unloaded_archive;
    let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
    let mut cx = open_gadgets(cx);
    fail_to_load(
        &rig,
        &mut cx,
        vec![load_failure_at(
            "Weather",
            &unloaded_archive("weather"),
            "version is no semver",
        )],
    );
    let button = cx
        .debug_bounds("load-failure-uninstall-action")
        .expect("the banner offers Uninstall");

    cx.simulate_click(button.center(), Modifiers::none());
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();

    // The restart bar that the first click brings in takes the place
    // of the banner, so the second click may land on its button.
    let uninstalls = rig
        .install
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("uninstall-unloaded"))
        .count();
    assert_eq!(uninstalls, 1);
}

#[gpui::test]
fn the_banner_of_a_failure_that_is_no_archive_of_the_gadgets_directory_offers_no_uninstall(
    cx: &mut TestAppContext,
) {
    use crate::test_support::gadgets::load_failure_at;
    use std::path::Path;
    let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
    let mut cx = open_gadgets(cx);

    fail_to_load(
        &rig,
        &mut cx,
        vec![
            load_failure_at(
                "Elsewhere",
                Path::new("/elsewhere/gadgets/weather.torchsnap"),
                "not valid",
            ),
            load_failure_at(
                "Directory form",
                Path::new("/data/gadgets/weather"),
                "not valid",
            ),
            load_failure_at(
                "Backup",
                Path::new("/data/gadgets/.weather.torchsnap.prev"),
                "not valid",
            ),
        ],
    );

    for index in 0..3 {
        assert!(
            cx.debug_bounds(leak(format!("gadget-load-failure-{index}")))
                .is_some(),
            "banner {index}"
        );
    }
    assert!(cx.debug_bounds("load-failure-uninstall-action").is_none());
}

#[gpui::test]
fn the_banner_of_a_failed_load_whose_id_a_loaded_gadget_has_offers_no_uninstall(
    cx: &mut TestAppContext,
) {
    use crate::test_support::gadgets::load_failure_at;
    use crate::test_support::install::unloaded_archive;
    let rig = app(
        cx,
        vec![description("weather", "Weather", GadgetSourceKind::User)],
        Vec::new(),
        Vec::new(),
    );
    let mut cx = open_gadgets(cx);

    fail_to_load(
        &rig,
        &mut cx,
        vec![load_failure_at(
            "Weather",
            &unloaded_archive("weather"),
            "the name is taken",
        )],
    );

    assert!(cx.debug_bounds("gadget-load-failure-0").is_some());
    assert!(cx.debug_bounds("load-failure-uninstall-action").is_none());
}

#[gpui::test]
fn a_failed_load_removed_on_restart_gives_its_banner_to_a_row(cx: &mut TestAppContext) {
    use crate::test_support::gadgets::load_failure_at;
    use crate::test_support::install::unloaded_archive;
    let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
    let mut cx = open_gadgets(cx);
    fail_to_load(
        &rig,
        &mut cx,
        vec![load_failure_at(
            "Weather",
            &unloaded_archive("weather"),
            "version is no semver",
        )],
    );
    assert!(cx.debug_bounds("gadget-load-failure-0").is_some());

    rig.install
        .set_pending([("weather", pending_gadget(PendingKind::Uninstalled))]);
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("gadget-load-failure-0").is_none(),
        "the row stands in for the banner"
    );
    assert!(!has(&mut cx, "uninstall", "weather"));

    rig.install.set_pending([]);
    cx.run_until_parked();

    assert!(cx.debug_bounds("gadget-load-failure-0").is_some());
    assert!(cx.debug_bounds("load-failure-uninstall-action").is_some());
}

#[gpui::test]
fn a_switched_off_gadget_shows_no_failure_card(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![description(
            "calculator",
            "Calculator",
            GadgetSourceKind::System,
        )],
        Vec::new(),
        Vec::new(),
    );
    rig.gadgets.set_failures([("calculator", "no memory")]);
    let mut cx = open_gadgets(cx);

    click_on(&mut cx, "switch", "calculator");

    assert!(cx.debug_bounds("banner-action").is_none());
}

#[gpui::test]
fn a_crashed_gadget_shows_its_cause_with_a_retry_until_it_is_turned_off(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![description(
            "calculator",
            "Calculator",
            GadgetSourceKind::System,
        )],
        Vec::new(),
        Vec::new(),
    );
    rig.gadgets.set_crashes([("calculator", "wasm trap")]);
    let mut cx = open_gadgets(cx);

    assert!(cx.debug_bounds("crash-calculator").is_some());
    assert!(cx.debug_bounds("banner-action").is_some(), "Retry");

    click_on(&mut cx, "switch", "calculator");

    assert!(cx.debug_bounds("crash-calculator").is_none());
}

/// Opens Settings on one crashed gadget whose uninstall waits for a restart,
/// and expects no action beside the restart bar's "Restart now".
fn assert_crash_card_without_retry(cx: &mut TestAppContext, described: GadgetDescription) {
    let rig = app(
        cx,
        vec![described],
        Vec::new(),
        vec![("weather", pending_gadget(PendingKind::Uninstalled))],
    );
    rig.gadgets.set_crashes([("weather", "wasm trap")]);
    let mut cx = open_gadgets(cx);

    assert!(cx.debug_bounds("crash-weather").is_some());
    let action = cx.debug_bounds("banner-action").expect("Restart now");
    let bar = cx.debug_bounds("restart-bar").expect("the restart bar");
    assert!(
        bar.contains(&action.center()),
        "the only action is the bar's"
    );
}

#[gpui::test]
fn a_crashed_gadget_removed_on_restart_offers_no_retry(cx: &mut TestAppContext) {
    assert_crash_card_without_retry(
        cx,
        description("weather", "Weather", GadgetSourceKind::User),
    );
}

#[gpui::test]
fn a_crashed_always_on_gadget_removed_on_restart_offers_no_retry(cx: &mut TestAppContext) {
    assert_crash_card_without_retry(cx, always_on("weather", "Weather"));
}

/// A gadget the user can't turn off.
fn always_on(id: &str, name: &str) -> GadgetDescription {
    GadgetDescription {
        always_on: true,
        ..description(id, name, GadgetSourceKind::System)
    }
}

#[gpui::test]
fn a_gadget_that_is_always_on_has_a_badge_and_no_switch(cx: &mut TestAppContext) {
    app(
        cx,
        vec![always_on("commands", "Torchsnap Commands")],
        Vec::new(),
        Vec::new(),
    );
    let mut cx = open_gadgets(cx);

    assert!(has(&mut cx, "always-on", "commands"));
    assert!(!has(&mut cx, "switch", "commands"));
    assert!(!has(&mut cx, "uninstall", "commands"));
}

#[gpui::test]
fn the_card_of_a_crashed_gadget_that_is_always_on_retries_it(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![always_on("commands", "Torchsnap Commands")],
        Vec::new(),
        Vec::new(),
    );
    rig.gadgets.set_crashes([("commands", "wasm trap")]);
    rig.gadgets.script_retry("commands", Ok(()), None);
    let mut cx = open_gadgets(cx);
    let before = stored(&rig, &mut cx, "enabled.commands");
    assert!(cx.debug_bounds("crash-commands").is_some());

    let retry = cx.debug_bounds("banner-action").expect("Retry");
    cx.simulate_click(retry.center(), Modifiers::none());
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("start-failure-commands").is_some(),
        "Retrying..."
    );
    assert!(cx.debug_bounds("banner-action").is_none());
    assert!(
        rig.gadgets
            .calls()
            .contains(&"retry_enable commands".to_owned())
    );
    assert_eq!(stored(&rig, &mut cx, "enabled.commands"), before);

    cx.executor().advance_clock(MIN_RETRY_DISPLAY_DURATION);
    cx.run_until_parked();
    assert!(cx.debug_bounds("start-failure-commands").is_none());
    assert!(cx.debug_bounds("crash-commands").is_none());
}

#[gpui::test]
fn retrying_replaces_the_crash_card_before_the_host_has_answered(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![always_on("commands", "Torchsnap Commands")],
        Vec::new(),
        Vec::new(),
    );
    // Without a scripted retry the status keeps the crash, as before the
    // host's first answer.
    rig.gadgets.set_crashes([("commands", "wasm trap")]);
    let mut cx = open_gadgets(cx);

    let retry = cx.debug_bounds("banner-action").expect("Retry");
    cx.simulate_click(retry.center(), Modifiers::none());
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("start-failure-commands").is_some(),
        "Retrying..."
    );
    assert!(cx.debug_bounds("crash-commands").is_none());
    assert!(cx.debug_bounds("banner-action").is_none());
}

#[gpui::test]
fn a_gadget_that_reported_a_problem_shows_a_card_without_retry(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![description(
            "calculator",
            "Calculator",
            GadgetSourceKind::System,
        )],
        Vec::new(),
        Vec::new(),
    );
    let mut cx = open_gadgets(cx);
    assert!(cx.debug_bounds("problem-calculator").is_none());

    rig.gadgets
        .set_problems([("calculator", "the token expired")]);
    cx.run_until_parked();

    assert!(cx.debug_bounds("problem-calculator").is_some());
    assert!(cx.debug_bounds("banner-action").is_none());
    rig.gadgets.set_problems([]);
    cx.run_until_parked();
    assert!(cx.debug_bounds("problem-calculator").is_none());
}

#[gpui::test]
fn host_notes_show_one_card_each_on_a_running_gadget(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![description(
            "calculator",
            "Calculator",
            GadgetSourceKind::System,
        )],
        Vec::new(),
        Vec::new(),
    );
    let mut cx = open_gadgets(cx);
    assert!(cx.debug_bounds("host-note-calculator-0").is_none());

    rig.gadgets.set_host_notes([(
        "calculator",
        vec!["pictures are not allowed", "a call took too long"],
    )]);
    cx.run_until_parked();

    assert!(cx.debug_bounds("host-note-calculator-0").is_some());
    assert!(cx.debug_bounds("host-note-calculator-1").is_some());
    assert!(cx.debug_bounds("host-note-calculator-2").is_none());
    assert!(cx.debug_bounds("banner-action").is_none());
    rig.gadgets.set_host_notes([]);
    cx.run_until_parked();
    assert!(cx.debug_bounds("host-note-calculator-0").is_none());
}

#[gpui::test]
fn host_notes_stay_on_a_gadget_that_is_turned_off(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![description(
            "calculator",
            "Calculator",
            GadgetSourceKind::System,
        )],
        Vec::new(),
        Vec::new(),
    );
    rig.gadgets
        .set_host_notes([("calculator", vec!["the SQL worker gave up"])]);
    let mut cx = open_gadgets(cx);

    click_on(&mut cx, "switch", "calculator");

    assert!(cx.debug_bounds("host-note-calculator-0").is_some());
}

#[gpui::test]
fn host_notes_show_beside_the_cause_of_a_crash(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![description(
            "calculator",
            "Calculator",
            GadgetSourceKind::System,
        )],
        Vec::new(),
        Vec::new(),
    );
    rig.gadgets.set_crashes([("calculator", "wasm trap")]);
    rig.gadgets
        .set_host_notes([("calculator", vec!["the SQL worker gave up"])]);
    let mut cx = open_gadgets(cx);

    assert!(cx.debug_bounds("crash-calculator").is_some());
    assert!(cx.debug_bounds("host-note-calculator-0").is_some());
}

#[gpui::test]
fn host_notes_show_beside_a_start_failure_and_a_problem(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![description(
            "calculator",
            "Calculator",
            GadgetSourceKind::System,
        )],
        Vec::new(),
        Vec::new(),
    );
    rig.gadgets.set_failures([("calculator", "no memory")]);
    rig.gadgets
        .set_problems([("calculator", "the token expired")]);
    rig.gadgets
        .set_host_notes([("calculator", vec!["a call took too long"])]);
    let mut cx = open_gadgets(cx);

    assert!(cx.debug_bounds("host-note-calculator-0").is_some());
    assert!(cx.debug_bounds("problem-calculator").is_some());
}

#[gpui::test]
fn the_card_of_a_gadget_removed_on_restart_offers_no_retry(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![description("weather", "Weather", GadgetSourceKind::User)],
        Vec::new(),
        vec![("weather", pending_gadget(PendingKind::Uninstalled))],
    );
    rig.gadgets.set_failures([("weather", "boom")]);
    let mut cx = open_gadgets(cx);

    // The restart bar has a "Restart now" action of its own; the
    // failure card must not add a Retry beside it.
    let action = cx.debug_bounds("banner-action").expect("Restart now");
    let bar = cx.debug_bounds("restart-bar").expect("the restart bar");
    assert!(
        bar.contains(&action.center()),
        "the only action is the bar's"
    );
}

#[gpui::test]
fn a_failed_uninstall_shows_its_reason_until_dismissed(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![description("weather", "Weather", GadgetSourceKind::User)],
        Vec::new(),
        Vec::new(),
    );
    rig.install.script_failure(
        "uninstall",
        PortError::new("The gadget was not uninstalled"),
    );
    let mut cx = open_gadgets(cx);
    assert!(cx.debug_bounds("banner-dismiss").is_none());

    click_on(&mut cx, "uninstall", "weather");
    assert!(cx.debug_bounds("banner-dismiss").is_some());

    let dismiss = cx.debug_bounds("banner-dismiss").expect("Dismiss");
    cx.simulate_click(dismiss.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("banner-dismiss").is_none());
}

// =========================================================
// The install queue and the window
// =========================================================

fn current_page(cx: &mut VisualTestContext) -> String {
    let handle = cx
        .update(|_, cx| registry::window_handle::<Settings>(cx))
        .expect("the window is open");
    handle
        .read_with(cx, |settings, cx| settings.destination(cx).id().to_owned())
        .expect("the window is open")
}

#[gpui::test]
fn a_request_arriving_brings_the_open_window_to_the_gadgets_page(cx: &mut TestAppContext) {
    let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
    let request_open = OpenRequest::Settings { section: None };
    crate::shell::testing::open(request_open, cx).expect("opens");
    let handle = cx
        .update(|cx| registry::window_handle::<Settings>(cx))
        .expect("open");
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    window.run_until_parked();
    assert_eq!(current_page(&mut window), "general");

    rig.install.set_queue(vec![request("r1")]);
    window.run_until_parked();

    assert_eq!(current_page(&mut window), "gadgets");
}

#[gpui::test]
fn a_later_request_does_not_pull_the_user_back(cx: &mut TestAppContext) {
    let rig = app(cx, Vec::new(), Vec::new(), Vec::new());
    let request_open = OpenRequest::Settings { section: None };
    crate::shell::testing::open(request_open, cx).expect("opens");
    let handle = cx
        .update(|cx| registry::window_handle::<Settings>(cx))
        .expect("open");
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    rig.install.set_queue(vec![request("r1")]);
    window.run_until_parked();
    handle
        .update(&mut window, |settings, _, cx| {
            settings.select(crate::windows::settings::Destination::General, cx);
        })
        .expect("open");

    rig.install.set_queue(vec![request("r1"), request("r2")]);
    window.run_until_parked();

    assert_eq!(current_page(&mut window), "general");
}

#[gpui::test]
fn a_window_that_opens_while_requests_wait_starts_on_the_gadgets_page(cx: &mut TestAppContext) {
    app(cx, Vec::new(), vec![request("r1")], Vec::new());
    let request_open = OpenRequest::Settings { section: None };
    crate::shell::testing::open(request_open, cx).expect("opens");
    let handle = cx
        .update(|cx| registry::window_handle::<Settings>(cx))
        .expect("open");
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    window.run_until_parked();

    assert_eq!(current_page(&mut window), "gadgets");
}

/// A gadget whose one command rule has a folder and a timeout bound,
/// so its entry has two lines under the program.
fn gadget_with_a_bounded_command() -> GadgetDescription {
    let manifest = Manifest::parse(
        r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            api = "0.20"
            [[permissions.command]]
            binary = "git"
            cwd = "${home}/projects"
            timeout-ms-max = 60000
            "#,
    )
    .expect("the manifest parses");
    GadgetDescription {
        permissions: manifest.permissions,
        ..description("weather", "Weather", GadgetSourceKind::User)
    }
}

#[gpui::test]
fn an_opened_card_draws_the_lines_under_each_program(cx: &mut TestAppContext) {
    app(
        cx,
        vec![gadget_with_a_bounded_command()],
        Vec::new(),
        Vec::new(),
    );
    let mut cx = open_gadgets(cx);
    let line = |index: usize| leak(format!("gadget-permission-line-weather-0-0-{index}"));
    assert!(cx.debug_bounds(line(0)).is_none(), "the card starts closed");

    let header = cx
        .debug_bounds("disclosure-header")
        .expect("the permissions header is drawn");
    cx.simulate_click(header.center(), Modifiers::none());
    cx.run_until_parked();

    assert!(cx.debug_bounds(line(0)).is_some(), "the folder line");
    assert!(cx.debug_bounds(line(1)).is_some(), "the limits line");
    assert!(cx.debug_bounds(line(2)).is_none(), "no third line");
}

#[gpui::test]
fn a_permission_list_the_scene_asks_for_starts_open_and_the_others_stay_closed(
    cx: &mut TestAppContext,
) {
    let gadget = |id: &str, name: &str| GadgetDescription {
        permissions: gadget_with_a_bounded_command().permissions,
        ..description(id, name, GadgetSourceKind::User)
    };
    app(
        cx,
        vec![gadget("alpha", "Alpha"), gadget("beta", "Beta")],
        Vec::new(),
        Vec::new(),
    );
    cx.update(|cx| cx.set_global(StartOpenPermissions(HashSet::from([gid("beta")]))));
    let mut cx = open_gadgets(cx);
    let line = |id: &str| leak(format!("gadget-permission-line-{id}-0-0-0"));

    assert!(
        cx.debug_bounds(line("alpha")).is_none(),
        "alpha stays closed"
    );
    assert!(cx.debug_bounds(line("beta")).is_some(), "beta starts open");
}

// =========================================================
// Window contract
// =========================================================

fn user_gadget_with_a_permission() -> GadgetDescription {
    let manifest = Manifest::parse(
        r#"
            [gadget]
            id = "weather"
            name = "Weather"
            description = "Forecasts"
            version = "1.0.0"
            wasm = "gadget.wasm"
            icon = "heroicons:beaker"
            api = "0.20"
            [permissions]
            clipboard = true
            "#,
    )
    .expect("the manifest parses");
    GadgetDescription {
        permissions: manifest.permissions,
        ..description("weather", "Weather", GadgetSourceKind::User)
    }
}

#[gpui::test]
fn the_page_releases_the_window_after_close(cx: &mut TestAppContext) {
    app(
        cx,
        vec![user_gadget_with_a_permission()],
        Vec::new(),
        vec![("forecast", pending_gadget(PendingKind::Installed))],
    );
    crate::shell::testing::assert_released_after_close::<Settings>(
        OpenRequest::Settings {
            section: Some("gadgets".to_owned()),
        },
        cx,
        || {},
    );
}

#[gpui::test]
fn tab_walks_the_rows_controls_and_shift_tab_walks_back(cx: &mut TestAppContext) {
    app(
        cx,
        vec![user_gadget_with_a_permission()],
        Vec::new(),
        Vec::new(),
    );
    let mut cx = open_gadgets(cx);

    let forward = crate::shell::testing::tab_order(&mut cx, true);
    let mut backward = crate::shell::testing::tab_order(&mut cx, false);
    backward.reverse();

    // The sidebar, the file picker of the drop zone, then the row's
    // switch, its permission line and Uninstall.
    assert_eq!(forward.len(), 1 + 1 + 3);
    assert_eq!(forward, backward);
}

// =========================================================
// A start under way
// =========================================================

/// Opens the Gadgets page while the calculator starts.
fn open_on_a_starting_calculator(cx: &mut TestAppContext) -> (Rig, VisualTestContext) {
    let rig = app(
        cx,
        vec![description(
            "calculator",
            "Calculator",
            GadgetSourceKind::System,
        )],
        Vec::new(),
        Vec::new(),
    );
    rig.gadgets.set_starting(["calculator"]);
    let cx = open_gadgets(cx);
    (rig, cx)
}

fn pass(cx: &mut VisualTestContext, time: Duration) {
    cx.executor().advance_clock(time);
    cx.run_until_parked();
}

#[gpui::test]
fn a_press_in_the_first_second_of_a_start_writes_nothing(cx: &mut TestAppContext) {
    let (rig, mut cx) = open_on_a_starting_calculator(cx);

    click_on(&mut cx, "switch", "calculator");

    assert_eq!(stored(&rig, &mut cx, "enabled.calculator"), None);
}

#[gpui::test]
fn a_row_says_after_one_second_that_its_gadget_starts_until_the_start_ends(
    cx: &mut TestAppContext,
) {
    let (rig, mut cx) = open_on_a_starting_calculator(cx);

    pass(&mut cx, SLOW_START - Duration::from_millis(1));
    assert!(cx.debug_bounds("starting-calculator").is_none());
    // Another change of the status does not begin the second again.
    rig.gadgets.set_starting(["calculator"]);
    cx.run_until_parked();
    pass(&mut cx, Duration::from_millis(1));
    assert!(cx.debug_bounds("starting-calculator").is_some());
    click_on(&mut cx, "switch", "calculator");
    assert_eq!(stored(&rig, &mut cx, "enabled.calculator"), None);

    rig.gadgets.set_starting([]);
    cx.run_until_parked();

    assert!(cx.debug_bounds("starting-calculator").is_none());
    click_on(&mut cx, "switch", "calculator");
    assert_eq!(
        stored(&rig, &mut cx, "enabled.calculator"),
        Some(json!(false))
    );
}

#[gpui::test]
fn a_start_that_ends_early_never_shows_the_text_also_when_another_follows(cx: &mut TestAppContext) {
    let (rig, mut cx) = open_on_a_starting_calculator(cx);
    let most_of_it = SLOW_START * 3 / 5;
    pass(&mut cx, most_of_it);
    rig.gadgets.set_starting([]);
    cx.run_until_parked();
    rig.gadgets.set_starting(["calculator"]);
    cx.run_until_parked();

    pass(&mut cx, most_of_it);
    assert!(
        cx.debug_bounds("starting-calculator").is_none(),
        "the first start's time does not count for the next"
    );
    pass(&mut cx, SLOW_START - most_of_it);
    assert!(cx.debug_bounds("starting-calculator").is_some());
}

#[gpui::test]
fn a_gadget_without_a_switch_or_switched_off_says_that_it_starts(cx: &mut TestAppContext) {
    let rig = app(
        cx,
        vec![
            description("calculator", "Calculator", GadgetSourceKind::System),
            always_on("commands", "Torchsnap Commands"),
        ],
        Vec::new(),
        Vec::new(),
    );
    let mut cx = open_gadgets(cx);
    // A press just before the start began reaches the settings during it.
    click_on(&mut cx, "switch", "calculator");
    assert_eq!(
        stored(&rig, &mut cx, "enabled.calculator"),
        Some(json!(false))
    );

    rig.gadgets.set_starting(["calculator", "commands"]);
    cx.run_until_parked();
    pass(&mut cx, SLOW_START);

    assert!(cx.debug_bounds("starting-calculator").is_some());
    assert!(cx.debug_bounds("starting-commands").is_some());
}

#[gpui::test]
fn a_retry_of_a_slow_start_shows_retrying_alone(cx: &mut TestAppContext) {
    let (_rig, mut cx) = open_on_a_starting_calculator(cx);
    pass(&mut cx, SLOW_START);

    cx.update(|_, cx| {
        let gadgets = crate::app::app_state::models(cx).gadgets;
        gadgets.update(cx, |model, cx| model.retry_enable(&gid("calculator"), cx));
    });
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("start-failure-calculator").is_some(),
        "Retrying..."
    );
    assert!(cx.debug_bounds("starting-calculator").is_none());
}
