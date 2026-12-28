// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use serde_json::json;
use torchsnap_base::settings::SettingsInit;

/// A gadget the user installed.
const THE_USER: [&str; 1] = ["app-torchsnap-zerotier"];

fn named(gadgets: &[GadgetDescription], name: &str) -> GadgetDescription {
    gadgets
        .iter()
        .find(|gadget| gadget.name == name)
        .unwrap_or_else(|| panic!("{name} is listed"))
        .clone()
}

#[test]
fn the_gadgets_are_listed_by_name_as_the_app_lists_them() {
    let names: Vec<String> = described_gadgets(&THE_USER)
        .into_iter()
        .map(|gadget| gadget.name)
        .collect();

    assert_eq!(
        names,
        [
            "App Launcher",
            "Awake",
            "Bangs",
            "Calculator",
            "Calendar",
            "Clipboard",
            "Dictionary",
            "Emoji Picker",
            "Open URL",
            "System Commands",
            "System Settings",
            "Torchsnap Commands",
            "ZeroTier",
        ]
    );
}

#[test]
fn each_gadget_has_the_source_and_version_of_its_kind() {
    let listed = described_gadgets(&THE_USER);

    let clipboard = named(&listed, "Clipboard");
    assert_eq!(clipboard.source, GadgetSourceKind::Builtin);
    assert_eq!(clipboard.version, None, "a native gadget has the app's");

    let calculator = named(&listed, "Calculator");
    assert_eq!(calculator.source, GadgetSourceKind::System);
    assert_eq!(
        calculator.version.as_deref(),
        Some(
            manifest_of("app-torchsnap-calculator")
                .gadget
                .version
                .as_str()
        )
    );

    let zerotier = named(&listed, "ZeroTier");
    assert_eq!(zerotier.source, GadgetSourceKind::User);
    assert!(zerotier.permissions.is_some(), "its manifest grants some");
}

#[test]
fn a_gadget_of_the_user_is_listed_only_when_asked_for() {
    let listed = described_gadgets(&[]);

    assert!(listed.iter().all(|gadget| gadget.name != "ZeroTier"));
    assert_eq!(listed.len(), 12);
}

#[test]
fn the_pages_are_the_declared_ones() {
    let listed = described_gadgets(&THE_USER);

    assert_eq!(
        named(&listed, "Calculator").settings_page,
        manifest_of("app-torchsnap-calculator").settings_page
    );
    assert_eq!(
        named(&listed, "Clipboard").settings_page,
        Some(torchsnap_builtin_gadgets::clipboard::declared_settings_page()),
        "the native gadget hands the host its page"
    );
    assert_eq!(named(&listed, "App Launcher").settings_page, None);
}

/// The ids of the array `name` in `gadgets/bundled.toml`, sorted.
fn bundle_list(name: &str) -> Vec<String> {
    let list = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../gadgets/bundled.toml"),
    )
    .expect("the bundle list reads");
    let array = list
        .split(&format!("\n{name} = ["))
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .expect("the list has the array");
    let mut ids: Vec<String> = array
        .lines()
        .map(|line| line.trim().trim_end_matches(',').trim_matches('"'))
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect();
    ids.sort_unstable();
    ids
}

/// `gadgets/bundled.toml` is the one list of what ships. The ids of
/// [`BUNDLED`] are the ones its `gadgets` array holds, and [`ALWAYS_ON`]
/// is what `always_on` holds.
#[test]
fn the_bundled_gadgets_are_the_ones_the_bundle_lists() {
    let mut bundled = BUNDLED.to_vec();
    bundled.sort_unstable();

    assert_eq!(bundled, bundle_list("gadgets"));
    assert_eq!(bundle_list("always_on"), [ALWAYS_ON]);
}

#[test]
fn the_gadgets_start_with_the_defaults_their_manifests_and_the_clipboard_declare() {
    let defaults: HashMap<&str, Value> = first_start_settings(&THE_USER).into_iter().collect();

    assert_eq!(
        defaults.get("gadgets.app-torchsnap-calculator.retention_days"),
        Some(&json!(30)),
        "from the calculator's [settings]"
    );
    assert_eq!(
        defaults.get("gadgets.app-torchsnap-clipboard-manager.retention_days"),
        Some(&json!(30))
    );
    assert_eq!(
        defaults.get("gadgets.app-torchsnap-clipboard-manager.bring_to_front_on_paste"),
        Some(&json!(true))
    );
    assert!(
        first_start_settings(&[])
            .iter()
            .all(|(key, _)| !key.starts_with("gadgets.app-torchsnap-zerotier.")),
        "a gadget that is not installed has none"
    );
}

#[test]
fn a_change_that_installs_on_restart_has_the_manifests_name_and_version() {
    let change = installs_on_restart("app-torchsnap-hello-world");

    assert_eq!(change.kind, PendingKind::Installed);
    assert_eq!(change.name, "Hello World");
    assert_eq!(
        change.version.as_deref(),
        Some(
            manifest_of("app-torchsnap-hello-world")
                .gadget
                .version
                .as_str()
        )
    );
    assert_eq!(change.previous_version, None);
}

#[test]
fn the_template_gadget_installs_on_restart_with_its_description() {
    let change = installs_on_restart("com-example-template");

    assert_eq!(change.name, "Template Gadget");
    assert_eq!(
        change.description,
        "Starting point for new Torchsnap gadgets"
    );
}

#[test]
fn the_clipboard_starts_with_the_defaults_the_gadget_publishes() {
    let started: HashMap<&str, Value> = first_start_settings(&[]).into_iter().collect();
    let published = torchsnap_builtin_gadgets::clipboard::default_settings(SettingsInit::empty());

    let clipboard = torchsnap_builtin_gadgets::clipboard::metadata().id;
    let in_the_store: HashMap<String, Value> = published
        .entries()
        .iter()
        .map(|(key, value)| (format!("gadgets.{clipboard}.{key}"), value.clone()))
        .collect();
    let started_by_the_clipboard: HashMap<String, Value> = started
        .into_iter()
        .filter(|(key, _)| key.starts_with(&format!("gadgets.{clipboard}.")))
        .map(|(key, value)| (key.to_owned(), value))
        .collect();
    assert_eq!(started_by_the_clipboard, in_the_store);
}
