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
use torchsnap_core::settings::page::{ChoiceOption, Item, Section, SettingsPage};
use torchsnap_core::wasm::source::GadgetSourceKind;
use torchsnap_platform::Platform;
use torchsnap_ui::test_support::screenshot::{Scene, Tolerance, assert_matches_reference, capture};
use torchsnap_ui::theme::Theme;

use super::{Settings, WINDOW_SIZE, bindings};
use crate::app_state::{AppState, Models};
use crate::models::launcher_session::LauncherSession;
use crate::ports::gadgets::GadgetDescription;
use crate::test_support::gadgets::{FakeGadgets, gadgets_model, native};
use crate::test_support::settings::{FakeSettings, settings_model};
use crate::test_support::shortcuts::FakeShortcuts;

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

/// The app state over fakes holding the fixture, with the models the
/// window reads.
fn install_fixture(cx: &mut App) {
    let settings = settings_model(FakeSettings::new([]), cx);
    let gadgets = gadgets_model(FakeGadgets::new(fixture_gadgets()), settings.clone(), cx);
    let launcher_session = cx.new(|_| LauncherSession::default());
    let mut state = AppState::new(Platform::unsupported());
    state.models = Some(Models {
        settings,
        gadgets,
        launcher_session,
    });
    cx.set_global(state);
    crate::shortcuts::init(FakeShortcuts::new([]), cx);
    crate::test_support::maintenance::install_fake(cx);
    cx.set_global(crate::models::login_item::PoolOverride::test_executor());
}

fn settings_image(appearance: WindowAppearance, section: &'static str) -> RgbaImage {
    capture(Scene {
        size: size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)),
        appearance,
        setup: |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(bindings());
            install_fixture(cx);
        },
        build: move |window: &mut Window, cx: &mut App| {
            let gadgets = super::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some(section.to_owned()), gadgets, window, cx))
        },
        drive: |cx: &mut HeadlessAppContext, _: &WindowHandle<Settings>| {
            cx.run_until_parked();
        },
        view: std::marker::PhantomData,
    })
}

fn check(section: &'static str) {
    for (suffix, appearance) in [
        ("light", WindowAppearance::Light),
        ("dark", WindowAppearance::Dark),
    ] {
        assert_matches_reference(
            &references(),
            &format!("settings-{section}-{suffix}"),
            &settings_image(appearance, section),
            Tolerance::EXACT,
        );
    }
}

#[test]
fn settings_general() {
    check("general");
}

#[test]
fn settings_gadgets() {
    check("gadgets");
}

#[test]
fn settings_builtin_gadget_page() {
    check("calculator");
}

#[test]
fn settings_wasm_gadget_page() {
    check("weather");
}
