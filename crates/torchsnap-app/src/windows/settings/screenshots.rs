// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Screenshots of the settings window in both appearances, compared with
//! the references in `tests/references/`. The fixture is a calculator that
//! ships with the app and declares a page, a weather gadget the user
//! installed with a page of its own, a notes gadget without one and a gadget
//! whose name is longer than its sidebar entry. Every item is stored at its
//! default, so the pictures do not depend on the machine.

use std::path::{Path, PathBuf};

use gpui::{App, AppContext as _, HeadlessAppContext, Window, WindowAppearance, WindowHandle};
use gpui::{px, size};
use image::RgbaImage;
use std::rc::Rc;
use std::sync::Arc;

use torchsnap_core::control::host::BuildInfo;
use torchsnap_core::gadget_source::source::GadgetSourceKind;
use torchsnap_core::settings::page::{ChoiceOption, Item, Section, SettingsPage};
use torchsnap_platform::fake::Fake;
use torchsnap_ui::test_support::screenshot::{Scene, Tolerance, assert_matches_reference, capture};
use torchsnap_ui::theme::Theme;

use super::pages::developer;
use super::pages::general::{self, GeneralHost};
use super::{Settings, WINDOW_SIZE, bindings};
use crate::app_state::{AppState, Models};
use crate::models::launcher_session::LauncherSession;
use crate::ports::gadgets::GadgetDescription;
use crate::test_support::gadgets::{FakeGadgets, gadgets_model, native};
use crate::test_support::settings::{
    FakeSettings, MakeSettings, run_held_writes, settings_model, settings_model_held,
};
use crate::test_support::shortcuts::FakeShortcuts;

/// The build line of every picture: the real hash changes with each
/// commit and would change the references with it.
struct FixedBuild;

impl GeneralHost for FixedBuild {
    fn build_info(&self) -> Option<BuildInfo> {
        Some(BuildInfo {
            version: "1.2.3",
            git_hash: "abc1234",
        })
    }

    fn check_for_updates(&self, _: &mut App) {}

    fn show_welcome(&self, _: &mut App) {}
}

fn references() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/references")
}

fn toggle(key: &str, label: &str, description: Option<&str>) -> Item {
    Item::Toggle {
        key: key.to_owned(),
        label: label.to_owned(),
        description: description.map(str::to_owned),
        enabled_when: Vec::new(),
    }
}

fn calculator_page() -> SettingsPage {
    SettingsPage {
        sections: vec![
            Section {
                title: None,
                items: vec![
                    Item::Shortcut {
                        key: "shortcut.open".to_owned(),
                        label: "Open the calculator".to_owned(),
                        description: None,
                    },
                    toggle(
                        "scientific",
                        "Scientific mode",
                        Some("Adds trigonometric functions and constants to the results."),
                    ),
                ],
            },
            Section {
                title: Some("Results".to_owned()),
                items: vec![
                    Item::Choice {
                        key: "decimals".to_owned(),
                        label: "Decimal places".to_owned(),
                        description: None,
                        options: ["2", "4", "8"]
                            .into_iter()
                            .map(|value| ChoiceOption {
                                value: value.to_owned(),
                                label: value.to_owned(),
                            })
                            .collect(),
                        enabled_when: Vec::new(),
                    },
                    toggle("copy", "Copy the result on Enter", None),
                ],
            },
        ],
    }
}

fn weather_page() -> SettingsPage {
    SettingsPage {
        sections: vec![Section {
            title: None,
            items: vec![
                Item::Text {
                    key: "city".to_owned(),
                    label: "City".to_owned(),
                    description: Some("The place the forecast is for.".to_owned()),
                    placeholder: Some("Berlin".to_owned()),
                    secret: false,
                    enabled_when: Vec::new(),
                },
                Item::Text {
                    key: "api_key".to_owned(),
                    label: "API key".to_owned(),
                    description: None,
                    placeholder: None,
                    secret: true,
                    enabled_when: Vec::new(),
                },
                Item::Note {
                    text: "The key is kept on this Mac and sent only to the weather service."
                        .to_owned(),
                    link: None,
                },
            ],
        }],
    }
}

fn fixture_gadgets() -> Vec<GadgetDescription> {
    let described = |id: &str, name: &str, description: &str| GadgetDescription {
        description: description.to_owned(),
        ..native(id, name)
    };
    vec![
        GadgetDescription {
            settings_page: Some(calculator_page()),
            source: GadgetSourceKind::System,
            version: Some("0.18.0".to_owned()),
            ..described("calculator", "Calculator", "Evaluates expressions")
        },
        GadgetDescription {
            settings_page: Some(weather_page()),
            source: GadgetSourceKind::User,
            version: Some("1.2.0".to_owned()),
            ..described("weather", "Weather", "Shows the forecast for a city")
        },
        described("notes", "Notes", "Keeps short notes"),
        described(
            "quarterly-revenue",
            "Quarterly Revenue Dashboard for the Whole Company",
            "A name wider than its sidebar entry",
        ),
    ]
}

/// The log file every picture of the Developer page names: the real path
/// holds the user's name and would change the references with it.
struct FixedLogFile;

impl developer::DeveloperHost for FixedLogFile {
    fn log_file(&self) -> Option<std::path::PathBuf> {
        Some("/Users/example/Library/Logs/Torchsnap/torchsnap.log".into())
    }
}

/// The app state over fakes holding the fixture, with the models the
/// window reads. The fake platform's resource directory holds the
/// acknowledgements file, so the General page shows its link.
fn install_fixture(
    resources: &Path,
    store: Arc<FakeSettings>,
    fake_gadgets: Arc<FakeGadgets>,
    cx: &mut App,
) {
    install_fixture_on(resources, store, settings_model, fake_gadgets, cx);
}

/// [`install_fixture`] with the settings model `make_settings` builds.
fn install_fixture_on(
    resources: &Path,
    store: Arc<FakeSettings>,
    make_settings: MakeSettings,
    fake_gadgets: Arc<FakeGadgets>,
    cx: &mut App,
) {
    let settings = make_settings(store, cx);
    let gadgets = gadgets_model(fake_gadgets, settings.clone(), cx);
    let launcher_session = cx.new(|_| LauncherSession::default());
    let fake = Fake::new();
    fake.state().resource_dir = Some(resources.to_owned());
    let mut state = AppState::new(fake.platform());
    state.models = Some(Models {
        settings,
        gadgets,
        launcher_session,
    });
    cx.set_global(state);
    general::install_host(Rc::new(FixedBuild), cx);
    developer::install_host(Rc::new(FixedLogFile), cx);
    crate::shortcuts::init(FakeShortcuts::new([]), cx);
    crate::test_support::maintenance::install_fake(cx);
    cx.set_global(crate::models::login_item::PoolOverride::test_executor());
}

/// The window at `height` pixels, in `appearance`, showing `section`.
fn settings_image(appearance: WindowAppearance, section: &'static str, height: f32) -> RgbaImage {
    settings_scene(appearance, section, height, false, false)
}

/// The window as [`settings_image`], optionally after a change that could
/// not be saved, or with the calculator crashed and switched off.
fn settings_scene(
    appearance: WindowAppearance,
    section: &'static str,
    height: f32,
    save_fails: bool,
    calculator_crashed: bool,
) -> RgbaImage {
    let store = FakeSettings::new(if calculator_crashed {
        vec![("enabled.calculator", serde_json::json!(false))]
    } else {
        Vec::new()
    });
    let setup_store = store.clone();
    let resources = tempfile::tempdir().expect("tempdir");
    std::fs::write(resources.path().join("ACKNOWLEDGEMENTS.txt"), "notices")
        .expect("create the acknowledgements file");
    let resources_path = resources.path().to_owned();
    capture(Scene {
        size: size(px(WINDOW_SIZE.0), px(height)),
        appearance,
        setup: |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(bindings());
            if save_fails {
                setup_store.fail_saves();
            }
            let gadgets = FakeGadgets::new(fixture_gadgets());
            if calculator_crashed {
                gadgets.set_crashes([(
                    "calculator",
                    "call the gadget's search(): wasm trap: wasm `unreachable` instruction executed",
                )]);
            }
            install_fixture(&resources_path, store, gadgets, cx);
        },
        build: move |window: &mut Window, cx: &mut App| {
            let gadgets = super::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some(section.to_owned()), gadgets, window, cx))
        },
        drive: move |cx: &mut HeadlessAppContext, _: &WindowHandle<Settings>| {
            if save_fails {
                cx.update(|cx| {
                    let settings = crate::app_state::models(cx).settings;
                    settings.update(cx, |settings, cx| {
                        settings.set_raw("frecency.enabled", serde_json::json!(false), cx);
                        settings.flush(cx);
                    });
                });
            }
            cx.run_until_parked();
        },
        view: std::marker::PhantomData,
    })
}

/// The General page while a Retry of a failed save runs. The held
/// settings model keeps the Retry's write until the
/// picture is taken.
fn settings_retrying(appearance: WindowAppearance) -> RgbaImage {
    let store = FakeSettings::new(Vec::new());
    let setup_store = store.clone();
    let resources = tempfile::tempdir().expect("tempdir");
    std::fs::write(resources.path().join("ACKNOWLEDGEMENTS.txt"), "notices")
        .expect("create the acknowledgements file");
    let resources_path = resources.path().to_owned();
    capture(Scene {
        size: size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
        appearance,
        setup: |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(bindings());
            setup_store.fail_saves();
            let gadgets = FakeGadgets::new(fixture_gadgets());
            install_fixture_on(&resources_path, store, settings_model_held, gadgets, cx);
        },
        build: move |window: &mut Window, cx: &mut App| {
            let gadgets = super::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some("general".to_owned()), gadgets, window, cx))
        },
        drive: move |cx: &mut HeadlessAppContext, _: &WindowHandle<Settings>| {
            let settings = cx.update(|cx| crate::app_state::models(cx).settings);
            cx.update(|cx| {
                settings.update(cx, |settings, cx| {
                    settings.set_raw("frecency.enabled", serde_json::json!(false), cx);
                    settings.flush(cx);
                });
            });
            run_held_writes();
            cx.run_until_parked();
            cx.update(|cx| settings.update(cx, |settings, cx| settings.retry_save(cx)));
            cx.run_until_parked();
        },
        view: std::marker::PhantomData,
    })
}

/// The window with the fixture gadgets after `prepare` set what the host
/// knows about them.
fn settings_prepared(
    appearance: WindowAppearance,
    section: &'static str,
    prepare: fn(&FakeGadgets),
) -> RgbaImage {
    let store = FakeSettings::new(Vec::new());
    let resources = tempfile::tempdir().expect("tempdir");
    std::fs::write(resources.path().join("ACKNOWLEDGEMENTS.txt"), "notices")
        .expect("create the acknowledgements file");
    let resources_path = resources.path().to_owned();
    capture(Scene {
        size: size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
        appearance,
        setup: move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(bindings());
            let gadgets = FakeGadgets::new(fixture_gadgets());
            prepare(&gadgets);
            install_fixture(&resources_path, store, gadgets, cx);
        },
        build: move |window: &mut Window, cx: &mut App| {
            let gadgets = super::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some(section.to_owned()), gadgets, window, cx))
        },
        drive: move |cx: &mut HeadlessAppContext, _: &WindowHandle<Settings>| {
            cx.run_until_parked();
        },
        view: std::marker::PhantomData,
    })
}

fn check_prepared(name: &str, section: &'static str, prepare: fn(&FakeGadgets)) {
    for (suffix, appearance) in [
        ("light", WindowAppearance::Light),
        ("dark", WindowAppearance::Dark),
    ] {
        assert_matches_reference(
            &references(),
            &format!("settings-{name}-{suffix}"),
            &settings_prepared(appearance, section, prepare),
            Tolerance::EXACT,
        );
    }
}

/// Tall enough for the row that waits below the four fixture gadgets.
const UNLOADED_HEIGHT: f32 = 900.0;

/// The Gadgets page with a gadget in the gadgets directory that did not
/// load, as its banner with Uninstall (`removed` false) or, once it is
/// uninstalled, as the row that waits for the restart.
fn settings_unloaded(appearance: WindowAppearance, removed: bool) -> RgbaImage {
    let store = FakeSettings::new(Vec::new());
    let resources = tempfile::tempdir().expect("tempdir");
    std::fs::write(resources.path().join("ACKNOWLEDGEMENTS.txt"), "notices")
        .expect("create the acknowledgements file");
    let resources_path = resources.path().to_owned();
    capture(Scene {
        size: size(px(WINDOW_SIZE.0), px(UNLOADED_HEIGHT)),
        appearance,
        setup: move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(bindings());
            let gadgets = FakeGadgets::new(fixture_gadgets());
            gadgets.set_load_failures(vec![crate::test_support::gadgets::load_failure_at(
                "Tides",
                Some(&crate::test_support::install::unloaded_archive("tides")),
                "version `nightly` is not a semantic version",
            )]);
            install_fixture(&resources_path, store, gadgets, cx);
            let pending = removed.then(|| {
                (
                    "tides",
                    torchsnap_core::gadget_install::PendingGadget {
                        kind: torchsnap_core::gadget_install::pending::PendingKind::Uninstalled,
                        name: "tides".to_owned(),
                        description: String::new(),
                        version: None,
                        previous_version: None,
                    },
                )
            });
            let install = crate::test_support::install::FakeInstall::new(Vec::new(), pending);
            crate::install::provide(crate::test_support::install::install_model(install, cx), cx);
        },
        build: move |window: &mut Window, cx: &mut App| {
            let gadgets = super::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some("gadgets".to_owned()), gadgets, window, cx))
        },
        drive: move |cx: &mut HeadlessAppContext, _: &WindowHandle<Settings>| {
            cx.run_until_parked();
        },
        view: std::marker::PhantomData,
    })
}

/// The banner of a gadget that did not load, with its Uninstall button.
#[test]
fn settings_gadgets_unloaded() {
    for (suffix, appearance) in [
        ("light", WindowAppearance::Light),
        ("dark", WindowAppearance::Dark),
    ] {
        assert_matches_reference(
            &references(),
            &format!("settings-gadgets-unloaded-{suffix}"),
            &settings_unloaded(appearance, false),
            Tolerance::EXACT,
        );
    }
}

/// The same gadget after Uninstall: its row waits for the restart and
/// offers Undo, and the banner is gone.
#[test]
fn settings_gadgets_unloaded_removed() {
    for (suffix, appearance) in [
        ("light", WindowAppearance::Light),
        ("dark", WindowAppearance::Dark),
    ] {
        assert_matches_reference(
            &references(),
            &format!("settings-gadgets-unloaded-removed-{suffix}"),
            &settings_unloaded(appearance, true),
            Tolerance::EXACT,
        );
    }
}

fn a_prefix_the_calculator_lost(gadgets: &FakeGadgets) {
    gadgets.set_prefixes("calculator", &[("=", None), ("w:", Some("weather"))]);
}

fn a_problem_of_the_calculator(gadgets: &FakeGadgets) {
    gadgets.set_problems([(
        "calculator",
        "The exchange rate service did not accept the access token",
    )]);
}

/// The page of the calculator with the search prefixes it claims, one of
/// them owned by another gadget.
#[test]
fn settings_gadget_page_prefixes() {
    check_prepared(
        "gadget-page-prefixes",
        "calculator",
        a_prefix_the_calculator_lost,
    );
}

/// The page of the calculator with a problem it reported under the
/// switch.
#[test]
fn settings_gadget_page_problem() {
    check_prepared(
        "gadget-page-problem",
        "calculator",
        a_problem_of_the_calculator,
    );
}

/// The Gadgets page with the same problem as a card under the
/// calculator's row.
#[test]
fn settings_gadgets_problem() {
    check_prepared("gadgets-problem", "gadgets", a_problem_of_the_calculator);
}

fn check(section: &'static str) {
    check_named(section, section, WINDOW_SIZE.1);
}

/// Compares the pictures of `section` at `height` with the references
/// `settings-<name>-<appearance>`.
fn check_named(name: &str, section: &'static str, height: f32) {
    for (suffix, appearance) in [
        ("light", WindowAppearance::Light),
        ("dark", WindowAppearance::Dark),
    ] {
        assert_matches_reference(
            &references(),
            &format!("settings-{name}-{suffix}"),
            &settings_image(appearance, section, height),
            Tolerance::EXACT,
        );
    }
}

#[test]
fn settings_general() {
    check("general");
}

/// The window is tall enough to show the whole page, with the footer
/// below the About section.
#[test]
fn settings_general_footer() {
    check_named("general-footer", "general", WINDOW_SIZE.1 + 360.0);
}

/// The banner above the page after a change that could not be saved.
#[test]
fn settings_save_failed() {
    for (suffix, appearance) in [
        ("light", WindowAppearance::Light),
        ("dark", WindowAppearance::Dark),
    ] {
        assert_matches_reference(
            &references(),
            &format!("settings-save-failed-{suffix}"),
            &settings_scene(appearance, "general", WINDOW_SIZE.1, true, false),
            Tolerance::EXACT,
        );
    }
}

/// The bar while a Retry of the failed save runs.
#[test]
fn settings_save_retrying() {
    for (suffix, appearance) in [
        ("light", WindowAppearance::Light),
        ("dark", WindowAppearance::Dark),
    ] {
        assert_matches_reference(
            &references(),
            &format!("settings-save-retrying-{suffix}"),
            &settings_retrying(appearance),
            Tolerance::EXACT,
        );
    }
}

/// The Developer page: the level select, the log file's path with its
/// button, and the two tool switches.
#[test]
fn settings_developer() {
    check("developer");
}

#[test]
fn settings_gadgets() {
    check("gadgets");
}

/// The Gadgets page after the calculator crashed: its switch is off and a
/// card under it says why.
#[test]
fn settings_gadgets_crash() {
    for (suffix, appearance) in [
        ("light", WindowAppearance::Light),
        ("dark", WindowAppearance::Dark),
    ] {
        assert_matches_reference(
            &references(),
            &format!("settings-gadgets-crash-{suffix}"),
            &settings_scene(appearance, "gadgets", WINDOW_SIZE.1, false, true),
            Tolerance::EXACT,
        );
    }
}

/// The page of the crashed calculator, with the banner above its
/// settings.
#[test]
fn settings_gadget_page_crash() {
    for (suffix, appearance) in [
        ("light", WindowAppearance::Light),
        ("dark", WindowAppearance::Dark),
    ] {
        assert_matches_reference(
            &references(),
            &format!("settings-gadget-page-crash-{suffix}"),
            &settings_scene(appearance, "calculator", WINDOW_SIZE.1, false, true),
            Tolerance::EXACT,
        );
    }
}

#[test]
fn settings_builtin_gadget_page() {
    check("calculator");
}

#[test]
fn settings_wasm_gadget_page() {
    check("weather");
}

/// The install review of a gadget with two command rules: one with a
/// folder, a variable and all three limits, one with a timeout bound
/// only.
fn settings_install_review(appearance: WindowAppearance) -> RgbaImage {
    use torchsnap_core::gadget_install::decision::InstallDecision;
    use torchsnap_core::gadget_install::queue::RequestStateView;
    use torchsnap_core::gadget_install::review::build_review;

    let store = FakeSettings::new(Vec::new());
    let resources = tempfile::tempdir().expect("tempdir");
    std::fs::write(resources.path().join("ACKNOWLEDGEMENTS.txt"), "notices")
        .expect("create the acknowledgements file");
    let resources_path = resources.path().to_owned();
    capture(Scene {
        size: size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
        appearance,
        setup: move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(bindings());
            let gadgets = FakeGadgets::new(fixture_gadgets());
            install_fixture(&resources_path, store, gadgets, cx);
            let manifest = torchsnap_core::wasm::manifest::Manifest::parse(
                r#"
                [gadget]
                id = "repos"
                name = "Repos"
                description = "Git and brew helpers"
                version = "1.0.0"
                wasm = "gadget.wasm"
                icon = "heroicons:beaker"
                [[permissions.command]]
                binary = "git"
                argv = [{ kind = "enum", values = ["status", "log"] }]
                cwd = "${home}/projects"
                timeout-ms-max = 60000
                max-output-bytes = 1048576
                max-stdin-bytes = 4096
                [permissions.command.env]
                LC_ALL = { kind = "enum", values = ["C"] }
                [[permissions.command]]
                binary = "brew"
                argv = [{ kind = "literal", value = "list" }]
                timeout-ms-max = 300000
                "#,
            )
            .expect("the manifest parses");
            let mut view = crate::test_support::install::request("r1");
            view.state = RequestStateView::Ready {
                review: Box::new(build_review(
                    &manifest,
                    Path::new("/d/repos.torchsnap"),
                    None,
                    &InstallDecision::Fresh,
                )),
            };
            let install = crate::test_support::install::FakeInstall::new(vec![view], None);
            crate::install::provide(crate::test_support::install::install_model(install, cx), cx);
        },
        build: move |window: &mut Window, cx: &mut App| {
            let gadgets = super::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some("gadgets".to_owned()), gadgets, window, cx))
        },
        drive: move |cx: &mut HeadlessAppContext, _: &WindowHandle<Settings>| {
            cx.run_until_parked();
        },
        view: std::marker::PhantomData,
    })
}

/// The review names a command rule's limits in one line below its folder
/// and variables, and a rule without bounds gets no such line.
#[test]
fn settings_install_review_command_limits() {
    for (suffix, appearance) in [
        ("light", WindowAppearance::Light),
        ("dark", WindowAppearance::Dark),
    ] {
        assert_matches_reference(
            &references(),
            &format!("settings-install-review-command-limits-{suffix}"),
            &settings_install_review(appearance),
            Tolerance::EXACT,
        );
    }
}
