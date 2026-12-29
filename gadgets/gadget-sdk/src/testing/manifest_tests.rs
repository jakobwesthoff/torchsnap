// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's test reads its manifest the way the host does: a manifest
//! the host refuses fails `testing::start` with the host's words, and the
//! fakes hold the grants in the form the host compares.

use crate::test_support::without_views;
use std::path::PathBuf;

use torchsnap_gadget_ui::Cmd;

use super::*;
use crate::torchsnap::host::http::{HttpMethod, HttpRequest};
use crate::{Gadget, GadgetEvent, StartContext};

/// A gadget that does nothing; only its manifest matters here.
struct Plain;

impl Gadget for Plain {
    type Msg = ();

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<()>), String> {
        Ok((Plain, Cmd::none()))
    }

    fn update(&mut self, _event: GadgetEvent<()>) -> Cmd<()> {
        Cmd::none()
    }
}

without_views!(Plain);

/// A manifest with every field the host requires, with `gadget` appended
/// to its `[gadget]` table and `rest` after it. It declares the host's
/// `api` unless `gadget` declares one.
fn manifest(gadget: &str, rest: &str) -> String {
    let api = if gadget.contains("api = ") {
        String::new()
    } else {
        format!(
            "api = \"{}\"\n",
            torchsnap_gadget_manifest::api::GADGET_PACKAGE_API.track()
        )
    };
    format!(
        "[gadget]\nid = \"fixture\"\nname = \"Fixture\"\ndescription = \"A gadget of the SDK \
         harness tests\"\nversion = \"0.1.0\"\nwasm = \"fixture.wasm\"\nicon = \
         \"heroicons:beaker\"\n{api}{gadget}\n{rest}\n"
    )
}

/// A gadget directory under the system's temporary directory that holds
/// `text` as its manifest.
fn gadget_dir(name: &str, text: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "torchsnap-sdk-manifest-{name}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("creates the gadget directory");
    std::fs::write(dir.join("manifest.toml"), text).expect("writes the manifest");
    dir
}

/// What `testing::start` says for a gadget with `text` as its manifest,
/// with the directory removed again.
fn start_with_manifest(name: &str, text: &str) -> Result<(), String> {
    let dir = gadget_dir(name, text);
    let started = start_from::<Plain>(&dir).map(|_| ());
    crate::runtime::stop();
    std::fs::remove_dir_all(&dir).expect("removes the gadget directory");
    started
}

/// The host's text of a refusal: what follows `manifest.toml: ` in the
/// error of `testing::start`.
fn refusal(name: &str, text: &str) -> String {
    let error = start_with_manifest(name, text).expect_err("the host refuses the manifest");
    let (_, host) = error
        .split_once("manifest.toml: ")
        .unwrap_or_else(|| panic!("the error names the manifest: {error}"));
    host.to_owned()
}

/// The first line of [`refusal`], which the host shows on its Gadgets
/// page.
fn refusal_line(name: &str, text: &str) -> String {
    refusal(name, text)
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

// =========================================================
// One refusal of each class, in the host's words
// =========================================================

#[test]
fn a_schedules_table_fails_the_start_and_points_to_the_timer() {
    assert_eq!(
        refusal_line(
            "schedules",
            &manifest("", "[schedules.a]\ncron = \"* * * * *\"")
        ),
        "`[schedules]` and `[[tasks]]` are gone from the manifest: a gadget does periodic work \
         with `Sub::every` in its `subscriptions`"
    );
}

#[test]
fn a_tasks_array_fails_the_start_with_the_same_pointer() {
    assert_eq!(
        refusal_line(
            "tasks",
            &manifest("", "[[tasks]]\nid = \"a\"\nschedule = \"* * * * *\"")
        ),
        "`[schedules]` and `[[tasks]]` are gone from the manifest: a gadget does periodic work \
         with `Sub::every` in its `subscriptions`"
    );
}

#[test]
fn a_settings_item_on_an_undeclared_key_fails_the_start() {
    assert_eq!(
        refusal_line(
            "page-key",
            &manifest(
                "",
                "[[settings-page.section]]\ntitle = \"Main\"\n\
                 [[settings-page.section.item]]\ntype = \"toggle\"\nkey = \"missing\"\nlabel = \"L\""
            )
        ),
        "invalid settings page: section 1 \"Main\", item 1 (toggle \"missing\"): key \"missing\" \
         is not declared in [settings]"
    );
}

#[test]
fn a_view_item_naming_a_view_the_gadget_lacks_fails_the_start() {
    let error = start_with_manifest(
        "page-view",
        &manifest(
            "",
            "[[settings-page.section]]\ntitle = \"Main\"\n\
             [[settings-page.section.item]]\ntype = \"view\"\nview = \"recent\"",
        ),
    )
    .expect_err("the page names a view the gadget lacks");
    assert_eq!(
        error,
        "the settings page's view item names the view `recent`, which the gadget does not \
         define: list it in define_gadget!(.., views: [..])"
    );
}

#[test]
fn an_unknown_settings_item_type_fails_the_start() {
    assert_eq!(
        refusal_line(
            "page-type",
            &manifest(
                "",
                "[[settings-page.section]]\ntitle = \"Main\"\n\
                 [[settings-page.section.item]]\ntype = \"chart\""
            )
        ),
        "invalid settings page: section 1 \"Main\", item 1: unknown item type \"chart\""
    );
}

#[test]
fn a_wasm_path_outside_the_gadget_fails_the_start() {
    let text = manifest("", "").replace("fixture.wasm", "/abs.wasm");
    assert_eq!(
        refusal_line("wasm", &text),
        "invalid `gadget.wasm`: gadget file path `/abs.wasm` must be relative (no leading `/`)"
    );
}

#[test]
fn an_icon_path_outside_the_gadget_fails_the_start() {
    let text = manifest("", "").replace("heroicons:beaker", "../icon.webp");
    assert_eq!(
        refusal_line("icon", &text),
        "invalid `gadget.icon`: gadget file path `../icon.webp` escapes the gadget root"
    );
}

#[test]
fn a_migration_path_outside_the_gadget_fails_the_start() {
    assert_eq!(
        refusal_line(
            "migration",
            &manifest("", "[storage.sql]\nmigrations = [\"../x.sql\"]")
        ),
        "invalid `storage.sql.migrations` entry `../x.sql`: gadget file path `../x.sql` escapes \
         the gadget root"
    );
}

#[test]
fn a_manifest_without_api_fails_the_start() {
    let text = manifest("", "").replace(
        &format!(
            "api = \"{}\"\n",
            torchsnap_gadget_manifest::api::GADGET_PACKAGE_API.track()
        ),
        "",
    );
    let refused = refusal_line("no-api", &text);
    assert!(
        refused.contains("`[gadget] api` is missing") && refused.contains("cargo torchsnap build"),
        "{refused}"
    );
}

#[test]
fn an_api_that_is_no_major_minor_fails_the_start() {
    assert_eq!(
        refusal_line("api", &manifest("api = \"x\"", "")),
        "invalid manifest: `api` must look like `0.3` (major.minor), found `x`"
    );
}

#[test]
fn a_version_that_is_no_semantic_version_fails_the_start() {
    let text = manifest("", "").replace("version = \"0.1.0\"", "version = \"latest\"");
    assert_eq!(
        refusal_line("version", &text),
        "invalid `gadget.version`: `latest` is not a semantic version such as `1.2.0`: \
         unexpected character 'l' while parsing major version number"
    );
}

/// The host's line of a TOML error says only where; the lines below it,
/// which the harness keeps, say what.
#[test]
fn an_unknown_permission_key_fails_the_start_and_names_the_key() {
    let text = refusal(
        "permission-key",
        &manifest("", "[permissions]\nsql_storage = true"),
    );
    assert!(
        text.starts_with("invalid manifest: TOML parse error at line "),
        "{text}"
    );
    assert!(
        text.contains("unknown field `sql_storage`, expected one of"),
        "{text}"
    );
}

#[test]
fn a_permission_of_the_wrong_type_fails_the_start() {
    let text = refusal(
        "permission-type",
        &manifest("", "[permissions]\nclipboard = \"yes\""),
    );
    assert!(
        text.starts_with("invalid manifest: TOML parse error at line "),
        "{text}"
    );
    assert!(text.contains("expected a boolean"), "{text}");
}

#[test]
fn a_gadget_id_the_host_refuses_names_the_id_to_use() {
    let text = manifest("", "").replace("id = \"fixture\"", "id = \"app.calc\"");
    let refused = refusal("id", &text);
    assert!(refused.contains(", use `app-calc`"), "{refused}");
}

#[test]
fn the_error_names_the_manifest_the_host_refuses() {
    let error = start_with_manifest("names", &manifest("api = \"x\"", ""))
        .expect_err("the host refuses the manifest");
    assert!(
        error.starts_with("the host refuses ")
            && error.contains("manifest.toml: invalid manifest: `api`"),
        "{error}"
    );
}

// =========================================================
// Another gadget API
// =========================================================

/// The host does not enable a gadget for another API, and says why in
/// the words of its version check.
#[test]
fn a_gadget_for_another_api_fails_the_start() {
    let text = manifest("api = \"0.2\"", "");
    let host = torchsnap_gadget_manifest::Manifest::parse(&text)
        .expect("the header parses")
        .check_gadget_api()
        .expect_err("the host does not enable it")
        .to_string();
    assert_eq!(refusal("other-api", &text), host);
}

// =========================================================
// The grants in the host's form
// =========================================================

fn get(url: &str) -> HttpRequest {
    HttpRequest {
        url: url.to_owned(),
        method: HttpMethod::Get,
        headers: Vec::new(),
        body: None,
        timeout_ms: None,
        max_body_bytes: None,
        insecure_tls: false,
    }
}

/// The host holds an origin in its normal form, so one written with
/// capitals and a trailing slash grants the same origin.
#[test]
fn an_origin_grants_its_normal_form() {
    let dir = gadget_dir(
        "origin",
        &manifest(
            "",
            "[permissions.http]\norigins = [\"HTTPS://Example.com/\"]",
        ),
    );
    let loaded = fakes().load_manifest(&dir);
    std::fs::remove_dir_all(&dir).expect("removes the gadget directory");
    loaded.expect("the manifest loads");

    crate::imports::http::start(&get("https://example.com/x")).expect("the origin is granted");
}

/// The host compares schemes without regard to case.
#[test]
fn an_opener_scheme_in_capitals_grants_the_scheme() {
    let dir = gadget_dir(
        "scheme",
        &manifest("", "[permissions.opener]\nschemes = [\"HTTPS\"]"),
    );
    let loaded = fakes().load_manifest(&dir);
    std::fs::remove_dir_all(&dir).expect("removes the gadget directory");
    loaded.expect("the manifest loads");

    crate::opener::open_url("https://example.com").expect("the scheme is granted");
}

#[test]
fn an_app_command_runs_only_when_the_manifest_names_it() {
    let dir = gadget_dir(
        "app-commands",
        &manifest("", "[permissions]\napp-commands = [\"quit\"]"),
    );
    let fakes = fakes();
    let loaded = fakes.load_manifest(&dir);
    std::fs::remove_dir_all(&dir).expect("removes the gadget directory");
    loaded.expect("the manifest loads");

    crate::app_commands::quit().expect("quit is granted");
    let denied = |why: &str| Err(crate::app_commands::AppCommandError::Denied(why.to_owned()));
    assert_eq!(
        crate::app_commands::open_settings(),
        denied("open-settings not granted")
    );
    assert_eq!(
        crate::app_commands::check_for_updates(),
        denied("check-for-updates not granted")
    );
    assert_eq!(
        crate::app_commands::open_developer_tools(),
        denied("open-developer-tools not granted")
    );
    assert_eq!(fakes.app_commands(), [crate::testing::AppCommandCall::Quit]);
}

#[test]
fn a_manifest_without_app_commands_denies_every_command() {
    let dir = gadget_dir("no-app-commands", &manifest("", ""));
    let fakes = fakes();
    let loaded = fakes.load_manifest(&dir);
    std::fs::remove_dir_all(&dir).expect("removes the gadget directory");
    loaded.expect("the manifest loads");

    assert_eq!(
        crate::app_commands::quit(),
        Err(crate::app_commands::AppCommandError::Denied(
            "gadget manifest does not declare permissions.app-commands".to_owned()
        ))
    );
    assert!(fakes.app_commands().is_empty());
}

/// `Fakes::load_manifest` reads the manifest as `testing::start` does: a
/// refused manifest is an error and seeds nothing.
#[test]
fn loading_a_refused_manifest_fails_and_seeds_nothing() {
    let dir = gadget_dir(
        "load-refused",
        &manifest(
            "",
            "[settings]\nflag = true\n[permissions]\nclipboard = \"yes\"",
        ),
    );
    let fakes = fakes();
    let loaded = fakes.load_manifest(&dir);
    std::fs::remove_dir_all(&dir).expect("removes the gadget directory");

    let error = loaded.expect_err("the host refuses the manifest");
    assert!(error.starts_with("the host refuses "), "{error}");
    assert!(
        super::state::with(|s| s.settings.is_empty()),
        "no setting is seeded"
    );
    assert!(
        super::state::with(|s| s.permissions.is_none()),
        "no grant is seeded"
    );
}

#[test]
fn a_manifest_grants_the_system_actions_it_names() {
    use crate::system_actions::SystemAction;
    use crate::torchsnap::host::system_actions::SystemAction as Wit;

    let dir = gadget_dir(
        "system-actions",
        &manifest("", "[permissions]\nsystem-actions = [\"sleep\"]"),
    );
    let loaded = fakes().load_manifest(&dir);
    std::fs::remove_dir_all(&dir).expect("removes the gadget directory");
    loaded.expect("the manifest loads");

    crate::imports::system_actions::start(Wit::Sleep).expect("sleep is granted");
    let denied = crate::imports::system_actions::start(Wit::Restart).expect_err("not granted");
    assert!(matches!(
        denied,
        crate::torchsnap::host::requests::StartError::Denied(why) if why == "restart not granted"
    ));

    crate::testing::Fakes::current().set_system_actions(&[SystemAction::Restart]);
    let missing = crate::imports::system_actions::start(Wit::Sleep).expect_err("not offered");
    assert!(matches!(
        missing,
        crate::torchsnap::host::requests::StartError::Other(why)
            if why == "this computer does not offer sleep"
    ));
}

#[test]
fn a_manifest_with_the_dark_mode_key_grants_reading_and_setting_it() {
    let dir = gadget_dir(
        "dark-mode",
        &manifest("", "[permissions]\ndark-mode = true"),
    );
    let loaded = fakes().load_manifest(&dir);
    std::fs::remove_dir_all(&dir).expect("removes the gadget directory");
    loaded.expect("the manifest loads");

    assert_eq!(crate::dark_mode::get(), Some(false));
    crate::imports::dark_mode::start_set(true).expect("granted");
}

#[test]
#[should_panic(expected = "refuses this gadget at load: it imports `dark-mode`")]
fn a_manifest_without_the_dark_mode_key_refuses_the_gadget() {
    let dir = gadget_dir(
        "no-dark-mode",
        &manifest("", "[permissions]\nclipboard = true"),
    );
    let loaded = fakes().load_manifest(&dir);
    std::fs::remove_dir_all(&dir).expect("removes the gadget directory");
    loaded.expect("the manifest loads");

    crate::dark_mode::get();
}

#[test]
fn the_launchables_key_grants_the_kinds_it_names_and_no_other() {
    use crate::imports::launchables::{self, LaunchableKind};

    let dir = gadget_dir(
        "launchables",
        &manifest("", "[permissions]\nlaunchables = [\"settings-pane\"]"),
    );
    let loaded = fakes().load_manifest(&dir);
    std::fs::remove_dir_all(&dir).expect("removes the gadget directory");
    loaded.expect("the manifest loads");

    launchables::start_list(LaunchableKind::SettingsPane).expect("granted");
    launchables::open(LaunchableKind::SettingsPane, "id").expect("granted");
    assert!(matches!(
        launchables::start_list(LaunchableKind::Application),
        Err(crate::torchsnap::host::requests::StartError::Denied(why))
            if why == "application not granted"
    ));
    assert!(matches!(
        launchables::open(LaunchableKind::Application, "id"),
        Err(launchables::LaunchablesError::Denied(why)) if why == "application not granted"
    ));
}

#[test]
#[should_panic(expected = "refuses this gadget at load: it imports `launchables`")]
fn a_manifest_without_the_launchables_key_refuses_the_gadget() {
    let dir = gadget_dir(
        "no-launchables",
        &manifest("", "[permissions]\nclipboard = true"),
    );
    let loaded = fakes().load_manifest(&dir);
    std::fs::remove_dir_all(&dir).expect("removes the gadget directory");
    loaded.expect("the manifest loads");

    crate::launchables::open(crate::launchables::LaunchableKind::Application, "id").ok();
}
