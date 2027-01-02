// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::gid;
use torchsnap_base::settings::page::SettingsPage;
use torchsnap_gadget_services::gadget_source::source::DirectorySource;

use std::sync::LazyLock;

use super::*;
use anyhow::Context as _;

fn manifest(id: &str, name: &str) -> Manifest {
    Manifest::parse(&format!(
        r#"
            [gadget]
            id = "{id}"
            name = "{name}"
            description = "Evaluates expressions"
            version = "1.2.0"
            wasm = "{id}.wasm"
            icon = "heroicons:calculator"
            api = "0.19"
            "#
    ))
    .expect("the manifest parses")
}

#[test]
fn gadgets_with_a_manifest_are_described_and_others_left_out() {
    let sources = HashMap::from([
        (
            gid("app-torchsnap-clipboard-manager"),
            GadgetSourceKind::User,
        ),
        (gid("commands"), GadgetSourceKind::System),
        (gid("app-torchsnap-calculator"), GadgetSourceKind::System),
    ]);
    let page = SettingsPage {
        sections: Vec::new(),
    };
    let mut calculator = manifest("app-torchsnap-calculator", "Calculator");
    calculator.settings_page = Some(page.clone());
    let manifests = HashMap::from([
        (gid("app-torchsnap-calculator"), calculator),
        (
            gid("app-torchsnap-clipboard-manager"),
            manifest("app-torchsnap-clipboard-manager", "Clipboard"),
        ),
    ]);

    let described = describe(sources, &manifests, |id| *id == "app-torchsnap-calculator");

    let ids: Vec<&str> = described.iter().map(|gadget| gadget.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "app-torchsnap-calculator",
            "app-torchsnap-clipboard-manager"
        ]
    );
    let calculator = &described[0];
    assert!(calculator.always_on);
    assert!(!described[1].always_on);
    assert_eq!(calculator.version, "1.2.0");
    assert_eq!(calculator.source, GadgetSourceKind::System);
    assert_eq!(calculator.settings_page, Some(page));
    let clipboard = &described[1];
    assert_eq!(clipboard.name, "Clipboard");
    assert!(matches!(&clipboard.icon, GadgetIcon::Hero(name) if name == "calculator"));
    assert_eq!(clipboard.settings_page, None);
}

fn gadget_dir(icon: &str, files: &[(&str, &[u8])]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a temp dir");
    std::fs::write(
        dir.path().join("manifest.toml"),
        format!(
            r#"
                [gadget]
                id = "pictured"
                name = "Pictured"
                description = "Has an icon file"
                version = "1.0.0"
                wasm = "pictured.wasm"
                icon = "{icon}"
                api = "0.19"
                "#
        ),
    )
    .expect("the manifest is written");
    std::fs::write(dir.path().join("pictured.wasm"), b"").expect("the wasm is written");
    for (path, bytes) in files {
        let path = dir.path().join(path);
        std::fs::create_dir_all(path.parent().expect("a file has a parent"))
            .expect("the folder is created");
        std::fs::write(path, bytes).expect("the file is written");
    }
    dir
}

#[test]
fn an_asset_icon_reads_the_file_from_the_gadgets_source() {
    let dir = gadget_dir("assets/icon.webp", &[("assets/icon.webp", b"picture")]);
    let source = DirectorySource::open(dir.path()).expect("the gadget opens");
    assert_eq!(icon_bytes(&source), Some(b"picture".to_vec()));
}

#[test]
fn the_icon_file_is_read_under_the_icon_size_limit() {
    use super::super::recording_source::RecordingSource;

    let source = RecordingSource::new("assets/icon.png", b"picture");

    assert_eq!(icon_bytes(&source), Some(b"picture".to_vec()));
    assert_eq!(
        source.capped_reads(),
        [(
            "assets/icon.png".to_owned(),
            gadget_icon::MAX_FILE_BYTES as u64
        )]
    );
    assert!(source.uncapped_reads().is_empty());
}

#[test]
fn an_icon_entry_that_declares_an_absurd_size_is_read_without_panicking() {
    use torchsnap_gadget_services::gadget_source::source::ArchiveSource;
    use torchsnap_gadget_services::gadget_source::test_helpers::write_archive_declaring;

    let manifest = r#"
            [gadget]
            id = "pictured"
            name = "Pictured"
            description = "Has an icon file"
            version = "1.0.0"
            wasm = "pictured.wasm"
            icon = "icon.png"
            api = "0.19"
        "#;
    let (_dir, path) = write_archive_declaring(manifest, "icon.png", b"picture", u64::MAX);
    let source = ArchiveSource::open(&path).expect("the archive opens");

    assert_eq!(icon_bytes(&source), Some(b"picture".to_vec()));
}

#[test]
fn a_missing_icon_file_gives_none() {
    let dir = gadget_dir("assets/icon.webp", &[]);
    let source = DirectorySource::open(dir.path()).expect("the gadget opens");
    assert_eq!(icon_bytes(&source), None);
}

#[test]
fn a_heroicon_has_no_image_file() {
    let dir = gadget_dir("heroicons:cube", &[("assets/icon.webp", b"picture")]);
    let source = DirectorySource::open(dir.path()).expect("the gadget opens");
    assert_eq!(icon_bytes(&source), None);
}

#[test]
fn a_data_url_icon_gives_the_bytes_of_its_payload() {
    // The payload carries `/` and `+`, which the manifest's path check
    // must let through.
    let dir = gadget_dir("data:image/png;base64,//+/cGljdHVyZQ==", &[]);
    let source = DirectorySource::open(dir.path()).expect("the gadget opens");
    assert_eq!(
        icon_bytes(&source),
        Some(vec![255, 255, 191, 112, 105, 99, 116, 117, 114, 101])
    );
}

#[test]
fn a_data_url_that_is_no_image_gives_none() {
    let dir = gadget_dir("data:text/plain;base64,cGljdHVyZQ==", &[]);
    let source = DirectorySource::open(dir.path()).expect("the gadget opens");
    assert_eq!(icon_bytes(&source), None);
}

#[test]
fn an_emoji_icon_has_no_image_file() {
    let dir = gadget_dir("emoji:🧮", &[("emoji:🧮", b"picture")]);
    let source = DirectorySource::open(dir.path()).expect("the gadget opens");
    assert_eq!(icon_bytes(&source), None);
}

#[test]
fn a_gadget_that_did_not_start_shows_its_sentence_and_the_whole_chain() {
    let error = Err::<(), _>(std::io::Error::other("no such file"))
        .context("read the component")
        .context("instantiate the gadget")
        .expect_err("the chain fails");

    assert_eq!(
        start_failure(error).to_string(),
        "The gadget did not start: instantiate the gadget: read the component: no such file"
    );
}

#[test]
fn a_gadget_call_that_failed_shows_its_sentence_and_the_whole_chain() {
    let error = Err::<(), _>(std::io::Error::other("no such method"))
        .context("call the gadget")
        .expect_err("the call fails");

    assert_eq!(
        answer_failure(error).to_string(),
        "The gadget did not answer: call the gadget: no such method"
    );
}

#[test]
fn a_gadget_call_that_was_lost_shows_its_sentence_and_the_error() {
    assert_eq!(
        lost_answer(std::io::Error::other("task cancelled")).to_string(),
        "The gadget did not answer: task cancelled"
    );
}

#[test]
fn the_port_reads_by_gadget_id_and_knows_no_other() {
    let dir = gadget_dir("icon.png", &[("icon.png", b"picture")]);
    let source: Arc<dyn GadgetSource> =
        Arc::new(DirectorySource::open(dir.path()).expect("the gadget opens"));
    let registry = Arc::new(std::collections::HashMap::from([(gid("pictured"), source)]));
    assert_eq!(
        registry_icon(&registry, &gid("pictured")),
        Some(b"picture".to_vec())
    );
    assert_eq!(registry_icon(&registry, &gid("absent")), None);
}

// =========================================================
// The port over a running host
// =========================================================

use std::sync::Mutex;

use futures::executor::block_on;
use torchsnap_gadget_services::host_api::gadget_status::GadgetStatus;

use torchsnap_base::app_dirs::AppDirs;
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_gadget_host::ProvisioningContext;
use torchsnap_gadget_services::host_api::commands::types::ActionOutcome;
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, GadgetEffectSink};
use torchsnap_gadget_services::host_api::gadget_status::{HostNoteKind, HostNotes};
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_services::images::icons::IconCache;
use torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService;

/// A gadget that claims the search prefix `pr` and answers the
/// statistics and action item `fail` with an error and `panic` with a
/// panic.
struct ProbeGadget;

impl Gadget for ProbeGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("probe"));
        &ID
    }

    fn search_prefixes(&self) -> Arc<[String]> {
        Arc::from(["pr".to_owned()])
    }

    /// One fact: the item's name and 3.
    fn stats(&self, item: &str) -> anyhow::Result<torchsnap_gadget_ui::wire::TreeJson> {
        use torchsnap_ui_kit::components::{Fact, FactValue, Facts, STATS_TEXT_SIZE, facts};
        use torchsnap_ui_kit::text::Line;
        match item {
            "fail" => Err(anyhow::anyhow!("the disk is gone")),
            "panic" => panic!("the gadget broke"),
            _ => {
                let tree = facts::<String>(Facts {
                    size: STATS_TEXT_SIZE,
                    ..Facts::new(vec![Fact {
                        label: Line::sanitized(item),
                        value: FactValue::Text(Line::sanitized("3")),
                    }])
                });
                Ok(torchsnap_gadget_ui::wire::TreeJson::from_json(
                    serde_json::to_string(&tree).expect("a facts tree writes"),
                ))
            }
        }
    }

    /// The item `stamp` answers the number of the click's stamp.
    fn settings_action(
        &self,
        item: &str,
        stamp: Option<UserStamp>,
    ) -> anyhow::Result<ActionOutcome> {
        match item {
            "stamp" => Ok(saying(format!("{:?}", stamp.map(|stamp| stamp.value)))),
            "fail" => Err(anyhow::anyhow!("the cache is locked")),
            "panic" => panic!("the gadget broke"),
            "quiet" => Ok(ActionOutcome::none()),
            _ => Ok(saying(format!("{item} done"))),
        }
    }

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<ActionOutcome> {
        Ok(ActionOutcome::none())
    }
}

/// An answer whose `show-message` is the failure `text`.
fn saying(text: String) -> ActionOutcome {
    ActionOutcome {
        effects: vec![torchsnap_gadget_ui::Effect::ShowMessage(text)],
        ..ActionOutcome::none()
    }
}

/// The port over a started host that holds a [`ProbeGadget`], with the
/// handles the gadget keeps. The directory lives as long as the fixture.
struct HostFixture {
    port: CoreGadgets,
    sink: Arc<Mutex<Option<Arc<dyn GadgetEffectSink>>>>,
    notes: Arc<Mutex<Option<HostNotes>>>,
    _dir: tempfile::TempDir,
}

fn host_fixture() -> HostFixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = crate::adapters::core::open_settings(dir.path()).expect("settings open");
    let notifier = Arc::new(SettingsNotifier::new());
    let frecency = Arc::new(
        FrecencyStore::open(dir.path(), &notifier, store.as_ref()).expect("frecency opens"),
    );
    let metadata = Arc::new(
        WebsiteMetadataService::new(dir.path().join("website-metadata"), &notifier, 30)
            .expect("metadata service starts"),
    );
    let fake = torchsnap_platform::fake::Fake::new();
    let (main_thread, _recorder) = crate::bridge::main_thread::MainThread::recording();
    let services = Arc::new(crate::adapters::host_services::GpuiHostServices::new(
        main_thread,
        fake.platform(),
        Arc::new(crate::adapters::host_services::HotkeyHandlers::default()),
        crate::services::interaction::InteractionCounter::default(),
        crate::adapters::launchables::unused(&fake.platform()),
    ));
    let dirs = AppDirs {
        home_dir: dir.path().into(),
        config_dir: dir.path().into(),
        data_dir: dir.path().into(),
        app_config_dir: dir.path().into(),
        app_data_dir: dir.path().into(),
        app_cache_dir: dir.path().into(),
        log_dir: dir.path().into(),
    };
    let context = ProvisioningContext {
        paths: Arc::new(dirs.platform_paths()),
        dirs: Arc::new(dirs),
        store: Arc::clone(&store),
        frecency: Arc::clone(&frecency),
        icon_cache: Arc::new(IconCache::new(dir.path().join("icons"))),
        metadata_service: metadata,
        migration_limit: torchsnap_gadget_host::MIGRATION_TIMEOUT,
        command_profile: torchsnap_gadget_services::caps::CommandProfile::macos(
            std::env::temp_dir(),
        ),
    };
    // What the host gives the gadget for reporting problems and notes.
    let sink: Arc<Mutex<Option<Arc<dyn GadgetEffectSink>>>> = Arc::default();
    let notes: Arc<Mutex<Option<HostNotes>>> = Arc::default();
    let mut host = GadgetHost::new(store, frecency, services.clone(), services);
    host.register_with_caps::<ProbeGadget, _>(
        &gid("probe"),
        vec![],
        &context,
        None,
        |_caps, links| {
            *sink.lock().expect("no test thread panics holding it") = Some(links.effects);
            *notes.lock().expect("no test thread panics holding it") = Some(links.notes);
            Ok(ProbeGadget)
        },
        GadgetSourceKind::System,
    )
    .expect("the gadget registers");
    host.initialize();
    let port = CoreGadgets::new(Arc::new(host), Arc::default());
    HostFixture {
        port,
        sink,
        notes,
        _dir: dir,
    }
}

#[test]
fn a_problem_a_gadget_reports_is_listed_under_its_id() {
    let fixture = host_fixture();
    assert!(fixture.port.status().is_empty());
    let mut changes = fixture.port.status_changes();
    assert_eq!(block_on(changes.next()), Some(BTreeMap::new()));
    let sink = fixture
        .sink
        .lock()
        .expect("no test thread panics holding it")
        .clone()
        .expect("the host handed the gadget its sink");

    sink.apply(
        &gid("probe"),
        None,
        vec![torchsnap_gadget_ui::Effect::ReportProblem(
            "the token expired".to_owned(),
        )],
    );

    let expected = BTreeMap::from([(
        gid("probe"),
        GadgetStatus {
            problem: Some("the token expired".to_owned()),
            ..GadgetStatus::default()
        },
    )]);
    assert_eq!(fixture.port.status(), expected);
    assert_eq!(block_on(changes.next()), Some(expected));
}

#[test]
fn the_host_notes_of_a_gadget_reach_the_port_in_kind_order() {
    let fixture = host_fixture();
    assert!(fixture.port.status().is_empty());
    let notes = fixture
        .notes
        .lock()
        .expect("no test thread panics holding it")
        .clone()
        .expect("the host handed the gadget its notes");

    notes.set(HostNoteKind::SlowCall, "calls run long");
    notes.set(HostNoteKind::Pictures, "pictures are held back");

    let status = fixture.port.status();
    assert_eq!(
        status["probe"].host_notes.values().collect::<Vec<_>>(),
        ["pictures are held back", "calls run long"]
    );
}

#[test]
fn the_prefixes_of_a_gadget_come_from_the_host_and_an_unknown_gadget_has_none() {
    let fixture = host_fixture();

    let claims = fixture.port.prefixes(&gid("probe"));

    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].prefix, "pr");
    assert_eq!(claims[0].lost_to, None);
    assert!(fixture.port.prefixes(&gid("absent")).is_empty());
}

#[test]
fn a_statistics_item_gives_its_rows() {
    let fixture = host_fixture();

    let tree = futures::executor::block_on(fixture.port.stats(&gid("probe"), "totals"))
        .expect("the gadget answers");

    let mut texts = Vec::new();
    tree.walk(&mut |node| {
        if let torchsnap_ui_kit::Primitive::Text(text) = node {
            texts.push(text.text.as_str().to_owned());
        }
    });
    assert_eq!(texts, ["totals", "3"]);
}

#[test]
fn a_statistics_item_that_fails_shows_the_sentence_and_the_gadgets_error() {
    let fixture = host_fixture();

    let error = futures::executor::block_on(fixture.port.stats(&gid("probe"), "fail"))
        .expect_err("the gadget fails");

    assert_eq!(
        error.to_string(),
        "The gadget did not answer: the disk is gone"
    );
}

#[test]
fn a_statistics_item_of_a_gadget_the_host_lacks_is_a_failed_answer() {
    let fixture = host_fixture();

    let error = futures::executor::block_on(fixture.port.stats(&gid("absent"), "totals"))
        .expect_err("no gadget answers");

    assert_eq!(
        error.to_string(),
        "The gadget did not answer: unknown gadget source: absent"
    );
}

#[test]
fn a_statistics_item_whose_gadget_panics_is_a_lost_answer() {
    let fixture = host_fixture();

    let error = futures::executor::block_on(fixture.port.stats(&gid("probe"), "panic"))
        .expect_err("the job panicked");

    let shown = error.to_string();
    assert!(shown.starts_with("The gadget did not answer: "), "{shown}");
    assert!(shown.contains("panic"), "{shown}");
}

/// The click on an action's button.
#[expect(
    clippy::disallowed_methods,
    reason = "the test stands in for the user's click"
)]
fn click() -> UserActivation {
    UserActivation::from_user_input(crate::test_support::interaction::stamp())
}

#[test]
fn a_settings_action_that_shows_a_message_fails_with_it_alone() {
    let fixture = host_fixture();

    let answer = futures::executor::block_on(fixture.port.settings_action(
        &gid("probe"),
        "clear",
        click(),
    ));

    assert_eq!(answer, Err(PortError::new("clear done")));
}

#[test]
fn a_settings_action_takes_the_stamp_of_its_click_to_the_gadget() {
    let fixture = host_fixture();
    let click = click();

    let answer =
        futures::executor::block_on(fixture.port.settings_action(&gid("probe"), "stamp", click));

    assert_eq!(
        answer,
        Err(PortError::new(format!("{:?}", Some(click.stamp().value))))
    );
}

#[test]
fn a_settings_action_that_fails_shows_the_sentence_and_the_gadgets_error() {
    let fixture = host_fixture();

    let error =
        futures::executor::block_on(fixture.port.settings_action(&gid("probe"), "fail", click()))
            .expect_err("the gadget fails");

    assert_eq!(
        error.to_string(),
        "The gadget did not answer: the cache is locked"
    );
}

#[test]
fn a_settings_action_whose_gadget_panics_is_a_lost_answer() {
    let fixture = host_fixture();

    let error = futures::executor::block_on(fixture.port.settings_action(
        &gid("probe"),
        "panic",
        click(),
    ))
    .expect_err("the job panicked");

    let shown = error.to_string();
    assert!(shown.starts_with("The gadget did not answer: "), "{shown}");
    assert!(shown.contains("panic"), "{shown}");
}

/// What the page shows under the action `item` of a gadget of a real host.
async fn error_on_the_page(item: &str, cx: &mut gpui::TestAppContext) -> Option<String> {
    use crate::windows::settings::page_view::PageSource as _;
    use gpui::AppContext as _;
    // The call runs on a thread the test's executor does not know.
    cx.executor().allow_parking();
    let HostFixture { port, _dir, .. } = host_fixture();
    let running = cx.update(|cx| {
        let settings = crate::test_support::settings::settings_model(
            crate::test_support::settings::FakeSettings::new([]),
            cx,
        );
        let model = cx.new(|cx| {
            crate::models::gadgets::GadgetsModel::with_pool(
                Arc::new(port),
                settings.clone(),
                crate::bridge::call::BlockingPool::TEST_EXECUTOR,
                cx,
            )
        });
        crate::windows::settings::sources::gadget::GadgetSource::new(gid("probe"), settings, model)
            .run(item, cx)
    });
    running.await.err().map(|error| error.to_string())
}

#[gpui::test]
async fn the_page_shows_the_gadgets_own_text_alone_and_a_failed_call_with_its_sentence(
    cx: &mut gpui::TestAppContext,
) {
    for (item, shown) in [
        ("clear", Some("clear done")),
        (
            "fail",
            Some("The gadget did not answer: the cache is locked"),
        ),
        ("quiet", None),
    ] {
        assert_eq!(
            error_on_the_page(item, cx).await.as_deref(),
            shown,
            "{item}"
        );
    }
}

#[test]
fn a_gadget_without_a_description_is_logged() {
    let sources = std::collections::HashMap::from([(
        crate::test_support::ids::gid("forgotten"),
        GadgetSourceKind::System,
    )]);

    let records = crate::test_support::log_capture::logged_during(|| {
        let described = describe(sources, &Default::default(), |_| false);
        assert!(described.is_empty(), "it cannot be listed");
    });

    let [record] = records.as_slice() else {
        panic!("one record: {records:?}");
    };
    assert_eq!(record.level, log::Level::Warn);
    assert_eq!(record.field("gadget"), "forgotten", "{record:?}");
}
