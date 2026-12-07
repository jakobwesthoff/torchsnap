// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The settings page of the dictionary gadget. The page is the one
//! `gadgets/dictionary/manifest.toml` declares, and the status view is
//! drawn from the kit's components the way `StatusView` of
//! `gadgets/dictionary/src/settings_view.rs` draws it: each function names
//! the gadget function it follows.

use std::sync::Arc;

use gpui::{
    App, AppContext as _, HeadlessAppContext, Window, WindowAppearance, WindowHandle, px, size,
};
use image::RgbaImage;
use serde_json::json;
use torchsnap_core::gadget_source::source::GadgetSourceKind;
use torchsnap_ui::test_support::screenshot::{Scene, capture};
use torchsnap_ui::theme::Theme;
use torchsnap_ui_kit::components::{
    Button, Fact, FactValue, Facts, FactsLayout, STATS_TEXT_SIZE, button, facts,
};
use torchsnap_ui_kit::primitives::{DivProps, IconProps, Layout, TextProps};
use torchsnap_ui_kit::text::{Block, Line};
use torchsnap_ui_kit::tokens::{Align, Axis, Color, IconSize, Step, TextSize, Weight};
use torchsnap_ui_kit::{Actions, Icon, Primitive, Space};

use super::{
    FakeGadgets, FakeSettings, Settings, WINDOW_SIZE, bindings, check_both, fixture_gadgets,
    install_fixture, native,
};
use crate::ports::gadgets::GadgetDescription;
use crate::ports::launcher::{UpdateEntry, ViewImages, ViewMessage, ViewTree};
use crate::test_support::repository_gadgets::manifest_of;

/// What the page's status view shows.
#[derive(Clone, Copy)]
enum State {
    /// No data, no file.
    Empty,
    /// A file is chosen and its data is installed.
    Installed,
    /// A file is chosen and the import job runs.
    Importing,
    /// The word list downloads.
    Downloading,
    /// A file is chosen and the last import of it failed.
    Failed,
}

fn text(content: &str, size: TextSize, weight: Weight, color: Color) -> Primitive<String> {
    Primitive::from(TextProps {
        text: Block::sanitized(content),
        size,
        weight,
        color,
        ..TextProps::default()
    })
}

fn row(children: Vec<Primitive<String>>) -> Primitive<String> {
    Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Horizontal,
            align: Align::Center,
            gap: Space::Points(8.0),
            wrap: true,
            ..Layout::default()
        },
        children,
        ..DivProps::default()
    })
}

/// `installed_facts` of the gadget's status view. The gadget shows the
/// import as a relative time, which would change with the day the test
/// runs, so the scene writes a date.
fn installed_facts() -> Vec<Primitive<String>> {
    let fact = |label: &str, value: &str| Fact {
        label: Line::sanitized(label),
        value: FactValue::Text(Line::sanitized(value)),
    };
    vec![
        row(vec![
            Primitive::from(IconProps {
                icon: Icon::HeroIcon("check-circle".into()),
                size: IconSize::Md,
                color: Color::Success(Step::of(9)),
                color_in: Default::default(),
                label: None,
            }),
            text(
                "Ding 2026-12-03",
                TextSize::Base,
                Weight::Semibold,
                Color::Text,
            ),
        ]),
        facts(Facts {
            layout: FactsLayout::Cells,
            size: STATS_TEXT_SIZE,
            ..Facts::new(vec![
                fact("Entries", "414,846"),
                fact("Headwords", "205,088"),
                fact("Imported", "7 Dec 2026"),
                fact("Store size", "114 MB"),
            ])
        }),
    ]
}

/// `running` of the gadget's status view: the spinner and the title over
/// the card `jobs::progress_card` builds, or over the bar of a download.
fn running(state: State) -> Vec<Primitive<String>> {
    use torchsnap_ui_kit::components::{progress, spinner, status_line};
    let (title, bar) = match state {
        State::Downloading => ("Downloading the word list…", progress(None, None)),
        _ => (
            "Importing the dictionary…",
            Primitive::from(DivProps {
                layout: Layout {
                    axis: Axis::Vertical,
                    gap: Space::Points(8.0),
                    ..Layout::default()
                },
                children: vec![
                    progress(None, Some(120_000.0 / 205_088.0)),
                    status_line(Line::sanitized("120,000 of 205,088 headwords")),
                ],
                ..DivProps::default()
            }),
        ),
    };
    vec![
        row(vec![
            spinner(),
            text(title, TextSize::Base, Weight::Semibold, Color::Text),
        ]),
        bar,
    ]
}

/// `failure` of the gadget's status view: the reason and the Retry button.
fn failure() -> Vec<Primitive<String>> {
    vec![
        text(
            "The last import failed: The word list is incomplete: the header promises 205088 \
             entries and the file holds 120311",
            TextSize::Sm,
            Weight::Regular,
            Color::Danger(Step::of(11)),
        ),
        row(vec![button(Button::new(
            "retry",
            Line::sanitized("Retry"),
            Actions::new().primary("Retry", "retry".to_owned()),
        ))]),
    ]
}

/// `view` of the gadget's status view in `state`.
fn status_tree(state: State) -> Arc<ViewTree> {
    let parts = match state {
        State::Empty => vec![text(
            "No dictionary installed",
            TextSize::Sm,
            Weight::Regular,
            Color::TextSecondary,
        )],
        State::Installed => installed_facts(),
        State::Importing | State::Downloading => running(state),
        State::Failed => {
            let mut parts = vec![text(
                "No dictionary installed",
                TextSize::Sm,
                Weight::Regular,
                Color::TextSecondary,
            )];
            parts.extend(failure());
            parts
        }
    };
    let tree = Primitive::from(DivProps {
        layout: Layout {
            axis: Axis::Vertical,
            gap: Space::Points(10.0),
            ..Layout::default()
        },
        children: parts,
        ..DivProps::default()
    });
    Arc::new(ViewTree::from_checked(
        tree,
        |_| Default::default(),
        |_| std::collections::HashMap::new(),
    ))
}

fn settings_dictionary(appearance: WindowAppearance, state: State) -> RgbaImage {
    let resources = tempfile::tempdir().expect("tempdir");
    std::fs::write(resources.path().join("ACKNOWLEDGEMENTS.txt"), "notices")
        .expect("create the acknowledgements file");
    let resources_path = resources.path().to_owned();
    let mut described = fixture_gadgets();
    described.push(GadgetDescription {
        settings_page: manifest_of("dictionary").settings_page,
        source: GadgetSourceKind::System,
        version: Some("0.1.0".to_owned()),
        description: "Look up German and English words in the Ding word list".to_owned(),
        ..native("dictionary", "Dictionary")
    });
    let gadgets = FakeGadgets::new(described);
    let script = gadgets.clone();
    let stored = match state {
        State::Empty | State::Downloading => Vec::new(),
        State::Installed | State::Failed | State::Importing => vec![(
            "gadgets.dictionary.data-file",
            json!({ "name": "de-en.txt.gz", "size": 9_147_781, "picked_at": 1_765_100_000_000_i64 }),
        )],
    };
    capture(Scene::new(
        size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1 + 300.0)),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(bindings());
            install_fixture(&resources_path, FakeSettings::new(stored), gadgets, cx);
        },
        move |window: &mut Window, cx: &mut App| {
            let gadgets = crate::windows::settings::gadgets_model(cx);
            cx.new(|cx| Settings::new(Some("dictionary".to_owned()), gadgets, window, cx))
        },
        move |cx: &mut HeadlessAppContext, _: &WindowHandle<Settings>| {
            cx.run_until_parked();
            let session = script
                .settings_view_session("status")
                .expect("the page opened the view");
            script.send_to_settings_view(
                "status",
                ViewMessage::Update {
                    session: session.id,
                    version: 1,
                    tree: Some(status_tree(state)),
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
            cx.run_until_parked();
        },
    ))
}

#[test]
fn settings_dictionary_empty() {
    check_both("settings-dictionary-empty", |appearance| {
        settings_dictionary(appearance, State::Empty)
    });
}

#[test]
fn settings_dictionary_installed() {
    check_both("settings-dictionary-installed", |appearance| {
        settings_dictionary(appearance, State::Installed)
    });
}

#[test]
fn settings_dictionary_importing() {
    check_both("settings-dictionary-importing", |appearance| {
        settings_dictionary(appearance, State::Importing)
    });
}

#[test]
fn settings_dictionary_downloading() {
    check_both("settings-dictionary-downloading", |appearance| {
        settings_dictionary(appearance, State::Downloading)
    });
}

#[test]
fn settings_dictionary_failed() {
    check_both("settings-dictionary-failed", |appearance| {
        settings_dictionary(appearance, State::Failed)
    });
}
