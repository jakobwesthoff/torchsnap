// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Screenshots of the settings window in both appearances, compared with
//! the references in `tests/references/`. The fixture is a calculator that
//! ships with the app and declares a page, a weather gadget the user
//! installed with a page of its own, a notes gadget without one and a gadget
//! whose name is longer than its sidebar entry. Every item is stored at its
//! default, so the pictures do not depend on the machine.

use std::path::Path;

use gpui::{App, AppContext as _, HeadlessAppContext, Window, WindowAppearance, WindowHandle};
use gpui::{px, size};
use image::RgbaImage;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use crate::test_support::screenshots::check_both;
use torchsnap_base::settings::page::{ChoiceOption, Item, Section, SettingsPage};
use torchsnap_control::host::BuildInfo;
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_platform::fake::Fake;
use torchsnap_ui::test_support::screenshot::{Scene, capture};
use torchsnap_ui::theme::Theme;
#[cfg(test)]
use torchsnap_ui_kit::Primitive;

use super::pages::developer;
use super::pages::general::{self, GeneralHost};
use super::{Settings, WINDOW_SIZE, keys};
use crate::app::app_state::{AppState, Models};
use crate::models::gadgets::SLOW_START;
use crate::models::launcher_session::LauncherSession;
use crate::ports::gadgets::GadgetDescription;
#[cfg(test)]
use crate::ports::launcher::{UpdateEntry, ViewImages, ViewMessage, ViewTree};
use crate::test_support::gadgets::{FakeGadgets, bundled, gadgets_model};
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

    fn quit(&self, _: &mut App) {}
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

/// The page of the Notes gadget: a toggle, then a view item with a label.
fn notes_page() -> SettingsPage {
    SettingsPage {
        sections: vec![
            Section {
                title: None,
                items: vec![toggle("pinned", "Show pinned notes first", None)],
            },
            Section {
                title: Some("Tools".to_owned()),
                items: vec![Item::View {
                    label: Some("Housekeeping".to_owned()),
                    view: "tools".to_owned(),
                }],
            },
        ],
    }
}

/// What the Notes gadget's `tools` view sends: a line of text above two
/// buttons side by side.
fn tools_tree() -> std::sync::Arc<crate::ports::launcher::ViewTree> {
    use torchsnap_ui_kit::components::{Button, button, status_line};
    use torchsnap_ui_kit::primitives::{DivProps, Layout};
    use torchsnap_ui_kit::text::Line;
    use torchsnap_ui_kit::tokens::Axis;
    use torchsnap_ui_kit::{Actions, Primitive};
    let tool = |key: &str, label: &str| {
        button(Button::new(
            key,
            Line::sanitized(label),
            Actions::new().primary(label, key.to_owned()),
        ))
    };
    let buttons = Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            gap: torchsnap_ui_kit::Space::Points(8.0),
            ..Layout::default()
        },
        children: vec![tool("compact", "Compact"), tool("export", "Export")],
        ..DivProps::default()
    });
    let tree = Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            gap: torchsnap_ui_kit::Space::Points(8.0),
            ..Layout::default()
        },
        children: vec![
            status_line(Line::sanitized("42 notes, last compacted yesterday")),
            buttons,
        ],
        ..DivProps::default()
    });
    std::sync::Arc::new(crate::ports::launcher::ViewTree::from_checked(
        tree,
        |_| Default::default(),
        |_| std::collections::HashMap::new(),
    ))
}

fn fixture_gadgets() -> Vec<GadgetDescription> {
    let described = |id: &str, name: &str, description: &str| GadgetDescription {
        description: description.to_owned(),
        ..bundled(id, name)
    };
    vec![
        GadgetDescription {
            settings_page: Some(calculator_page()),
            version: "0.18.0".to_owned(),
            ..described("calculator", "Calculator", "Evaluates expressions")
        },
        GadgetDescription {
            settings_page: Some(weather_page()),
            source: GadgetSourceKind::User,
            version: "1.2.0".to_owned(),
            ..described("weather", "Weather", "Shows the forecast for a city")
        },
        GadgetDescription {
            settings_page: Some(notes_page()),
            ..described("notes", "Notes", "Keeps short notes")
        },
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
    crate::models::shortcuts::init(FakeShortcuts::new([]), cx);
    crate::test_support::maintenance::install_stores(cx);
    crate::test_support::app::on_test_executor(cx);
}

/// The window at `height` pixels, in `appearance`, showing `section`.
fn settings_image(appearance: WindowAppearance, section: &'static str, height: f32) -> RgbaImage {
    settings_scene(appearance, section, height, false, false, false)
}

/// The window as [`settings_image`], which must be tall enough to show
/// the whole page: the scene panics when the page still scrolls.
fn whole_page_image(appearance: WindowAppearance, section: &'static str, height: f32) -> RgbaImage {
    settings_scene(appearance, section, height, false, false, true)
}

/// The window as [`settings_image`], optionally after a change that could
/// not be saved, or with the calculator crashed. With
/// `whole_page` it panics when the page is taller than the window.
fn settings_scene(
    appearance: WindowAppearance,
    section: &'static str,
    height: f32,
    save_fails: bool,
    calculator_crashed: bool,
    whole_page: bool,
) -> RgbaImage {
    let store = FakeSettings::new(Vec::new());
    let setup_store = store.clone();
    let resources = tempfile::tempdir().expect("tempdir");
    std::fs::write(resources.path().join("ACKNOWLEDGEMENTS.txt"), "notices")
        .expect("create the acknowledgements file");
    let resources_path = resources.path().to_owned();
    capture(Scene::new(
        size(px(WINDOW_SIZE.0), px(height)),
        appearance,
        |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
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
        move |window: &mut Window, cx: &mut App| {
            let gadgets = super::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some(section.to_owned()), gadgets, window, cx))
        },
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Settings>| {
            if save_fails {
                cx.update(|cx| {
                    let settings = crate::app::app_state::models(cx).settings;
                    settings.update(cx, |settings, cx| {
                        settings.set_raw("frecency.enabled", serde_json::json!(false), cx);
                        settings.flush(cx);
                    });
                });
            }
            cx.run_until_parked();
            if whole_page {
                assert_page_fits(cx, handle, height);
            }
        },
    ))
}

/// How many points the page of `handle` is taller than its window: zero
/// when it fits.
fn page_overflow(cx: &mut HeadlessAppContext, handle: &WindowHandle<Settings>) -> f32 {
    // The scroll range comes from the last painted frame.
    cx.update_window((*handle).into(), |_, window, cx| window.draw(cx).clear(cx))
        .expect("the window is open");
    handle
        .read_with(cx, |settings, _| f32::from(settings.scroll.max_offset().y))
        .expect("the window is open")
}

/// Panics when the page of `handle` scrolls in its window of `height`
/// points, which cuts off whatever lies below the fold.
fn assert_page_fits(cx: &mut HeadlessAppContext, handle: &WindowHandle<Settings>, height: f32) {
    let overflow = page_overflow(cx, handle);
    assert!(
        overflow <= 0.0,
        "the page is {overflow} points taller than its window of {height}"
    );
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
    capture(Scene::new(
        size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
        appearance,
        |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
            setup_store.fail_saves();
            let gadgets = FakeGadgets::new(fixture_gadgets());
            install_fixture_on(&resources_path, store, settings_model_held, gadgets, cx);
        },
        move |window: &mut Window, cx: &mut App| {
            let gadgets = super::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some("general".to_owned()), gadgets, window, cx))
        },
        move |cx: &mut HeadlessAppContext, _: &WindowHandle<Settings>| {
            let settings = cx.update(|cx| crate::app::app_state::models(cx).settings);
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
    ))
}

/// The window with the fixture gadgets after `prepare` set what the host
/// knows about them.
fn settings_prepared(
    appearance: WindowAppearance,
    section: &'static str,
    prepare: fn(&FakeGadgets),
) -> RgbaImage {
    settings_with_pointer(appearance, section, prepare, None)
}

/// The window as [`settings_prepared`], with the pointer at `pointer`.
fn settings_with_pointer(
    appearance: WindowAppearance,
    section: &'static str,
    prepare: fn(&FakeGadgets),
    pointer: Option<(f32, f32)>,
) -> RgbaImage {
    settings_stored(
        appearance,
        section,
        Vec::new(),
        prepare,
        pointer,
        Duration::ZERO,
    )
}

/// The window as [`settings_with_pointer`], over the stored settings
/// `stored`, once `elapsed` has passed.
fn settings_stored(
    appearance: WindowAppearance,
    section: &'static str,
    stored: Vec<(&'static str, serde_json::Value)>,
    prepare: fn(&FakeGadgets),
    pointer: Option<(f32, f32)>,
    elapsed: Duration,
) -> RgbaImage {
    let store = FakeSettings::new(stored);
    let resources = tempfile::tempdir().expect("tempdir");
    std::fs::write(resources.path().join("ACKNOWLEDGEMENTS.txt"), "notices")
        .expect("create the acknowledgements file");
    let resources_path = resources.path().to_owned();
    capture(Scene::new(
        size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
            let gadgets = FakeGadgets::new(fixture_gadgets());
            prepare(&gadgets);
            install_fixture(&resources_path, store, gadgets, cx);
        },
        move |window: &mut Window, cx: &mut App| {
            let gadgets = super::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some(section.to_owned()), gadgets, window, cx))
        },
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Settings>| {
            cx.run_until_parked();
            if !elapsed.is_zero() {
                cx.advance_clock(elapsed);
                cx.run_until_parked();
            }
            let Some((x, y)) = pointer else {
                return;
            };
            cx.update_window((*handle).into(), |_, window, cx| {
                // The pointer hits what the last frame drew.
                window.draw(cx).clear(cx);
                window.dispatch_event(
                    gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                        position: gpui::point(px(x), px(y)),
                        pressed_button: None,
                        modifiers: gpui::Modifiers::none(),
                    }),
                    cx,
                );
            })
            .expect("the window is open");
            cx.run_until_parked();
        },
    ))
}

fn check_prepared(name: &str, section: &'static str, prepare: fn(&FakeGadgets)) {
    check_both(&format!("settings-{name}"), |appearance| {
        settings_prepared(appearance, section, prepare)
    });
}

/// The pointer on the last entry of the sidebar, whose name is cut: the
/// whole entry lies over the page.
#[test]
fn settings_sidebar_whole_name() {
    check_both("settings-sidebar-whole-name", |appearance| {
        settings_with_pointer(appearance, "general", |_| {}, Some((100., 448.)))
    });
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
    capture(Scene::new(
        size(px(WINDOW_SIZE.0), px(UNLOADED_HEIGHT)),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
            let gadgets = FakeGadgets::new(fixture_gadgets());
            gadgets.set_load_failures(vec![crate::test_support::gadgets::load_failure_at(
                "Tides",
                &crate::test_support::install::unloaded_archive("tides"),
                "version `nightly` is not a semantic version",
            )]);
            install_fixture(&resources_path, store, gadgets, cx);
            let pending = removed.then(|| {
                (
                    "tides",
                    torchsnap_install::PendingGadget {
                        kind: torchsnap_install::pending::PendingKind::Uninstalled,
                        name: "tides".to_owned(),
                        description: String::new(),
                        version: None,
                        previous_version: None,
                    },
                )
            });
            let install = crate::test_support::install::FakeInstall::new(Vec::new(), pending);
            crate::models::install::provide(
                crate::test_support::install::install_model(install, cx),
                cx,
            );
        },
        move |window: &mut Window, cx: &mut App| {
            let gadgets = super::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some("gadgets".to_owned()), gadgets, window, cx))
        },
        move |cx: &mut HeadlessAppContext, _: &WindowHandle<Settings>| {
            cx.run_until_parked();
        },
    ))
}

/// The banner of a gadget that did not load, with its Uninstall button.
#[test]
fn settings_gadgets_unloaded() {
    check_both("settings-gadgets-unloaded", |appearance| {
        settings_unloaded(appearance, false)
    });
}

/// The same gadget after Uninstall: its row waits for the restart and
/// has no button, and the banner is gone.
#[test]
fn settings_gadgets_unloaded_removed() {
    check_both("settings-gadgets-unloaded-removed", |appearance| {
        settings_unloaded(appearance, true)
    });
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

fn a_problem_and_a_host_note_of_the_calculator(gadgets: &FakeGadgets) {
    a_problem_of_the_calculator(gadgets);
    gadgets.set_host_notes([(
        "calculator",
        vec!["A call to this gadget took more than 10 seconds"],
    )]);
}

/// The page of the calculator with the problem it reported and a note of
/// the host, one banner each.
#[test]
fn settings_gadget_page_notes() {
    check_prepared(
        "gadget-page-notes",
        "calculator",
        a_problem_and_a_host_note_of_the_calculator,
    );
}

fn check(section: &'static str) {
    check_named(section, section, WINDOW_SIZE.1);
}

/// Compares the pictures of `section` at `height` with the references
/// `settings-<name>-<appearance>`.
fn check_named(name: &str, section: &'static str, height: f32) {
    check_both(&format!("settings-{name}"), |appearance| {
        settings_image(appearance, section, height)
    });
}

#[test]
fn settings_general() {
    check("general");
}

/// The window is tall enough to show the whole page, with the footer
/// below the About section.
#[test]
fn settings_general_footer() {
    let height = WINDOW_SIZE.1 + 530.0;
    check_both("settings-general-footer", |appearance| {
        whole_page_image(appearance, "general", height)
    });
}

/// The banner above the page after a change that could not be saved.
#[test]
fn settings_save_failed() {
    check_both("settings-save-failed", |appearance| {
        settings_scene(appearance, "general", WINDOW_SIZE.1, true, false, false)
    });
}

/// The bar while a Retry of the failed save runs.
#[test]
fn settings_save_retrying() {
    check_both("settings-save-retrying", settings_retrying);
}

/// The Developer page: the level select, the log file's path with its
/// button, and the tool switches. The window is tall enough to show the
/// whole page.
#[test]
fn settings_developer() {
    let height = WINDOW_SIZE.1 + 120.0;
    check_both("settings-developer", |appearance| {
        whole_page_image(appearance, "developer", height)
    });
}

#[test]
fn settings_gadgets() {
    check("gadgets");
}

/// The Gadgets page after the calculator crashed: its switch is on and a
/// card under it says why it does not run.
#[test]
fn settings_gadgets_crash() {
    check_both("settings-gadgets-crash", |appearance| {
        settings_scene(appearance, "gadgets", WINDOW_SIZE.1, false, true, false)
    });
}

/// The window while the calculator's start has taken long enough to show.
fn settings_starting(appearance: WindowAppearance, section: &'static str) -> RgbaImage {
    settings_stored(
        appearance,
        section,
        Vec::new(),
        |gadgets| gadgets.set_starting(["calculator"]),
        None,
        SLOW_START,
    )
}

/// The calculator's row while it starts: a disabled switch and a note.
#[test]
fn settings_gadgets_starting() {
    check_both("settings-gadgets-starting", |appearance| {
        settings_starting(appearance, "gadgets")
    });
}

#[test]
fn settings_gadget_page_starting() {
    check_both("settings-gadget-page-starting", |appearance| {
        settings_starting(appearance, "calculator")
    });
}

/// The page of the crashed calculator, with the banner above its
/// settings.
#[test]
fn settings_gadget_page_crash() {
    check_both("settings-gadget-page-crash", |appearance| {
        settings_scene(appearance, "calculator", WINDOW_SIZE.1, false, true, false)
    });
}

#[test]
fn settings_bundled_gadget_page() {
    check("calculator");
}

#[test]
fn settings_user_gadget_page() {
    check("weather");
}

/// A gadget page with a view item: the Notes gadget's `tools` view shows a
/// line of text and two buttons below its heading. With `message`, the
/// view has shown a message after a button ran.
fn settings_gadget_view_item(appearance: WindowAppearance, message: bool) -> RgbaImage {
    use crate::ports::launcher::{UpdateEntry, ViewImages, ViewMessage};
    let resources = tempfile::tempdir().expect("tempdir");
    std::fs::write(resources.path().join("ACKNOWLEDGEMENTS.txt"), "notices")
        .expect("create the acknowledgements file");
    let resources_path = resources.path().to_owned();
    let gadgets = FakeGadgets::new(fixture_gadgets());
    let script = gadgets.clone();
    capture(Scene::new(
        size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
            install_fixture(&resources_path, FakeSettings::new(Vec::new()), gadgets, cx);
        },
        move |window: &mut Window, cx: &mut App| {
            let gadgets = super::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some("notes".to_owned()), gadgets, window, cx))
        },
        move |cx: &mut HeadlessAppContext, _: &WindowHandle<Settings>| {
            cx.run_until_parked();
            let session = script
                .settings_view_session("tools")
                .expect("the page opened the view");
            let effects = if message {
                vec![torchsnap_gadget_ui::Effect::Fail(
                    "Could not compact the notes: the database is locked".to_owned(),
                )]
            } else {
                Vec::new()
            };
            script.send_to_settings_view(
                "tools",
                ViewMessage::Update {
                    session: session.id,
                    version: 1,
                    tree: Some(tools_tree()),
                    refused: None,
                    failed: None,
                    covered: 0,
                    effects,
                    stamp: None,
                    gadget_initiated: false,
                    entry: UpdateEntry::OpenUser,
                    subscribes_selection: false,
                    images: ViewImages::default(),
                },
            );
            cx.run_until_parked();
        },
    ))
}

/// A page with two statistics items: one that loaded three facts and one
/// whose load failed, so its error note stands under its header. The
/// Notes gadget's page is replaced for the scene, so the other pictures
/// keep their fixture.
fn settings_stats(appearance: WindowAppearance) -> RgbaImage {
    use super::page_view::stats_tree;
    use crate::ports::PortError;
    let stats_page = SettingsPage {
        sections: vec![Section {
            title: Some("Statistics".to_owned()),
            items: vec![
                Item::Stats {
                    label: Some("Library".to_owned()),
                    source: "library".to_owned(),
                    refresh: true,
                },
                Item::Stats {
                    label: Some("Index".to_owned()),
                    source: "index".to_owned(),
                    refresh: true,
                },
            ],
        }],
    };
    let resources = tempfile::tempdir().expect("tempdir");
    std::fs::write(resources.path().join("ACKNOWLEDGEMENTS.txt"), "notices")
        .expect("create the acknowledgements file");
    let resources_path = resources.path().to_owned();
    let gadgets = FakeGadgets::new(
        fixture_gadgets()
            .into_iter()
            .map(|gadget| match gadget.id.as_str() {
                "notes" => GadgetDescription {
                    settings_page: Some(stats_page.clone()),
                    ..gadget
                },
                _ => gadget,
            })
            .collect(),
    );
    gadgets.script_stats(
        "notes",
        "library",
        Ok(stats_tree([
            ("Notes", "42"),
            ("Tags", "7"),
            ("Last compacted", "yesterday"),
        ])),
    );
    gadgets.script_stats(
        "notes",
        "index",
        Err(PortError::new(
            "Could not read the statistics: the database is locked",
        )),
    );
    capture(Scene::new(
        size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
            install_fixture(&resources_path, FakeSettings::new(Vec::new()), gadgets, cx);
        },
        move |window: &mut Window, cx: &mut App| {
            let gadgets = super::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some("notes".to_owned()), gadgets, window, cx))
        },
        |cx: &mut HeadlessAppContext, _: &WindowHandle<Settings>| {
            cx.run_until_parked();
        },
    ))
}

/// Statistics stand in the rows' inset: the facts line up with the header
/// row's label, and the error note stands under its header.
#[test]
fn settings_stats_page() {
    check_both("settings-stats", settings_stats);
}

/// A view item shows its tree among the page's own items.
#[test]
fn settings_gadget_page_view_item() {
    check_both("settings-gadget-page-view-item", |appearance| {
        settings_gadget_view_item(appearance, false)
    });
}

/// The message a view shows under its item.
#[test]
fn settings_gadget_page_view_item_message() {
    check_both("settings-gadget-page-view-item-message", |appearance| {
        settings_gadget_view_item(appearance, true)
    });
}

/// The install review of a gadget with two command rules: one with a
/// folder, a variable and all three limits, one with a timeout bound
/// only.
fn settings_install_review(appearance: WindowAppearance) -> RgbaImage {
    use torchsnap_install::decision::InstallDecision;
    use torchsnap_install::queue::RequestStateView;
    use torchsnap_install::review::build_review;

    let store = FakeSettings::new(Vec::new());
    let resources = tempfile::tempdir().expect("tempdir");
    std::fs::write(resources.path().join("ACKNOWLEDGEMENTS.txt"), "notices")
        .expect("create the acknowledgements file");
    let resources_path = resources.path().to_owned();
    capture(Scene::new(
        size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(keys().bindings(gpui::OperatingSystem::Mac));
            let gadgets = FakeGadgets::new(fixture_gadgets());
            install_fixture(&resources_path, store, gadgets, cx);
            let manifest = torchsnap_gadget_manifest::Manifest::parse(
                r#"
                [gadget]
                id = "repos"
                name = "Repos"
                description = "Git and brew helpers"
                version = "1.0.0"
                wasm = "gadget.wasm"
                icon = "heroicons:beaker"
                api = "0.20"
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
            crate::models::install::provide(
                crate::test_support::install::install_model(install, cx),
                cx,
            );
        },
        move |window: &mut Window, cx: &mut App| {
            let gadgets = super::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some("gadgets".to_owned()), gadgets, window, cx))
        },
        move |cx: &mut HeadlessAppContext, _: &WindowHandle<Settings>| {
            cx.run_until_parked();
        },
    ))
}

/// The review names a command rule's limits in one line below its folder
/// and variables, and a rule without bounds gets no such line.
#[test]
fn settings_install_review_command_limits() {
    check_both(
        "settings-install-review-command-limits",
        settings_install_review,
    );
}

/// Sends the view `name` of the open settings page `tree`, as the gadget's
/// view session would after it started.
#[cfg(test)]
fn show_settings_view(gadgets: &FakeGadgets, name: &str, tree: Primitive<String>) {
    let session = gadgets
        .settings_view_session(name)
        .expect("the page opened the view");
    let tree = Arc::new(ViewTree::from_checked(
        tree,
        |_| Default::default(),
        |_| std::collections::HashMap::new(),
    ));
    gadgets.send_to_settings_view(
        name,
        ViewMessage::Update {
            session: session.id,
            version: 1,
            tree: Some(tree),
            refused: None,
            failed: None,
            covered: 0,
            effects: Vec::new(),
            stamp: None,
            gadget_initiated: false,
            entry: UpdateEntry::OpenUser,
            subscribes_selection: false,
            images: ViewImages::default(),
        },
    );
}

#[cfg(test)]
mod dictionary;

#[cfg(test)]
mod docs_gallery;

#[cfg(test)]
mod docs_review;

/// Lists a gadget the user can't turn off above the fixture's gadgets.
fn an_always_on_gadget(gadgets: &FakeGadgets) {
    let commands = GadgetDescription {
        description: "Controls Torchsnap from the launcher".to_owned(),
        version: "0.18.0".to_owned(),
        always_on: true,
        ..bundled("commands", "Torchsnap Commands")
    };
    gadgets.set_gadgets(std::iter::once(commands).chain(fixture_gadgets()).collect());
}

/// A gadget that is always on shows its badge where the switch and the
/// source badge of the others are.
#[test]
fn settings_gadgets_always_on() {
    check_prepared("gadgets-always-on", "gadgets", an_always_on_gadget);
}

/// Its page keeps the row "Enabled", with the badge and the reason.
#[test]
fn settings_gadget_page_always_on() {
    check_prepared("gadget-page-always-on", "commands", an_always_on_gadget);
}

/// After a crash its card offers Retry.
#[test]
fn settings_gadgets_always_on_crash() {
    check_both("settings-gadgets-always-on-crash", |appearance| {
        settings_stored(
            appearance,
            "gadgets",
            Vec::new(),
            |gadgets| {
                an_always_on_gadget(gadgets);
                gadgets.set_crashes([("commands", "wasm trap")]);
            },
            None,
            Duration::ZERO,
        )
    });
}
