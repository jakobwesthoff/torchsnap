// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::test_support::ids::gid;
use torchsnap_core::gadget_source::source::DirectorySource;

use std::sync::LazyLock;

use super::*;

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
            api = "0.13"
            "#
    ))
    .expect("the manifest parses")
}

#[test]
fn natives_and_wasm_gadgets_are_described_and_internal_ones_left_out() {
    let sources = HashMap::from([
        (gid("clipboard-manager"), GadgetSourceKind::Builtin),
        (gid("commands"), GadgetSourceKind::Builtin),
        (gid("calculator"), GadgetSourceKind::System),
    ]);
    let manifests = HashMap::from([(gid("calculator"), manifest("calculator", "Calculator"))]);
    let page = SettingsPage {
        sections: Vec::new(),
    };
    let pages = HashMap::from([(gid("calculator"), page.clone())]);

    let described = describe(sources, &manifests, pages);

    let ids: Vec<&str> = described.iter().map(|gadget| gadget.id.as_str()).collect();
    assert_eq!(ids, ["calculator", "clipboard-manager"]);
    let calculator = &described[0];
    assert_eq!(calculator.version.as_deref(), Some("1.2.0"));
    assert_eq!(calculator.source, GadgetSourceKind::System);
    assert_eq!(calculator.settings_page, Some(page));
    let clipboard = &described[1];
    assert_eq!(clipboard.name, gadgets::clipboard::metadata().label);
    assert_eq!(clipboard.version, None);
    assert!(matches!(clipboard.icon, GadgetIconRef::Iconify(_)));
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
                api = "0.13"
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
    use torchsnap_core::gadget_source::source::ArchiveSource;
    use torchsnap_gadget_source::test_helpers::write_archive_declaring;

    let manifest = r#"
            [gadget]
            id = "pictured"
            name = "Pictured"
            description = "Has an icon file"
            version = "1.0.0"
            wasm = "pictured.wasm"
            icon = "icon.png"
            api = "0.13"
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
    let registry = torchsnap_core::gadget_source::source_registry::new_registry();
    registry
        .write()
        .expect("nothing else holds the registry")
        .insert(gid("pictured"), source);
    assert_eq!(
        registry_icon(&registry, &gid("pictured")),
        Some(b"picture".to_vec())
    );
    assert_eq!(registry_icon(&registry, &gid("absent")), None);
}

#[test]
fn enable_failure_events_and_lags_reach_the_model_and_shortcut_events_do_not() {
    assert_eq!(
        gadgets_change(Broadcast::Item(HostEvent::GadgetStatusChanged)),
        Some(GadgetsChange::StatusChanged)
    );
    assert_eq!(
        gadgets_change(Broadcast::Item(HostEvent::ShortcutProblemsChanged)),
        None
    );
    assert_eq!(
        gadgets_change(Broadcast::Lagged(2)),
        Some(GadgetsChange::Resync)
    );
}

// =========================================================
// The port over a running host
// =========================================================

use std::sync::Mutex;

use torchsnap_core::app_dirs::AppDirs;
use torchsnap_core::commands::types::NativeOutcome;
use torchsnap_core::frecency::FrecencyStore;
use torchsnap_core::gadget_host::ProvisioningContext;
use torchsnap_core::gadget_status::{HostNoteKind, HostNotes};
use torchsnap_core::gadgets::{ErasedSearch, Gadget, GadgetEffectSink};
use torchsnap_core::icons::IconCache;
use torchsnap_core::network::website_metadata::WebsiteMetadataService;
use torchsnap_core::settings::notifier::SettingsNotifier;

/// A native gadget that claims the search prefix `pr`, keeps what the
/// host hands it for reporting problems and notes, and answers the
/// statistics and action item `fail` with an error and `panic` with a
/// panic.
#[derive(Default)]
struct ProbeGadget {
    sink: Arc<Mutex<Option<Arc<dyn GadgetEffectSink>>>>,
    notes: Arc<Mutex<Option<HostNotes>>>,
}

impl ErasedSearch for ProbeGadget {
    fn execute(&self, _command: &str) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::none())
    }
}

impl Gadget for ProbeGadget {
    fn id(&self) -> &GadgetId {
        static ID: LazyLock<GadgetId> = LazyLock::new(|| gid("probe"));
        &ID
    }

    fn search_prefixes(&self) -> Arc<[String]> {
        Arc::from(["pr".to_owned()])
    }

    fn set_effect_sink(&self, sink: Arc<dyn GadgetEffectSink>) {
        *self.sink.lock().expect("no test thread panics holding it") = Some(sink);
    }

    fn set_host_notes(&self, notes: HostNotes) {
        *self.notes.lock().expect("no test thread panics holding it") = Some(notes);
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

    fn settings_action(&self, item: &str) -> anyhow::Result<SettingsActionReply> {
        match item {
            "fail" => Err(anyhow::anyhow!("the cache is locked")),
            "panic" => panic!("the gadget broke"),
            _ => Ok(SettingsActionReply {
                message: Some(format!("{item} done")),
                notice: None,
            }),
        }
    }
}

/// The port over a started host that holds a [`ProbeGadget`], with the
/// handles the gadget keeps. The directory and the event receiver live
/// as long as the fixture.
struct HostFixture {
    port: CoreGadgets,
    sink: Arc<Mutex<Option<Arc<dyn GadgetEffectSink>>>>,
    notes: Arc<Mutex<Option<HostNotes>>>,
    _dir: tempfile::TempDir,
    _events: broadcast::Receiver<HostEvent>,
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
    let (events, received) = broadcast::channel(8);
    let services: Arc<dyn torchsnap_core::host::HostServices> =
        Arc::new(crate::adapters::host_services::GpuiHostServices::new(
            AppDirs {
                home_dir: dir.path().into(),
                config_dir: dir.path().into(),
                data_dir: dir.path().into(),
                app_data_dir: dir.path().into(),
                app_cache_dir: dir.path().into(),
                log_dir: dir.path().into(),
            },
            None,
            main_thread,
            fake.platform(),
            Arc::new(crate::adapters::host_services::HotkeyHandlers::default()),
            events.clone(),
            crate::interaction::InteractionCounter::default(),
        ));
    let context = ProvisioningContext {
        services,
        store: Arc::clone(&store),
        frecency: Arc::clone(&frecency),
        icon_cache: Arc::new(IconCache::new(dir.path().join("icons"))),
        metadata_service: metadata,
        migration_limit: torchsnap_core::gadget_host::MIGRATION_TIMEOUT,
    };
    let gadget = ProbeGadget::default();
    let (sink, notes) = (Arc::clone(&gadget.sink), Arc::clone(&gadget.notes));
    let mut host = GadgetHost::new(store, frecency);
    host.register_with_caps::<ProbeGadget, _>(
        &gid("probe"),
        vec![],
        &context,
        None,
        |_caps| Ok(gadget),
        GadgetSourceKind::Builtin,
    )
    .expect("the gadget registers");
    host.initialize_and_start(context);
    let port = CoreGadgets::new(
        Arc::new(host),
        torchsnap_core::gadget_source::source_registry::new_registry(),
        events,
        dir.path(),
    );
    HostFixture {
        port,
        sink,
        notes,
        _dir: dir,
        _events: received,
    }
}

#[test]
fn a_problem_a_gadget_reports_is_listed_under_its_id() {
    let fixture = host_fixture();
    assert!(fixture.port.problems().is_empty());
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

    assert_eq!(
        fixture.port.problems(),
        BTreeMap::from([(gid("probe"), "the token expired".to_owned())])
    );
}

#[test]
fn the_host_notes_of_a_gadget_reach_the_port_as_their_texts_in_kind_order() {
    let fixture = host_fixture();
    assert!(fixture.port.host_notes().is_empty());
    let notes = fixture
        .notes
        .lock()
        .expect("no test thread panics holding it")
        .clone()
        .expect("the host handed the gadget its notes");

    notes.set(HostNoteKind::SlowCall, "calls run long");
    notes.set(HostNoteKind::Pictures, "pictures are held back");

    assert_eq!(
        fixture.port.host_notes(),
        BTreeMap::from([(
            gid("probe"),
            vec![
                "pictures are held back".to_owned(),
                "calls run long".to_owned()
            ]
        )])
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

#[test]
fn a_settings_action_gives_the_gadgets_reply() {
    let fixture = host_fixture();

    let reply = futures::executor::block_on(fixture.port.settings_action(&gid("probe"), "clear"))
        .expect("the gadget answers");

    assert_eq!(reply.message.as_deref(), Some("clear done"));
}

#[test]
fn a_settings_action_that_fails_shows_the_sentence_and_the_gadgets_error() {
    let fixture = host_fixture();

    let error = futures::executor::block_on(fixture.port.settings_action(&gid("probe"), "fail"))
        .expect_err("the gadget fails");

    assert_eq!(
        error.to_string(),
        "The gadget did not answer: the cache is locked"
    );
}

#[test]
fn a_settings_action_whose_gadget_panics_is_a_lost_answer() {
    let fixture = host_fixture();

    let error = futures::executor::block_on(fixture.port.settings_action(&gid("probe"), "panic"))
        .expect_err("the job panicked");

    let shown = error.to_string();
    assert!(shown.starts_with("The gadget did not answer: "), "{shown}");
    assert!(shown.contains("panic"), "{shown}");
}

// =========================================================
// The copy of a picked file
// =========================================================

fn picked(fixture: &HostFixture, name: &str, content: &[u8]) -> std::path::PathBuf {
    let from = fixture._dir.path().join("picked").join(name);
    std::fs::create_dir_all(from.parent().expect("a parent")).expect("mkdir");
    std::fs::write(&from, content).expect("write");
    from
}

fn copy_of(fixture: &HostFixture, key: &str) -> std::path::PathBuf {
    fixture
        ._dir
        .path()
        .join("gadget-home/probe/files")
        .join(key)
}

#[test]
fn a_picked_file_is_copied_into_the_files_folder_of_the_gadget() {
    let fixture = host_fixture();
    let from = picked(&fixture, "de-en.txt", b"Haus :: house");

    let stored = futures::executor::block_on(fixture.port.store_picked_file(
        &gid("probe"),
        "data-file",
        from.clone(),
    ))
    .expect("the copy works");

    assert_eq!(stored.name, "de-en.txt");
    assert_eq!(stored.size, 13);
    let now = torchsnap_core::time::now_unix_ms();
    assert!((now - 60_000..=now + 60_000).contains(&stored.picked_at));
    assert_eq!(
        std::fs::read(copy_of(&fixture, "data-file")).expect("the copy exists"),
        b"Haus :: house"
    );
    assert!(from.exists(), "the pick itself stays where it was");
}

#[test]
fn a_second_pick_replaces_the_copy_and_a_failed_one_keeps_it() {
    let fixture = host_fixture();
    let first = picked(&fixture, "a.txt", b"first");
    let second = picked(&fixture, "b.txt", b"second pick");
    futures::executor::block_on(
        fixture
            .port
            .store_picked_file(&gid("probe"), "data-file", first),
    )
    .expect("the first copy works");

    futures::executor::block_on(
        fixture
            .port
            .store_picked_file(&gid("probe"), "data-file", second),
    )
    .expect("the second copy works");
    assert_eq!(
        std::fs::read(copy_of(&fixture, "data-file")).expect("read"),
        b"second pick"
    );
    let failure = futures::executor::block_on(fixture.port.store_picked_file(
        &gid("probe"),
        "data-file",
        fixture._dir.path().join("picked/gone.txt"),
    ))
    .expect_err("the file is gone");

    assert!(failure.to_string().contains("copy the file"), "{failure}");
    assert_eq!(
        std::fs::read(copy_of(&fixture, "data-file")).expect("read"),
        b"second pick"
    );
}

#[test]
fn a_key_that_is_no_plain_name_has_no_place_for_a_copy() {
    let fixture = host_fixture();
    let from = picked(&fixture, "a.txt", b"x");

    for key in ["", "../escape", "a/b", ".hidden", "with space"] {
        let stored = futures::executor::block_on(fixture.port.store_picked_file(
            &gid("probe"),
            key,
            from.clone(),
        ))
        .expect_err(key);
        assert!(
            stored.to_string().contains("is no name for a file"),
            "{key}: {stored}"
        );
        let removed =
            futures::executor::block_on(fixture.port.remove_picked_file(&gid("probe"), key))
                .expect_err(key);
        assert!(
            removed.to_string().contains("is no name for a file"),
            "{key}: {removed}"
        );
    }
    assert!(!fixture._dir.path().join("gadget-home/escape").exists());
}

#[test]
fn a_removed_copy_is_gone_and_removing_again_is_fine() {
    let fixture = host_fixture();
    let from = picked(&fixture, "a.txt", b"x");
    futures::executor::block_on(
        fixture
            .port
            .store_picked_file(&gid("probe"), "data-file", from),
    )
    .expect("the copy works");

    futures::executor::block_on(fixture.port.remove_picked_file(&gid("probe"), "data-file"))
        .expect("removes");
    assert!(!copy_of(&fixture, "data-file").exists());
    futures::executor::block_on(fixture.port.remove_picked_file(&gid("probe"), "data-file"))
        .expect("a copy that is gone is deleted already");
}
