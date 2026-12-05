// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `GadgetsPort` over core's `GadgetHost` and the WASM source registry.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use futures::future::BoxFuture;
use futures::stream::BoxStream;
use futures::{FutureExt as _, StreamExt as _};
use tokio::sync::broadcast;
use torchsnap_core::error::SharedError;
use torchsnap_core::gadget_host::{GadgetHost, LoadFailure};
use torchsnap_core::gadgets::{self, GadgetMetadata, PrefixClaim, SettingsActionReply, StatLine};
use torchsnap_core::host::HostEvent;
use torchsnap_core::settings::page::SettingsPage;
use torchsnap_core::wasm::manifest::{GadgetIcon, Manifest};
use torchsnap_core::wasm::source::{GadgetSource, GadgetSourceKind};
use torchsnap_core::wasm::source_registry::GadgetSourceRegistry;

use crate::bridge::pump::{self, Broadcast};
use crate::ports::PortError;
use crate::ports::gadgets::{GadgetDescription, GadgetIconRef, GadgetsChange, GadgetsPort};
use crate::shared::gadget_icon;

/// The native gadgets Settings list. The commands and system-commands
/// gadgets have no metadata: they are internal and always on.
fn native_metadata() -> [GadgetMetadata; 3] {
    [
        gadgets::app_launcher::metadata(),
        gadgets::clipboard::metadata(),
        gadgets::system_preferences::metadata(),
    ]
}

pub struct CoreGadgets {
    host: Arc<GadgetHost>,
    registry: GadgetSourceRegistry,
    /// The host's events, as `HostServices::emit` sends them.
    events: broadcast::Sender<HostEvent>,
}

impl CoreGadgets {
    pub fn new(
        host: Arc<GadgetHost>,
        registry: GadgetSourceRegistry,
        events: broadcast::Sender<HostEvent>,
    ) -> Self {
        Self {
            host,
            registry,
            events,
        }
    }
}

/// Describes each gadget of `sources` that Settings list, sorted by name.
fn describe(
    sources: HashMap<String, GadgetSourceKind>,
    manifests: &HashMap<String, Manifest>,
    mut pages: HashMap<String, SettingsPage>,
) -> Vec<GadgetDescription> {
    let natives = native_metadata();
    let mut described: Vec<GadgetDescription> = sources
        .into_iter()
        .filter_map(|(id, source)| {
            let settings_page = pages.remove(&id);
            if let Some(manifest) = manifests.get(&id) {
                return Some(GadgetDescription {
                    name: manifest.gadget.name.clone(),
                    description: manifest.gadget.description.clone(),
                    icon: GadgetIconRef::Manifest(manifest.gadget.icon.clone()),
                    version: Some(manifest.gadget.version.clone()),
                    source,
                    permissions: manifest.permissions.clone(),
                    database_bytes: torchsnap_core::gadget_install::review::database_bytes(
                        manifest,
                    ),
                    settings_page,
                    id,
                });
            }
            let native = natives.iter().find(|native| native.id == id)?;
            Some(GadgetDescription {
                name: native.label.to_owned(),
                description: native.description.to_owned(),
                icon: GadgetIconRef::Iconify(native.icon),
                version: None,
                source,
                permissions: None,
                database_bytes: None,
                settings_page,
                id,
            })
        })
        .collect();
    described.sort_by_key(|gadget| gadget.name.to_lowercase());
    described
}

/// The host events the gadgets model reacts to.
fn gadgets_change(item: Broadcast<HostEvent>) -> Option<GadgetsChange> {
    match item {
        Broadcast::Item(HostEvent::GadgetStatusChanged) => Some(GadgetsChange::StatusChanged),
        Broadcast::Item(HostEvent::ShortcutProblemsChanged) => None,
        Broadcast::Lagged(_) => Some(GadgetsChange::Resync),
    }
}

/// The bytes of the image `source`'s manifest names as its icon: a file
/// of the gadget, or the payload of a `data:` URL.
fn icon_bytes(source: &dyn GadgetSource) -> Option<Vec<u8>> {
    let GadgetIcon::Asset(path) = &source.manifest().gadget.icon else {
        return None;
    };
    if path.starts_with("emoji:") {
        return None;
    }
    if path.starts_with("data:") {
        return gadget_icon::data_url_bytes(path).or_else(|| {
            log::warn!("the icon of the gadget is no base64 image data URL within the size limit");
            None
        });
    }
    // The icon limit also bounds the read, so an entry that expands
    // beyond it fails instead of filling memory.
    source
        .read_file_capped(path, gadget_icon::MAX_FILE_BYTES as u64)
        .inspect_err(|error| log::warn!("reading the icon file {path} failed: {error:#}"))
        .ok()
}

/// The icon file of the gadget `id` in `registry`.
fn registry_icon(registry: &GadgetSourceRegistry, id: &str) -> Option<Vec<u8>> {
    // The lock is released before the read: a source may be slow.
    let source = registry
        .read()
        // Entries are inserted whole, so a poisoned map is intact.
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(id)
        .cloned()?;
    icon_bytes(source.as_ref())
}

impl GadgetsPort for CoreGadgets {
    fn list(&self) -> Vec<GadgetDescription> {
        let manifests: HashMap<String, Manifest> = self
            .registry
            .read()
            // A writer that panicked left the map itself intact: entries
            // are inserted whole.
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .map(|(id, source)| (id.clone(), source.manifest().clone()))
            .collect();
        describe(
            self.host.gadget_sources(),
            &manifests,
            self.host.settings_pages(),
        )
    }

    fn changes(&self) -> BoxStream<'static, GadgetsChange> {
        pump::broadcast_stream(self.events.subscribe())
            .filter_map(|item| async move { gadgets_change(item) })
            .boxed()
    }

    fn enable_failures(&self) -> BTreeMap<String, String> {
        self.host.enable_failures()
    }

    fn crashes(&self) -> BTreeMap<String, String> {
        self.host.crashes()
    }

    fn problems(&self) -> BTreeMap<String, String> {
        self.host.problems()
    }

    fn host_notes(&self) -> BTreeMap<String, Vec<String>> {
        self.host
            .host_notes()
            .into_iter()
            .map(|(id, notes)| (id, notes.into_iter().map(|note| note.text).collect()))
            .collect()
    }

    fn prefixes(&self, id: &str) -> Vec<PrefixClaim> {
        self.host.prefixes(id)
    }

    fn load_failures(&self) -> Vec<LoadFailure> {
        self.host.load_failures().to_vec()
    }

    fn retry_enable(&self, id: &str) -> Result<(), PortError> {
        self.host.retry_enable(id).map_err(start_failure)
    }

    fn icon_image(&self, id: &str) -> Option<Vec<u8>> {
        registry_icon(&self.registry, id)
    }

    fn stats(&self, id: &str, item: &str) -> BoxFuture<'static, Result<Vec<StatLine>, PortError>> {
        let host = self.host.clone();
        let (id, item) = (id.to_owned(), item.to_owned());
        let job = torchsnap_core::runtime::spawn_blocking(move || host.stats(&id, &item));
        answer_of(job).boxed()
    }

    fn settings_action(
        &self,
        id: &str,
        item: &str,
    ) -> BoxFuture<'static, Result<SettingsActionReply, PortError>> {
        let host = self.host.clone();
        let (id, item) = (id.to_owned(), item.to_owned());
        let job = torchsnap_core::runtime::spawn_blocking(move || host.settings_action(&id, &item));
        answer_of(job).boxed()
    }
}

/// What the page reads of a gadget call that ran on the blocking pool.
async fn answer_of<T, E>(
    job: impl std::future::Future<Output = Result<anyhow::Result<T>, E>>,
) -> Result<T, PortError>
where
    E: std::error::Error + Send + Sync + 'static,
{
    match job.await {
        Ok(Ok(answer)) => Ok(answer),
        Ok(Err(error)) => Err(answer_failure(error)),
        Err(error) => Err(lost_answer(error)),
    }
}

/// The enable that did not start the gadget.
fn start_failure(error: anyhow::Error) -> PortError {
    PortError::caused_by("The gadget did not start", error)
}

/// A gadget call that ended in an error.
fn answer_failure(error: anyhow::Error) -> PortError {
    PortError::caused_by("The gadget did not answer", error)
}

/// A gadget call whose job did not finish.
fn lost_answer(error: impl std::error::Error + Send + Sync + 'static) -> PortError {
    PortError::caused_by("The gadget did not answer", SharedError::new(error))
}

#[cfg(test)]
mod tests {
    use anyhow::Context as _;
    use torchsnap_core::wasm::source::DirectorySource;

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
            "#
        ))
        .expect("the manifest parses")
    }

    #[test]
    fn natives_and_wasm_gadgets_are_described_and_internal_ones_left_out() {
        let sources = HashMap::from([
            ("clipboard-manager".to_owned(), GadgetSourceKind::Builtin),
            ("commands".to_owned(), GadgetSourceKind::Builtin),
            ("calculator".to_owned(), GadgetSourceKind::System),
        ]);
        let manifests = HashMap::from([(
            "calculator".to_owned(),
            manifest("calculator", "Calculator"),
        )]);
        let page = SettingsPage {
            sections: Vec::new(),
        };
        let pages = HashMap::from([("calculator".to_owned(), page.clone())]);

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
        use torchsnap_core::wasm::manifest::test_helpers::write_archive_declaring;
        use torchsnap_core::wasm::source::ArchiveSource;

        let manifest = r#"
            [gadget]
            id = "pictured"
            name = "Pictured"
            description = "Has an icon file"
            version = "1.0.0"
            wasm = "pictured.wasm"
            icon = "icon.png"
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
        let registry = torchsnap_core::wasm::source_registry::new_registry();
        registry
            .write()
            .expect("nothing else holds the registry")
            .insert("pictured".to_owned(), source);
        assert_eq!(
            registry_icon(&registry, "pictured"),
            Some(b"picture".to_vec())
        );
        assert_eq!(registry_icon(&registry, "absent"), None);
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
        fn id(&self) -> &str {
            "probe"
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

        fn stats(&self, item: &str) -> anyhow::Result<Vec<StatLine>> {
            match item {
                "fail" => Err(anyhow::anyhow!("the disk is gone")),
                "panic" => panic!("the gadget broke"),
                _ => Ok(vec![StatLine {
                    label: item.to_owned(),
                    value: "3".to_owned(),
                }]),
            }
        }

        fn settings_action(&self, item: &str) -> anyhow::Result<SettingsActionReply> {
            match item {
                "fail" => Err(anyhow::anyhow!("the cache is locked")),
                "panic" => panic!("the gadget broke"),
                _ => Ok(SettingsActionReply {
                    message: Some(format!("{item} done")),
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
        };
        let gadget = ProbeGadget::default();
        let (sink, notes) = (Arc::clone(&gadget.sink), Arc::clone(&gadget.notes));
        let mut host = GadgetHost::new(store, frecency);
        host.register_with_caps::<ProbeGadget, _>(
            "probe",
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
            torchsnap_core::wasm::source_registry::new_registry(),
            events,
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
            "probe",
            None,
            vec![torchsnap_gadget_ui::Effect::ReportProblem(
                "the token expired".to_owned(),
            )],
        );

        assert_eq!(
            fixture.port.problems(),
            BTreeMap::from([("probe".to_owned(), "the token expired".to_owned())])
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
                "probe".to_owned(),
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

        let claims = fixture.port.prefixes("probe");

        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].prefix, "pr");
        assert_eq!(claims[0].lost_to, None);
        assert!(fixture.port.prefixes("absent").is_empty());
    }

    #[test]
    fn a_statistics_item_gives_its_rows() {
        let fixture = host_fixture();

        let rows = futures::executor::block_on(fixture.port.stats("probe", "totals"))
            .expect("the gadget answers");

        assert_eq!(
            rows,
            [StatLine {
                label: "totals".to_owned(),
                value: "3".to_owned()
            }]
        );
    }

    #[test]
    fn a_statistics_item_that_fails_shows_the_sentence_and_the_gadgets_error() {
        let fixture = host_fixture();

        let error = futures::executor::block_on(fixture.port.stats("probe", "fail"))
            .expect_err("the gadget fails");

        assert_eq!(
            error.to_string(),
            "The gadget did not answer: the disk is gone"
        );
    }

    #[test]
    fn a_statistics_item_of_a_gadget_the_host_lacks_is_a_failed_answer() {
        let fixture = host_fixture();

        let error = futures::executor::block_on(fixture.port.stats("absent", "totals"))
            .expect_err("no gadget answers");

        assert_eq!(
            error.to_string(),
            "The gadget did not answer: unknown gadget source: absent"
        );
    }

    #[test]
    fn a_statistics_item_whose_gadget_panics_is_a_lost_answer() {
        let fixture = host_fixture();

        let error = futures::executor::block_on(fixture.port.stats("probe", "panic"))
            .expect_err("the job panicked");

        let shown = error.to_string();
        assert!(shown.starts_with("The gadget did not answer: "), "{shown}");
        assert!(shown.contains("panic"), "{shown}");
    }

    #[test]
    fn a_settings_action_gives_the_gadgets_reply() {
        let fixture = host_fixture();

        let reply = futures::executor::block_on(fixture.port.settings_action("probe", "clear"))
            .expect("the gadget answers");

        assert_eq!(reply.message.as_deref(), Some("clear done"));
    }

    #[test]
    fn a_settings_action_that_fails_shows_the_sentence_and_the_gadgets_error() {
        let fixture = host_fixture();

        let error = futures::executor::block_on(fixture.port.settings_action("probe", "fail"))
            .expect_err("the gadget fails");

        assert_eq!(
            error.to_string(),
            "The gadget did not answer: the cache is locked"
        );
    }

    #[test]
    fn a_settings_action_whose_gadget_panics_is_a_lost_answer() {
        let fixture = host_fixture();

        let error = futures::executor::block_on(fixture.port.settings_action("probe", "panic"))
            .expect_err("the job panicked");

        let shown = error.to_string();
        assert!(shown.starts_with("The gadget did not answer: "), "{shown}");
        assert!(shown.contains("panic"), "{shown}");
    }
}
