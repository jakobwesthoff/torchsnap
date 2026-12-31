// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use global_hotkey::hotkey::HotKey as Shortcut;
use torchsnap_base::settings::memory::MemorySettings;
use torchsnap_base::unicode::Utf16Positions;
use torchsnap_gadget_manifest::test_support::{entry as address, gid};
use torchsnap_gadget_services::host_api::commands::types::{
    CatalogEntry, NativeOutcome, ScoredEntry,
};
use torchsnap_gadget_services::host_api::gadget_contract::Search;
use torchsnap_gadget_services::host_api::search_order::SearchOrder;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::{Actions, Slot};

// ---- LoadFailure -----------------------------------------

#[test]
fn a_load_failure_reason_is_the_root_cause_not_the_loader_steps() {
    let error = anyhow::anyhow!("manifest.toml is not valid")
        .context("read the manifest")
        .context("build the gadget");

    let failure = LoadFailure::new("Weather".to_owned(), None, error);

    assert_eq!(failure.reason(), "manifest.toml is not valid");
}

#[test]
fn a_load_failure_reason_is_one_trimmed_line() {
    let error = anyhow::anyhow!("  TOML parse error at line 1\n  | broken\n");

    let failure = LoadFailure::new("Weather".to_owned(), None, error);

    assert_eq!(failure.reason(), "TOML parse error at line 1");
}

#[test]
fn a_load_failure_reason_of_an_empty_message_is_empty() {
    let failure = LoadFailure::new("Weather".to_owned(), None, anyhow::anyhow!(""));

    assert_eq!(failure.reason(), "");
}

#[test]
fn a_load_failure_keeps_the_whole_chain_and_the_typed_cause() {
    let io = std::io::Error::new(std::io::ErrorKind::NotFound, "no such file");
    let error = anyhow::Error::new(io).context("open the archive");

    let failure = LoadFailure::new("notes.tsgadget".to_owned(), None, error);

    assert_eq!(failure.error.to_string(), "open the archive: no such file");
    assert!(torchsnap_base::error::find_source::<std::io::Error>(&**failure.error).is_some());
}

// -------------------------------------------------------
// Mock Gadget
//
// Configurable stub implementing `Gadget` for unit tests.
// Each field controls a specific trait method's return
// value. Defaults produce an empty, enabled, prefix-free
// gadget.
// -------------------------------------------------------

pub(super) struct MockGadget {
    id: GadgetId,
    enabled: bool,
    prefixes: Vec<String>,
    views: Vec<torchsnap_gadget_ui::ViewInfo>,
    searches: std::sync::atomic::AtomicUsize,
    /// `search` panics from this call on, counted from 1.
    panics_from_search: Option<usize>,
    panics_in_entries: bool,
    catalog_entries: Vec<CatalogEntry>,
    search_response: Option<GadgetResponse>,
    may_offer_inline: bool,
    answers_root_query: bool,
    execute_response: NativeOutcome,
    settings_page: Option<torchsnap_base::settings::page::SettingsPage>,
}

impl MockGadget {
    pub(super) fn new(id: &str) -> Self {
        Self {
            id: gid(id),
            enabled: true,
            prefixes: vec![],
            views: vec![],
            searches: std::sync::atomic::AtomicUsize::new(0),
            panics_from_search: None,
            panics_in_entries: false,
            catalog_entries: vec![],
            search_response: None,
            may_offer_inline: false,
            answers_root_query: true,
            execute_response: NativeOutcome::none(),
            settings_page: None,
        }
    }

    fn with_settings_page(mut self, page: torchsnap_base::settings::page::SettingsPage) -> Self {
        self.settings_page = Some(page);
        self
    }

    pub(super) fn with_prefixes(mut self, prefixes: &[&str]) -> Self {
        self.prefixes = prefixes.iter().map(|s| s.to_string()).collect();
        self
    }

    /// Views by name and prefix, as the gadget would describe them.
    pub(super) fn with_views(mut self, views: &[(&str, Option<&str>)]) -> Self {
        self.views = views
            .iter()
            .map(|(name, prefix)| {
                torchsnap_gadget_ui::ViewInfo::new(*name, prefix.map(str::to_owned), false)
            })
            .collect();
        self
    }

    pub(super) fn panicking_from_search(mut self, call: usize) -> Self {
        self.panics_from_search = Some(call);
        self
    }

    pub(super) fn panicking_in_entries(mut self) -> Self {
        self.panics_in_entries = true;
        self
    }

    pub(super) fn with_catalog_entries(mut self, entries: Vec<CatalogEntry>) -> Self {
        self.catalog_entries = entries;
        self
    }

    /// How many times `search` ran.
    pub(super) fn searches(&self) -> usize {
        self.searches.load(Ordering::SeqCst)
    }

    fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(super) fn with_search_response(mut self, response: GadgetResponse) -> Self {
        self.search_response = Some(response);
        self
    }

    /// The gadget may offer an inline view, as one with the
    /// `inline-view` permission.
    pub(super) fn with_inline_permission(mut self) -> Self {
        self.may_offer_inline = true;
        self
    }

    /// The manifest says `[query] root = false`.
    pub(super) fn leaving_the_root_search(mut self) -> Self {
        self.answers_root_query = false;
        self
    }

    pub(super) fn with_execute_response(mut self, response: NativeOutcome) -> Self {
        self.execute_response = response;
        self
    }
}

impl Gadget for MockGadget {
    fn id(&self) -> &GadgetId {
        &self.id
    }

    fn may_offer_inline(&self) -> bool {
        self.may_offer_inline
    }

    fn answers_root_query(&self) -> bool {
        self.answers_root_query
    }

    fn search_prefixes(&self) -> Arc<[String]> {
        Arc::from(self.prefixes.as_slice())
    }

    fn views(&self) -> Arc<[torchsnap_gadget_ui::ViewInfo]> {
        Arc::from(self.views.as_slice())
    }

    fn settings_page(&self) -> Option<torchsnap_base::settings::page::SettingsPage> {
        self.settings_page.clone()
    }
}

impl Search for MockGadget {
    fn entries(&self) -> Arc<[CatalogEntry]> {
        assert!(!self.panics_in_entries, "gadget bug in entries");
        Arc::from(self.catalog_entries.as_slice())
    }

    fn search(
        &self,
        _query: &str,
        _matched_prefix: Option<&str>,
        _order: SearchOrder,
    ) -> Option<GadgetResponse> {
        let call = self.searches.fetch_add(1, Ordering::SeqCst) + 1;
        assert!(
            self.panics_from_search.is_none_or(|first| call < first),
            "gadget bug in search"
        );
        self.search_response.clone()
    }

    fn execute(&self, _command: &str, _stamp: Option<UserStamp>) -> anyhow::Result<NativeOutcome> {
        Ok(self.execute_response.clone())
    }
}

/// Helper to build a `ScoredEntry` with minimal boilerplate.
pub(super) fn scored_entry(id: &str, score: u32) -> ScoredEntry {
    ScoredEntry {
        id: ItemId::new(id),
        title: id.to_string(),
        subtitle: None,
        icon: None,
        score,
        title_positions: Utf16Positions::empty(),
        subtitle_positions: Utf16Positions::empty(),
        actions: Actions::new(),
    }
}

// ---- the catalog of a WASM gadget -----------------------

/// app-torchsnap-hello-world's catalog entry, as a native gadget returns it.
fn greeting_entry() -> CatalogEntry {
    CatalogEntry {
        id: ItemId::new("greet"),
        title: "Say Hello".to_owned(),
        subtitle: Some("Hello World WASM gadget".to_owned()),
        icon: Some(
            torchsnap_gadget_services::host_api::entry_icon::EntryIcon::Hero(
                "hand-raised".to_owned(),
            ),
        ),
        keywords: vec!["hello".into(), "greet".into(), "test".into()],
        actions: Actions::new().primary("Run", "\"Greet\"".to_owned()),
    }
}

/// The compile cache of the gadget `source` holds, shared by every test
/// that builds a bridge over this content and compiled before the first of
/// them gets it.
fn shared_compile_cache(
    source: &Arc<dyn torchsnap_gadget_services::gadget_source::source::GadgetSource + Send + Sync>,
) -> std::path::PathBuf {
    let wasm = source.read_wasm().unwrap_or_default();
    torchsnap_test_support::compile_cache::dir_for(&wasm, |dir| {
        let mut cached = torchsnap_gadget_runtime::runtime::CachedComponent::new(
            torchsnap_gadget_runtime::runtime::WasmRuntime::new(
                torchsnap_gadget_runtime::runtime::Compiler::InProcess,
            )
            .expect("runtime"),
            torchsnap_base::console::testing::quiet_console(),
            Arc::clone(source),
            dir.to_path_buf(),
        );
        // A gadget that does not compile fails in the test that enables it.
        drop(cached.acquire());
    })
}

/// The committed catalog-gadget fixture, enabled: it publishes the same
/// entry at enable.
fn catalog_fixture(dir: &std::path::Path) -> torchsnap_gadget_runtime::bridge::WasmGadgetBridge {
    use torchsnap_gadget_services::gadget_source::source::GadgetSource;
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../torchsnap-gadget-runtime/tests/fixtures/catalog-gadget");
    let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
        torchsnap_gadget_services::gadget_source::source::DirectorySource::open(&fixture)
            .expect("open the fixture"),
    );
    let compile_cache = shared_compile_cache(&source);
    let bridge = torchsnap_gadget_runtime::bridge::WasmGadgetBridge::new(
        source.manifest().clone(),
        torchsnap_gadget_runtime::runtime::WasmRuntime::new(
            torchsnap_gadget_runtime::runtime::Compiler::InProcess,
        )
        .expect("runtime"),
        torchsnap_base::console::testing::quiet_console(),
        source,
        dir,
        compile_cache,
        Arc::default(),
    )
    .expect("bridge");
    Gadget::enable(&bridge).expect("the fixture enables");
    bridge
}

#[test]
fn a_published_wasm_catalog_matches_like_the_same_native_catalog() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let mut native = MockGadget::new("catalog-gadget");
    native.catalog_entries = vec![greeting_entry()];
    let native: Arc<dyn Gadget> = Arc::new(native);
    let wasm = catalog_fixture(tmp.path());
    let wasm: Arc<dyn Gadget> = Arc::new(wasm);
    let (frecency, _dir) = FrecencyStore::for_tests();
    frecency.record(&address("catalog-gadget", "greet"));

    let search = |gadget: &Arc<dyn Gadget>, query: &str| {
        let hits = catalog_rows(
            &torchsnap_base::console::testing::quiet_console(),
            std::slice::from_ref(gadget),
            &frecency,
            query,
        );
        // Everything a row shows. The commands are left out: the two
        // gadgets encode them differently.
        hits.into_iter()
            .map(|hit| {
                let labels: Vec<_> = hit
                    .inner
                    .actions
                    .iter()
                    .map(|(slot, action)| (slot, action.label.clone()))
                    .collect();
                (
                    hit.source.clone(),
                    hit.inner.id.clone(),
                    hit.inner.title.clone(),
                    hit.inner.subtitle.clone(),
                    format!("{:?}", hit.inner.icon),
                    hit.inner.score,
                    hit.inner.title_positions.0.clone(),
                    hit.inner.subtitle_positions.0.clone(),
                    labels,
                )
            })
            .collect::<Vec<_>>()
    };
    for query in ["hello", "say", "greet", "test", "sh", "nothing-like-it"] {
        assert_eq!(search(&wasm, query), search(&native, query), "{query}");
    }

    // The values the native path gives, pinned: a title match is
    // highlighted, a keyword match is not, and the use above lifts the
    // score.
    let hits = catalog_rows(
        &torchsnap_base::console::testing::quiet_console(),
        &[Arc::clone(&wasm)],
        &frecency,
        "hello",
    );
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].source, "catalog-gadget");
    assert_eq!(hits[0].inner.title_positions.0, vec![4, 5, 6, 7, 8]);
    let unlifted = {
        let (fresh, _fresh_dir) = FrecencyStore::for_tests();
        catalog_rows(
            &torchsnap_base::console::testing::quiet_console(),
            &[Arc::clone(&wasm)],
            &fresh,
            "hello",
        )[0]
        .inner
        .score
    };
    assert!(hits[0].inner.score > unlifted, "the use lifts the score");
    let keyword = catalog_rows(
        &torchsnap_base::console::testing::quiet_console(),
        &[Arc::clone(&wasm)],
        &frecency,
        "test",
    );
    assert_eq!(keyword.len(), 1);
    assert!(keyword[0].inner.title_positions.0.is_empty());
    wasm.disable();
}

#[test]
fn a_native_catalog_title_is_cleaned_before_its_highlight_is_matched() {
    // A zero-width space and a bidi override ahead of the match: the row
    // draws the cleaned title, so the highlight counts its characters.
    let mut native = MockGadget::new("apps");
    native.catalog_entries = vec![CatalogEntry {
        title: "\u{200b}\u{202e}Safari".to_owned(),
        ..greeting_entry()
    }];
    let native: Arc<dyn Gadget> = Arc::new(native);
    let (frecency, _dir) = FrecencyStore::for_tests();

    let hits = catalog_rows(
        &torchsnap_base::console::testing::quiet_console(),
        &[native],
        &frecency,
        "saf",
    );

    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].inner.title, "Safari");
    assert_eq!(hits[0].inner.title_positions.0, vec![0, 1, 2]);
}

#[test]
fn a_decomposed_title_lights_the_letters_the_query_matched() {
    // Every grapheme of this title starts with an ASCII char, so nucleo
    // reads it byte by byte. The combining acute after `e` is one UTF-16
    // unit, so "noir" sits at units 6 to 9 of what the row draws.
    let mut native = MockGadget::new("apps");
    native.catalog_entries = vec![CatalogEntry {
        title: "Cafe\u{301} noir".to_owned(),
        ..greeting_entry()
    }];
    let native: Arc<dyn Gadget> = Arc::new(native);
    let (frecency, _dir) = FrecencyStore::for_tests();

    let hits = catalog_rows(
        &torchsnap_base::console::testing::quiet_console(),
        &[native],
        &frecency,
        "noir",
    );

    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].inner.title_positions.0, vec![6, 7, 8, 9]);
}

/// A catalog entry `id` titled `title`, found by `keywords` too.
fn keyword_entry(id: &str, title: &str, keywords: &[&str]) -> CatalogEntry {
    CatalogEntry {
        id: ItemId::new(id),
        title: title.to_owned(),
        keywords: keywords.iter().map(|k| (*k).to_owned()).collect(),
        ..greeting_entry()
    }
}

/// The catalog hits for `query` over `entries`, as (id, score, highlights).
fn catalog_hits(entries: Vec<CatalogEntry>, query: &str) -> Vec<(String, u32, Vec<u32>)> {
    let mut native = MockGadget::new("apps");
    native.catalog_entries = entries;
    let native: Arc<dyn Gadget> = Arc::new(native);
    let (frecency, _dir) = FrecencyStore::for_tests();
    rows_of(&GadgetHost::search_catalogs_static(
        &torchsnap_base::console::testing::quiet_console(),
        &[native],
        &frecency,
        query,
    ))
    .into_iter()
    .map(|hit| {
        (
            hit.inner.id.as_str().to_owned(),
            hit.inner.score,
            hit.inner.title_positions.0,
        )
    })
    .collect()
}

#[test]
fn a_title_ranks_one_point_above_a_keyword_that_matches_alike() {
    let hits = catalog_hits(
        vec![
            keyword_entry("dateien", "Dateien", &["Files", "folder"]),
            keyword_entry("files", "Files", &[]),
        ],
        "files",
    );

    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].0, "files");
    assert_eq!(hits[1].0, "dateien");
    assert_eq!(hits[0].1, hits[1].1 + 1, "{hits:?}");
    assert!(hits[1].2.is_empty(), "a keyword is not highlighted");
}

#[test]
fn term_ranks_terminal_above_the_apps_that_name_it_as_a_keyword() {
    let mut entries = vec![keyword_entry(
        "terminal",
        "Terminal",
        &["shell", "console", "command line", "prompt"],
    )];
    // Ids that sort before `terminal`, so only the score can put it first.
    for name in ["Alacritty", "Ghostty", "Warp", "WezTerm", "kitty"] {
        entries.push(keyword_entry(
            &format!("a-{name}"),
            name,
            &["terminal", "shell"],
        ));
    }

    let hits = catalog_hits(entries, "term");

    assert_eq!(hits[0].0, "terminal", "{hits:?}");
}

#[test]
fn calc_ranks_calculator_above_an_app_that_names_it_as_a_keyword() {
    let hits = catalog_hits(
        vec![
            keyword_entry("a-rechner", "Rechner", &["Calculator"]),
            keyword_entry(
                "app-torchsnap-calculator",
                "Calculator",
                &["math", "arithmetic"],
            ),
        ],
        "calc",
    );

    let ids: Vec<&str> = hits.iter().map(|hit| hit.0.as_str()).collect();
    assert_eq!(ids, ["app-torchsnap-calculator", "a-rechner"]);
}

#[test]
fn a_keyword_that_matches_better_than_the_title_gives_its_score_less_one() {
    let hits = catalog_hits(
        vec![keyword_entry("vscode", "Visual Studio Code", &["code"])],
        "code",
    );
    let keyword_alone = catalog_hits(vec![keyword_entry("code", "code", &[])], "code");
    let title_alone = catalog_hits(
        vec![keyword_entry("vscode", "Visual Studio Code", &[])],
        "code",
    );

    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].1, keyword_alone[0].1 - 1);
    assert!(hits[0].1 > title_alone[0].1, "{hits:?} {title_alone:?}");
    // The title holds the query too, so it lights up.
    assert_eq!(hits[0].2, vec![14, 15, 16, 17]);
}

#[test]
fn the_words_of_a_query_may_fall_into_the_title_and_a_keyword() {
    let entries = || vec![keyword_entry("code", "Visual Studio Code", &["editor"])];

    let hits = catalog_hits(entries(), "code editor");

    assert_eq!(hits.len(), 1);
    assert!(hits[0].2.is_empty(), "the title alone lacks `editor`");
    assert!(catalog_hits(entries(), "code browser").is_empty());
}

// ---- the command of a row ---------------------------------

fn store_with_entry(actions: Actions<String>) -> EntryStore {
    let store = EntryStore::new();
    let generation = store.begin_search();
    let mut entry = scored_entry("e1", 1);
    entry.actions = actions;
    keep_answer(&store, generation, "gadget-a", entry);
    store
}

/// Keeps `entry` as the answer of `gadget`.
pub(super) fn keep_answer(
    store: &EntryStore,
    generation: SearchGeneration,
    gadget: &str,
    entry: ScoredEntry,
) {
    store.insert(
        generation,
        ResultSource::Gadget { id: gid(gadget) },
        Arc::new(Hits::answered(vec![SourcedEntry::new(gid(gadget), entry)])),
    );
}

#[test]
fn the_command_in_the_slot_of_a_row_is_found() {
    let store = store_with_entry(
        Actions::new()
            .primary("Join", "join".to_string())
            .copy("copy".to_string()),
    );
    assert_eq!(
        store.command(&address("gadget-a", "e1"), Slot::Copy),
        Ok("copy".to_string())
    );
    assert_eq!(
        store.command(&address("gadget-a", "e1"), Slot::Primary),
        Ok("join".to_string())
    );
}

// ---- resolve_and_record_use -------------------------------

fn store_with_settings_entry() -> EntryStore {
    store_with_entry(
        Actions::new()
            .primary("Join", "join".to_string())
            .open_settings("settings".to_string()),
    )
}

#[test]
fn running_an_action_records_a_use() {
    let (frecency, _dir) = FrecencyStore::for_tests();
    let store = store_with_settings_entry();

    let command =
        resolve_and_record_use(&store, &frecency, &address("gadget-a", "e1"), Slot::Primary);

    assert_eq!(command, Ok("join".to_string()));
    assert!(frecency.score(&address("gadget-a", "e1")) > 0);
}

// The prefix `view:` belongs to the items of views, which the host
// records as `view:<view>:<key>`, so a result row whose key starts with
// it is not recorded: it would count for an item of a view of that name.
#[test]
fn a_result_row_in_the_prefix_of_the_views_is_not_recorded() {
    let (frecency, _dir) = FrecencyStore::for_tests();
    let store = EntryStore::new();
    let generation = store.begin_search();
    let mut entry = scored_entry("view:picker:a", 1);
    entry.actions = Actions::new().primary("Join", "join".to_string());
    keep_answer(&store, generation, "gadget-a", entry);

    let command = resolve_and_record_use(
        &store,
        &frecency,
        &address("gadget-a", "view:picker:a"),
        Slot::Primary,
    );

    assert_eq!(command, Ok("join".to_string()), "the action still runs");
    assert_eq!(frecency.score(&address("gadget-a", "view:picker:a")), 0);
    assert!(!records_use(&ItemId::new("view:picker:a")));
    assert!(records_use(&ItemId::new("picker:a")));
    assert!(
        records_use(&ItemId::new("View:a")),
        "the prefix is matched byte for byte"
    );
}

// Frecency ranks what the user runs. An id the current search did
// not return, or a slot the entry leaves empty, ran nothing.
#[test]
fn an_unresolved_action_records_nothing() {
    let (frecency, _dir) = FrecencyStore::for_tests();
    let store = store_with_settings_entry();

    let unknown = resolve_and_record_use(
        &store,
        &frecency,
        &address("gadget-a", "ghost"),
        Slot::Primary,
    );
    let empty = resolve_and_record_use(&store, &frecency, &address("gadget-a", "e1"), Slot::Delete);

    assert_eq!(unknown, Err(Unresolved::UnknownEntry));
    assert_eq!(empty, Err(Unresolved::EmptySlot));
    assert_eq!(frecency.score(&address("gadget-a", "ghost")), 0);
    assert_eq!(frecency.score(&address("gadget-a", "e1")), 0);
}

// Opening an entry's settings inspects it rather than using it.
#[test]
fn opening_settings_records_nothing() {
    let (frecency, _dir) = FrecencyStore::for_tests();
    let store = store_with_settings_entry();

    let command = resolve_and_record_use(
        &store,
        &frecency,
        &address("gadget-a", "e1"),
        Slot::OpenSettings,
    );

    assert_eq!(command, Ok("settings".to_string()));
    assert_eq!(frecency.score(&address("gadget-a", "e1")), 0);
}

#[test]
fn an_empty_slot_is_reported() {
    let store = store_with_entry(Actions::new().primary("Join", "join".to_string()));
    assert_eq!(
        store.command(&address("gadget-a", "e1"), Slot::Delete),
        Err(Unresolved::EmptySlot)
    );
}

#[test]
fn an_unknown_row_is_reported() {
    let store = store_with_entry(Actions::new().primary("Join", "join".to_string()));
    assert_eq!(
        store.command(&address("gadget-a", "missing"), Slot::Primary),
        Err(Unresolved::UnknownEntry)
    );
    assert_eq!(
        store.command(&address("gadget-b", "e1"), Slot::Primary),
        Err(Unresolved::UnknownEntry)
    );
}

/// A slot with its own enable failures and a shortcut signal
/// nobody reads, for tests that do not look at either.
fn test_slot(gadget: Arc<dyn Gadget>, source_kind: GadgetSourceKind) -> GadgetSlot {
    let (shortcut_signal, _unread) = mpsc::channel(1);
    GadgetSlot::new(
        gadget,
        source_kind,
        SlotLinks {
            status: Arc::default(),
            store: Arc::new(MemorySettings::with_keys(&[])),
            shortcut_signal,
            restarts: mpsc::unbounded_channel().0,
            clock: Arc::new(torchsnap_gadget_runtime::runtime::clock::SystemClock),
            bundled_dev_ids: BundledDevIds::default(),
            refresh: RefreshHub::new(),
        },
        Collector::new(false).log(),
    )
}

/// Helper to wrap mock gadgets in `GadgetSlot`. Tests
/// default slots to `GadgetSourceKind::Builtin` since
/// they exercise host routing logic, not source-kind
/// plumbing — dedicated tests below cover the source-kind
/// path.
fn gadget_slots(gadgets: Vec<MockGadget>) -> Vec<GadgetSlot> {
    gadgets
        .into_iter()
        .map(|p| {
            let enabled = p.enabled;
            let slot = test_slot(Arc::new(p), GadgetSourceKind::Builtin);
            slot.enabled.store(enabled, Ordering::Relaxed);
            slot
        })
        .collect()
}

// =======================================================
// find_prefix_match() tests
// =======================================================

#[test]
fn no_gadgets_no_match() {
    let gadgets = gadget_slots(vec![]);
    assert!(find_prefix_match(&gadgets, "=2+2").is_none());
}

#[test]
fn no_prefix_gadgets_no_match() {
    let gadgets = gadget_slots(vec![MockGadget::new("a"), MockGadget::new("b")]);
    assert!(find_prefix_match(&gadgets, "hello").is_none());
}

#[test]
fn single_prefix_match() {
    let gadgets = gadget_slots(vec![MockGadget::new("calc").with_prefixes(&["="])]);
    let (gadget, prefix) = find_prefix_match(&gadgets, "=2+2").unwrap();
    assert_eq!(gadget.id(), "calc");
    assert_eq!(prefix, "=");
}

#[test]
fn longest_prefix_wins() {
    let gadgets = gadget_slots(vec![
        MockGadget::new("short").with_prefixes(&["!"]),
        MockGadget::new("long").with_prefixes(&["!g"]),
    ]);

    // "!google" matches both "!" and "!g" — longest wins.
    let (gadget, prefix) = find_prefix_match(&gadgets, "!google").unwrap();
    assert_eq!(gadget.id(), "long");
    assert_eq!(prefix, "!g");
}

#[test]
fn prefix_must_be_at_start() {
    let gadgets = gadget_slots(vec![MockGadget::new("calc").with_prefixes(&["="])]);
    // "hello =" doesn't start with "=".
    assert!(find_prefix_match(&gadgets, "hello =").is_none());
}

#[test]
fn disabled_gadget_prefix_skipped() {
    let gadgets = gadget_slots(vec![
        MockGadget::new("calc")
            .with_prefixes(&["="])
            .with_enabled(false),
    ]);
    assert!(find_prefix_match(&gadgets, "=2+2").is_none());
}

#[test]
fn disabled_gadget_skipped_fallback_to_shorter() {
    let gadgets = gadget_slots(vec![
        MockGadget::new("disabled-long")
            .with_prefixes(&["!g"])
            .with_enabled(false),
        MockGadget::new("enabled-short").with_prefixes(&["!"]),
    ]);

    let (gadget, prefix) = find_prefix_match(&gadgets, "!google").unwrap();
    assert_eq!(gadget.id(), "enabled-short");
    assert_eq!(prefix, "!");
}

// =======================================================
// Who owns a prefix two gadgets claim
// =======================================================

fn kind_slot(id: &str, prefixes: &[&str], kind: GadgetSourceKind) -> GadgetSlot {
    test_slot(Arc::new(MockGadget::new(id).with_prefixes(prefixes)), kind)
}

#[test]
fn a_bundled_gadget_keeps_a_prefix_a_user_gadget_claims_too() {
    let slots = vec![
        kind_slot("user", &["!"], GadgetSourceKind::User),
        kind_slot("bundled", &["!"], GadgetSourceKind::System),
    ];

    let (gadget, prefix) = find_prefix_match(&slots, "!x").expect("someone owns it");

    assert_eq!(gadget.id(), "bundled");
    assert_eq!(prefix, "!");
}

#[test]
fn of_two_user_gadgets_the_one_that_started_first_keeps_the_prefix() {
    let slots = vec![
        kind_slot("later", &["!"], GadgetSourceKind::User),
        kind_slot("earlier", &["!"], GadgetSourceKind::User),
    ];
    slots[1].start_order.store(1, Ordering::SeqCst);
    slots[0].start_order.store(2, Ordering::SeqCst);

    let (gadget, _) = find_prefix_match(&slots, "!x").expect("someone owns it");

    assert_eq!(gadget.id(), "earlier");
}

#[test]
fn the_loser_of_a_prefix_keeps_its_other_prefixes() {
    let slots = vec![
        kind_slot("user", &["!", "u:"], GadgetSourceKind::User),
        kind_slot("bundled", &["!"], GadgetSourceKind::Builtin),
    ];

    let (gadget, prefix) = find_prefix_match(&slots, "u:x").expect("the user's own prefix");

    assert_eq!(gadget.id(), "user");
    assert_eq!(prefix, "u:");
    assert_eq!(
        find_prefix_match(&slots, "!x").expect("owned").0.id(),
        "bundled"
    );
}

fn claims(slots: &[GadgetSlot], id: &str) -> Vec<(String, Option<GadgetId>)> {
    prefix_claims(slots, &gid(id))
        .into_iter()
        .map(|claim| (claim.prefix, claim.lost_to))
        .collect()
}

// =======================================================
// Routing over search and view prefixes
// =======================================================

fn view_slot(
    id: &str,
    prefixes: &[&str],
    views: &[(&str, Option<&str>)],
    kind: GadgetSourceKind,
) -> GadgetSlot {
    test_slot(
        Arc::new(
            MockGadget::new(id)
                .with_prefixes(prefixes)
                .with_views(views),
        ),
        kind,
    )
}

#[test]
fn a_view_prefix_claim_carries_what_people_call_the_view() {
    let gadget = MockGadget::new("calc").with_views(&[("calc", Some("="))]);
    let mut gadget = gadget;
    gadget.views[0] = gadget.views[0]
        .clone()
        .with_title(Some("Calculator".into()));
    let slots = vec![test_slot(Arc::new(gadget), GadgetSourceKind::System)];

    let claims = prefix_claims(&slots, &gid("calc"));

    assert_eq!(claims[0].view.as_deref(), Some("calc"));
    assert_eq!(claims[0].view_title.as_deref(), Some("Calculator"));
}

fn view_route(gadget: &str, view: &str, prefix: &str) -> Route {
    Route::View {
        gadget: gid(gadget),
        view: view.to_owned(),
        prefix: prefix.to_owned(),
    }
}

fn search_route(gadget: &str, prefix: &str) -> Route {
    Route::Search {
        gadget: gid(gadget),
        prefix: prefix.to_owned(),
    }
}

#[test]
fn route_picks_the_longest_prefix_across_search_and_view_prefixes() {
    let slots = vec![
        view_slot(
            "notes",
            &["n:"],
            &[("list", Some("n:l ")), ("plain", None)],
            GadgetSourceKind::User,
        ),
        kind_slot("calc", &["="], GadgetSourceKind::System),
    ];

    assert_eq!(
        route_of(&slots, "n:l milk"),
        view_route("notes", "list", "n:l ")
    );
    assert_eq!(route_of(&slots, "n:l"), search_route("notes", "n:"));
    assert_eq!(route_of(&slots, "n:x"), search_route("notes", "n:"));
    assert_eq!(route_of(&slots, "=2+2"), search_route("calc", "="));
    assert_eq!(route_of(&slots, "milk"), Route::Plain);
    assert_eq!(route_of(&slots, ""), Route::Plain);
}

#[test]
fn a_disabled_gadget_routes_no_view() {
    let slots = vec![view_slot(
        "notes",
        &[],
        &[("list", Some("v "))],
        GadgetSourceKind::User,
    )];
    slots[0].enabled.store(false, Ordering::SeqCst);

    assert_eq!(route_of(&slots, "v milk"), Route::Plain);
}

#[test]
fn two_gadgets_with_one_view_prefix_route_to_the_bundled_one() {
    let slots = vec![
        view_slot("user", &[], &[("mine", Some("="))], GadgetSourceKind::User),
        view_slot(
            "calc",
            &[],
            &[("calc", Some("="))],
            GadgetSourceKind::System,
        ),
    ];

    assert_eq!(route_of(&slots, "=2"), view_route("calc", "calc", "="));
    let user = prefix_claims(&slots, &gid("user"));
    assert_eq!(
        user,
        [PrefixClaim {
            prefix: "=".into(),
            lost_to: Some(gid("calc")),
            view: Some("mine".into()),
            view_title: None,
        }]
    );
    assert_eq!(prefix_claims(&slots, &gid("calc"))[0].lost_to, None);
}

#[test]
fn two_gadgets_with_one_view_prefix_route_to_the_one_enabled_first() {
    let slots = vec![
        view_slot("later", &[], &[("a", Some("!"))], GadgetSourceKind::User),
        view_slot("earlier", &[], &[("b", Some("!"))], GadgetSourceKind::User),
    ];
    slots[1].start_order.store(1, Ordering::SeqCst);
    slots[0].start_order.store(2, Ordering::SeqCst);

    assert_eq!(route_of(&slots, "!x"), view_route("earlier", "b", "!"));
    assert_eq!(
        claims(&slots, "later"),
        [("!".into(), Some(gid("earlier")))]
    );
}

#[test]
fn a_view_prefix_competes_with_another_gadgets_search_prefix() {
    let slots = vec![
        view_slot("user", &[], &[("mine", Some(":"))], GadgetSourceKind::User),
        kind_slot("emoji", &[":"], GadgetSourceKind::System),
    ];

    assert_eq!(route_of(&slots, ":smile"), search_route("emoji", ":"));
    assert_eq!(claims(&slots, "user"), [(":".into(), Some(gid("emoji")))]);
}

#[test]
fn a_gadget_lists_its_search_prefixes_before_its_view_prefixes() {
    let slots = vec![view_slot(
        "notes",
        &["n:"],
        &[("list", Some("v ")), ("plain", None)],
        GadgetSourceKind::User,
    )];

    let listed: Vec<(String, Option<String>)> = prefix_claims(&slots, &gid("notes"))
        .into_iter()
        .map(|claim| (claim.prefix, claim.view))
        .collect();
    assert_eq!(
        listed,
        [("n:".into(), None), ("v ".into(), Some("list".into()))]
    );
}

#[test]
fn a_gadget_lists_the_prefixes_it_claims_and_owns() {
    let slots = vec![kind_slot(
        "calc",
        &["=", "calc:"],
        GadgetSourceKind::Builtin,
    )];

    assert_eq!(
        claims(&slots, "calc"),
        [("=".to_string(), None), ("calc:".to_string(), None)]
    );
}

#[test]
fn the_loser_of_a_prefix_lists_it_with_the_gadget_that_owns_it() {
    let slots = vec![
        kind_slot("user", &["!", "u:"], GadgetSourceKind::User),
        kind_slot("bundled", &["!"], GadgetSourceKind::Builtin),
    ];

    assert_eq!(
        claims(&slots, "user"),
        [
            ("!".to_string(), Some(gid("bundled"))),
            ("u:".to_string(), None)
        ]
    );
    assert_eq!(claims(&slots, "bundled"), [("!".to_string(), None)]);
}

#[test]
fn a_gadget_that_is_off_or_unknown_lists_no_prefixes() {
    let slots = vec![kind_slot("calc", &["="], GadgetSourceKind::Builtin)];
    slots[0].enabled.store(false, Ordering::SeqCst);

    assert!(claims(&slots, "calc").is_empty());
    assert!(claims(&slots, "nobody").is_empty());
}

#[test]
fn a_gadget_that_started_gets_an_order_and_one_that_stopped_loses_it() {
    let first = test_slot(Arc::new(MockGadget::new("first")), GadgetSourceKind::User);
    let second = test_slot(Arc::new(MockGadget::new("second")), GadgetSourceKind::User);

    first.running.store(true, Ordering::SeqCst);
    first.note_start();
    second.running.store(true, Ordering::SeqCst);
    second.note_start();
    let (one, two) = (
        first.start_order.load(Ordering::SeqCst),
        second.start_order.load(Ordering::SeqCst),
    );
    assert!(one > 0 && two > one, "{one} then {two}");

    first.note_start();
    assert_eq!(
        first.start_order.load(Ordering::SeqCst),
        one,
        "kept while it runs"
    );
    first.running.store(false, Ordering::SeqCst);
    first.note_start();
    assert_eq!(first.start_order.load(Ordering::SeqCst), 0);
}

#[test]
fn a_gadget_that_starts_or_stops_announces_the_change_and_a_setting_change_does_not() {
    let slot = test_slot(Arc::new(MockGadget::new("g")), GadgetSourceKind::User);
    let mut records = slot.status.subscribe();
    let mut announced = || {
        let changed = records.has_changed().expect("the slot holds the store");
        records.mark_unchanged();
        changed
    };

    slot.start();
    assert!(announced(), "it runs now");

    slot.submit(SlotChange::Setting("theme".into()), serde_json::Value::Null);
    assert!(!announced(), "it ran before");

    slot.submit(SlotChange::Enabled, serde_json::Value::Bool(false));
    assert!(announced(), "it stopped");
}

#[test]
fn starting_a_slot_notes_its_place_and_switching_it_off_clears_it() {
    let slot = test_slot(Arc::new(MockGadget::new("g")), GadgetSourceKind::User);

    slot.start();
    assert!(slot.running.load(Ordering::SeqCst));
    assert!(slot.start_order.load(Ordering::SeqCst) > 0);

    slot.submit(SlotChange::Enabled, serde_json::Value::Bool(false));
    assert_eq!(slot.start_order.load(Ordering::SeqCst), 0);
}

// =======================================================
// Dispatch target (execute, settings page items)
// =======================================================

#[test]
fn dispatch_target_is_the_enabled_gadget_with_that_id() {
    let slots = gadget_slots(vec![MockGadget::new("calc"), MockGadget::new("emoji")]);
    let slot = find_dispatch_target(&slots, &gid("emoji")).expect("emoji is enabled");
    assert_eq!(slot.gadget.id(), "emoji");
}

#[test]
fn dispatch_target_rejects_an_unknown_gadget() {
    let slots = gadget_slots(vec![MockGadget::new("calc")]);
    let err = find_dispatch_target(&slots, &gid("emoji"))
        .err()
        .expect("no such gadget");
    assert!(err.to_string().contains("unknown gadget source: emoji"));
}

// A gadget can be disabled between the search that listed its entry
// and the user pressing Enter, or while its custom view is mounted.
// Disabling tears down a WASM gadget's runtime state, so the host
// refuses the call instead of reaching into it.
#[test]
fn dispatch_target_rejects_a_disabled_gadget() {
    let slots = gadget_slots(vec![MockGadget::new("calc").with_enabled(false)]);
    let err = find_dispatch_target(&slots, &gid("calc"))
        .err()
        .expect("calc is disabled");
    assert!(err.to_string().contains("gadget `calc` is disabled"));
}

#[test]
fn multi_char_prefix() {
    let gadgets = gadget_slots(vec![
        MockGadget::new("emoji").with_prefixes(&[":"]),
        MockGadget::new("http").with_prefixes(&["http://", "https://"]),
    ]);

    let (gadget, prefix) = find_prefix_match(&gadgets, "https://example.com").unwrap();
    assert_eq!(gadget.id(), "http");
    assert_eq!(prefix, "https://");
}

#[test]
fn exact_prefix_query() {
    // Query is exactly the prefix with nothing after it.
    let gadgets = gadget_slots(vec![MockGadget::new("emoji").with_prefixes(&[":"])]);
    let (gadget, prefix) = find_prefix_match(&gadgets, ":").unwrap();
    assert_eq!(gadget.id(), "emoji");
    assert_eq!(prefix, ":");
}

#[test]
fn multiple_prefixes_same_gadget() {
    let gadgets = gadget_slots(vec![
        MockGadget::new("multi").with_prefixes(&["http://", "https://"]),
    ]);

    let (_, prefix) = find_prefix_match(&gadgets, "http://foo.com").unwrap();
    assert_eq!(prefix, "http://");

    let (_, prefix) = find_prefix_match(&gadgets, "https://foo.com").unwrap();
    assert_eq!(prefix, "https://");
}

// =======================================================
// process_gadget_response() tests
// =======================================================

#[test]
fn results_response_extracts_entries() {
    let response = GadgetResponse::Results(vec![scored_entry("a", 100), scored_entry("b", 50)]);
    let entries = process_gadget_response(response, &gid("test-gadget"));
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].inner.id, "a");
    assert_eq!(entries[1].inner.id, "b");
    assert_eq!(entries[0].source, "test-gadget");
}

#[test]
fn empty_results_yields_empty_entries() {
    let response = GadgetResponse::Results(vec![]);
    let entries = process_gadget_response(response, &gid("p"));
    assert!(entries.is_empty());
}

#[test]
fn source_id_propagated_to_entries() {
    let response = GadgetResponse::Results(vec![scored_entry("x", 1)]);
    let entries = process_gadget_response(response, &gid("my-gadget"));
    assert_eq!(entries[0].source, "my-gadget");
}

// =======================================================
// GadgetSourceKind plumbing through the slot
// =======================================================

/// Every variant must survive `GadgetSlot::new`. The
/// field drives the source badge of the Gadgets page, so a slot
/// that silently dropped the kind would present the
/// wrong origin to the user.
#[test]
fn slot_preserves_every_source_kind_variant() {
    for kind in [
        GadgetSourceKind::Builtin,
        GadgetSourceKind::System,
        GadgetSourceKind::User,
        GadgetSourceKind::Dev,
    ] {
        let slot = test_slot(Arc::new(MockGadget::new("probe")), kind);
        assert_eq!(slot.source_kind, kind);
    }
}

#[test]
fn settings_pages_list_only_the_gadgets_that_declare_one() {
    let page = torchsnap_base::settings::page::SettingsPage {
        sections: Vec::new(),
    };
    let slots = [
        test_slot(
            Arc::new(MockGadget::new("with-page").with_settings_page(page.clone())),
            GadgetSourceKind::System,
        ),
        test_slot(
            Arc::new(MockGadget::new("without-page")),
            GadgetSourceKind::Builtin,
        ),
    ];
    let pages = settings_pages_of(&slots);
    assert_eq!(pages.len(), 1);
    assert_eq!(pages.get("with-page"), Some(&page));
}

// -------------------------------------------------------
// Gadget construction
//
// `WasmGadgetBridge::new` compiles the gadget's WASM and fails
// on a corrupt or incompatible binary. That failure must reach
// the loader as an error, which logs it and moves on to the
// next gadget.
// -------------------------------------------------------

#[test]
fn a_failing_gadget_factory_yields_an_error_and_no_slot() {
    let (shortcut_signal, _unread) = mpsc::channel(1);
    let result = build_slot::<MockGadget, _>(
        Arc::default(),
        |_caps| anyhow::bail!("compile WASM component"),
        GadgetSourceKind::User,
        SlotLinks {
            status: Arc::default(),
            store: Arc::new(MemorySettings::with_keys(&[])),
            shortcut_signal,
            restarts: mpsc::unbounded_channel().0,
            clock: Arc::new(torchsnap_gadget_runtime::runtime::clock::SystemClock),
            bundled_dev_ids: BundledDevIds::default(),
            refresh: RefreshHub::new(),
        },
        Collector::new(false).log(),
    );

    let error = result.err().expect("a failing factory yields no slot");
    assert_eq!(
        format!("{error:#}"),
        "construct the gadget: compile WASM component"
    );
}

#[test]
fn a_constructed_gadget_becomes_a_slot_reporting_to_the_host() {
    let status = Arc::new(GadgetStatusStore::default());
    let (shortcut_signal, mut shortcut_signals) = mpsc::channel(1);

    let slot = build_slot(
        Arc::default(),
        |_caps| Ok(MockGadget::new("weather")),
        GadgetSourceKind::Dev,
        SlotLinks {
            status: Arc::clone(&status),
            store: Arc::new(MemorySettings::with_keys(&[])),
            shortcut_signal,
            restarts: mpsc::unbounded_channel().0,
            clock: Arc::new(torchsnap_gadget_runtime::runtime::clock::SystemClock),
            bundled_dev_ids: BundledDevIds::default(),
            refresh: RefreshHub::new(),
        },
        Collector::new(false).log(),
    )
    .expect("a succeeding factory yields a slot");

    assert_eq!(slot.gadget.id(), "weather");
    assert_eq!(slot.source_kind, GadgetSourceKind::Dev);
    assert!(Arc::ptr_eq(&slot.status, &status));
    slot.shortcut_signal
        .try_send(())
        .expect("the slot holds the host's sender");
    assert!(shortcut_signals.try_recv().is_ok());
}

// -------------------------------------------------------
// Recorder accelerators
//
// The shortcut recorder writes these accelerator strings to
// the settings store and `register_all_shortcuts` parses
// them into `Shortcut`s. Shortcut planning finds collisions
// by comparing parsed shortcuts with `==`, so every combo the
// recorder can produce must parse, and combos that differ
// only in a modifier must stay distinct.
// -------------------------------------------------------

/// Non-modifier keys as `buildAccelerator` spells them: `e.code`
/// with `Key` and `Digit` stripped.
const RECORDER_KEYS: &[&str] = &[
    "A",
    "K",
    "Z",
    "0",
    "5",
    "9",
    "Space",
    "Enter",
    "Tab",
    "Backspace",
    "Delete",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Minus",
    "Equal",
    "BracketLeft",
    "BracketRight",
    "Backslash",
    "Semicolon",
    "Quote",
    "Backquote",
    "Comma",
    "Period",
    "Slash",
    "F1",
    "F12",
    "F13",
    "F24",
];

/// Modifier tokens in the order `buildAccelerator` writes them.
fn recorder_modifiers() -> [(&'static str, global_hotkey::hotkey::Modifiers); 4] {
    use global_hotkey::hotkey::Modifiers;
    [
        ("Control", Modifiers::CONTROL),
        ("Alt", Modifiers::ALT),
        ("Shift", Modifiers::SHIFT),
        ("Super", Modifiers::META),
    ]
}

#[test]
fn every_modifier_combination_the_recorder_writes_parses_into_a_distinct_shortcut() {
    use global_hotkey::hotkey::Modifiers;

    let modifiers = recorder_modifiers();
    let mut parsed: Vec<(String, Shortcut)> = Vec::new();

    // Each bit of `mask` picks one modifier, so 0..16 covers every
    // subset from no modifier to all four.
    for mask in 0u8..16 {
        let chosen: Vec<_> = modifiers
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .map(|(_, modifier)| *modifier)
            .collect();
        let expected_mods = chosen
            .iter()
            .fold(Modifiers::empty(), |acc, (_, flag)| acc | *flag);

        for key in RECORDER_KEYS {
            let accelerator = chosen
                .iter()
                .map(|(token, _)| *token)
                .chain(std::iter::once(*key))
                .collect::<Vec<_>>()
                .join("+");
            let shortcut = accelerator
                .parse::<Shortcut>()
                .unwrap_or_else(|e| panic!("{accelerator} should parse: {e}"));
            assert_eq!(shortcut.mods, expected_mods, "modifiers of {accelerator}");
            parsed.push((accelerator, shortcut));
        }
    }

    for (i, (a_name, a)) in parsed.iter().enumerate() {
        for (b_name, b) in parsed.iter().skip(i + 1) {
            assert_ne!(a, b, "{a_name} and {b_name} must be different shortcuts");
        }
    }
}

#[test]
fn ctrl_and_cmd_stay_different_shortcuts() {
    let ctrl = "Control+K".parse::<Shortcut>().expect("Control+K parses");
    let cmd = "Super+K".parse::<Shortcut>().expect("Super+K parses");
    assert_ne!(ctrl, cmd);
}

// Shortcuts saved before the recorder wrote `Super` and `Control`
// use `CommandOrControl`, which keeps meaning Cmd on macOS.
#[cfg(target_os = "macos")]
#[test]
fn saved_command_or_control_shortcuts_still_mean_cmd_on_macos() {
    let saved = "CommandOrControl+Shift+Space"
        .parse::<Shortcut>()
        .expect("the saved accelerator parses");
    let recorded = "Shift+Super+Space"
        .parse::<Shortcut>()
        .expect("the recorded accelerator parses");
    assert_eq!(saved, recorded);
}

#[test]
fn every_function_key_the_recorder_accepts_parses() {
    for n in 1..=24 {
        let accelerator = format!("F{n}");
        assert!(
            accelerator.parse::<Shortcut>().is_ok(),
            "{accelerator} should parse"
        );
    }
}

// =======================================================
// Settings change routing and delivery through a slot
//
// These tests drive `route_setting_key` and `GadgetSlot::submit`, which make up
// `handle_setting_changed` apart from the slot lookup.
// =======================================================

pub(crate) mod setting_dispatch {
    use std::sync::Mutex;
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc as std_mpsc;

    use serde_json::json;

    use super::*;
    use torchsnap_gadget_runtime::runtime::clock::{Clock, FakeClock};
    use torchsnap_gadget_services::host_api::gadget_status::{HostNoteKind, notes_of};

    // ---------------------------------------------------
    // Recording gadget with one-shot gates
    // ---------------------------------------------------

    /// How long a test waits at a gate before it fails instead of
    /// hanging the whole test binary.
    const GATE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

    /// Held by the gadget: the first call through it reports that
    /// it started and waits until the test releases it. Later calls
    /// pass straight through, so a test never waits on a call it
    /// did not expect.
    struct Gate {
        started: std_mpsc::Sender<()>,
        release: std_mpsc::Receiver<()>,
    }

    /// Held by the test.
    struct GateControl {
        started: std_mpsc::Receiver<()>,
        release: std_mpsc::Sender<()>,
    }

    impl GateControl {
        fn wait_until_started(&self) {
            self.started
                .recv_timeout(GATE_TIMEOUT)
                .expect("the gated call did not start within 10 s");
        }

        fn release(&self) {
            self.release.send(()).expect("the gated call waits");
        }
    }

    fn gate() -> (Mutex<Option<Gate>>, GateControl) {
        let (started_tx, started_rx) = std_mpsc::channel();
        let (release_tx, release_rx) = std_mpsc::channel();
        (
            Mutex::new(Some(Gate {
                started: started_tx,
                release: release_rx,
            })),
            GateControl {
                started: started_rx,
                release: release_tx,
            },
        )
    }

    /// Spins until `condition` holds, failing after [`GATE_TIMEOUT`]
    /// instead of hanging the test binary.
    pub(crate) fn wait_until(what: &str, condition: impl Fn() -> bool) {
        let deadline = std::time::Instant::now() + GATE_TIMEOUT;
        while !condition() {
            assert!(
                std::time::Instant::now() < deadline,
                "{what} did not happen within 10 s"
            );
            std::thread::yield_now();
        }
    }

    fn pass(gate: &Mutex<Option<Gate>>) {
        let gate = gate.lock().expect("not poisoned").take();
        if let Some(gate) = gate {
            gate.started.send(()).expect("the test waits for the start");
            gate.release
                .recv_timeout(GATE_TIMEOUT)
                .expect("the test did not release the gate within 10 s");
        }
    }

    struct RecordingGadget {
        id: GadgetId,
        fail_enable: bool,
        enables: AtomicUsize,
        disables: AtomicUsize,
        setting_changes: Mutex<Vec<(String, serde_json::Value)>>,
        /// A `setting_changed` for this key panics after recording it.
        panic_on_setting: Option<&'static str>,
        /// `disable()` panics after recording the call.
        panic_on_disable: bool,
        /// `begin_shutdown()` panics after recording the call.
        panic_on_begin_shutdown: bool,
        /// Whether each `setting_changed` ran inside a recovery scope.
        in_scope: Mutex<Vec<bool>>,
        enable_gate: Mutex<Option<Gate>>,
        setting_gate: Mutex<Option<Gate>>,
        /// The hook the host installed, to call as a crashing gadget would.
        crash_hook: Mutex<Option<CrashHook>>,
        /// `enable()` and `disable()` start and end, in order.
        events: Mutex<Vec<&'static str>>,
        /// How many of `enable()` and `disable()` run at this moment.
        in_flight: AtomicUsize,
        /// The most `enable()` and `disable()` calls that ran at once.
        max_in_flight: AtomicUsize,
        /// What `begin_shutdown`, `disable_by` and `abort_start` saw, in
        /// order, each with its place in the order of all such calls.
        teardown: Mutex<Vec<(&'static str, usize)>>,
        /// The deadline `disable_by` got.
        deadline: Mutex<Option<std::time::Instant>>,
        /// A `disable_by` of a gadget that is stuck in host code waits
        /// for `abort_calls` and notes whether the cut came.
        stuck: bool,
        cut: (Mutex<bool>, std::sync::Condvar),
        /// When each `abort_calls` came.
        cut_at: Mutex<Vec<std::time::Instant>>,
        /// Whether the cut was there when the stuck `disable_by` ended.
        ended_cut: AtomicBool,
        /// How long `disable_by` works before it records its `disable()`,
        /// as a gadget does that saves its state.
        disable_takes: std::time::Duration,
        /// Native views the host runs while the gadget runs.
        ui: Option<Arc<dyn torchsnap_gadget_services::host_api::views::ErasedUi>>,
    }

    impl Default for RecordingGadget {
        fn default() -> Self {
            Self {
                id: gid("recorder"),
                fail_enable: false,
                enables: AtomicUsize::new(0),
                disables: AtomicUsize::new(0),
                setting_changes: Mutex::new(Vec::new()),
                panic_on_setting: None,
                panic_on_disable: false,
                panic_on_begin_shutdown: false,
                in_scope: Mutex::new(Vec::new()),
                enable_gate: Mutex::new(None),
                setting_gate: Mutex::new(None),
                crash_hook: Mutex::new(None),
                events: Mutex::new(Vec::new()),
                in_flight: AtomicUsize::new(0),
                max_in_flight: AtomicUsize::new(0),
                teardown: Mutex::new(Vec::new()),
                deadline: Mutex::new(None),
                stuck: false,
                cut: (Mutex::new(false), std::sync::Condvar::new()),
                cut_at: Mutex::new(Vec::new()),
                ended_cut: AtomicBool::new(false),
                disable_takes: std::time::Duration::ZERO,
                ui: None,
            }
        }
    }

    /// Numbers the teardown calls of all recorders, so a test can tell
    /// which gadget's call came first.
    static TEARDOWN_ORDER: AtomicUsize = AtomicUsize::new(0);

    impl RecordingGadget {
        fn note_teardown(&self, call: &'static str) {
            let place = TEARDOWN_ORDER.fetch_add(1, Ordering::SeqCst);
            self.teardown
                .lock()
                .expect("not poisoned")
                .push((call, place));
        }

        fn teardown_calls(&self) -> Vec<(&'static str, usize)> {
            self.teardown.lock().expect("not poisoned").clone()
        }

        fn begin(&self, event: &'static str) {
            let running = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_in_flight.fetch_max(running, Ordering::SeqCst);
            self.events.lock().expect("not poisoned").push(event);
        }

        fn end(&self, event: &'static str) {
            self.events.lock().expect("not poisoned").push(event);
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
        }

        /// A gadget whose `disable_by` returns only once `abort_calls`
        /// came, or after two seconds, so a missing cut fails a test
        /// instead of hanging it.
        fn stuck_until_cut(mut self) -> Self {
            self.stuck = true;
            self
        }

        fn cut_times(&self) -> Vec<std::time::Instant> {
            self.cut_at.lock().expect("not poisoned").clone()
        }

        /// A gadget whose `disable_by` takes `time` to finish.
        fn disabling_for(mut self, time: std::time::Duration) -> Self {
            self.disable_takes = time;
            self
        }

        fn with_enable_gate(mut self) -> (Self, GateControl) {
            let (gate, control) = gate();
            self.enable_gate = gate;
            (self, control)
        }

        fn with_views(
            mut self,
            ui: Arc<dyn torchsnap_gadget_services::host_api::views::ErasedUi>,
        ) -> Self {
            self.ui = Some(ui);
            self
        }

        fn with_setting_gate(mut self) -> (Self, GateControl) {
            let (gate, control) = gate();
            self.setting_gate = gate;
            (self, control)
        }
    }

    impl Search for RecordingGadget {
        fn execute(
            &self,
            _command: &str,
            _stamp: Option<UserStamp>,
        ) -> anyhow::Result<NativeOutcome> {
            Ok(NativeOutcome::none())
        }
    }

    impl Gadget for RecordingGadget {
        fn id(&self) -> &GadgetId {
            &self.id
        }

        fn enable(&self) -> anyhow::Result<()> {
            self.enables.fetch_add(1, Ordering::SeqCst);
            self.begin("enable-start");
            pass(&self.enable_gate);
            self.end("enable-end");
            if self.fail_enable {
                anyhow::bail!("no display");
            }
            Ok(())
        }

        fn disable(&self) {
            self.disables.fetch_add(1, Ordering::SeqCst);
            self.begin("disable-start");
            self.end("disable-end");
            if self.panic_on_disable {
                panic!("gadget bug in disable");
            }
        }

        fn ui(&self) -> Option<Arc<dyn torchsnap_gadget_services::host_api::views::ErasedUi>> {
            self.ui.clone()
        }

        fn begin_shutdown(&self) {
            self.note_teardown("begin_shutdown");
            if self.panic_on_begin_shutdown {
                panic!("gadget bug in begin_shutdown");
            }
        }

        fn disable_by(&self, deadline: std::time::Instant) {
            self.note_teardown("disable_by");
            *self.deadline.lock().expect("not poisoned") = Some(deadline);
            if self.stuck {
                let (flag, cut) = &self.cut;
                let (flag, _) = cut
                    .wait_timeout_while(
                        flag.lock().expect("not poisoned"),
                        std::time::Duration::from_secs(2),
                        |cut| !*cut,
                    )
                    .expect("not poisoned");
                self.ended_cut.store(*flag, Ordering::SeqCst);
            }
            // A wait on a channel that nothing sends to, which ends by its
            // timeout.
            let (_never, nothing) = std_mpsc::channel::<()>();
            torchsnap_base::best_effort::discard(
                nothing.recv_timeout(self.disable_takes),
                "nothing is ever sent, so the wait ends by its timeout",
            );
            self.disable();
        }

        fn abort_calls(&self) {
            self.cut_at
                .lock()
                .expect("not poisoned")
                .push(std::time::Instant::now());
            let (flag, cut) = &self.cut;
            *flag.lock().expect("not poisoned") = true;
            cut.notify_all();
        }

        fn abort_start(&self) {
            self.note_teardown("abort_start");
        }

        fn set_crash_hook(&self, hook: CrashHook) {
            *self.crash_hook.lock().expect("not poisoned") = Some(hook);
        }

        fn setting_changed(&self, key: &str, value: serde_json::Value) {
            self.setting_changes
                .lock()
                .expect("not poisoned")
                .push((key.to_string(), value));
            self.in_scope
                .lock()
                .expect("not poisoned")
                .push(torchsnap_base::panics::is_recovering());
            pass(&self.setting_gate);
            if self.panic_on_setting == Some(key) {
                panic!("gadget bug in setting_changed");
            }
        }
    }

    // ---------------------------------------------------
    // Fixture
    // ---------------------------------------------------

    struct Fixture {
        slot: Arc<GadgetSlot>,
        gadget: Arc<RecordingGadget>,
        status: Arc<GadgetStatusStore>,
        store: Arc<MemorySettings>,
        shortcut_signals: mpsc::Receiver<()>,
        /// The clock the slot counts crashes by.
        clock: Arc<FakeClock>,
        restarts: mpsc::UnboundedReceiver<GadgetId>,
    }

    /// A slot for `gadget`, running when `active`.
    fn fixture(gadget: RecordingGadget, active: bool) -> Fixture {
        fixture_logging_to(gadget, active, Collector::new(false).log())
    }

    /// Like `fixture`, on a settings store of the test's making.
    fn fixture_on_store(gadget: RecordingGadget, active: bool, store: MemorySettings) -> Fixture {
        fixture_with(gadget, active, Collector::new(false).log(), store)
    }

    /// Like `fixture`, with the slot's records going to `console`.
    fn fixture_logging_to(gadget: RecordingGadget, active: bool, console: Log) -> Fixture {
        fixture_with(
            gadget,
            active,
            console,
            MemorySettings::with_keys(&["enabled.recorder"]),
        )
    }

    fn fixture_with(
        gadget: RecordingGadget,
        active: bool,
        console: Log,
        store: MemorySettings,
    ) -> Fixture {
        let gadget = Arc::new(gadget);
        let status = Arc::new(GadgetStatusStore::default());
        let store = Arc::new(store);
        let (shortcut_signal, shortcut_signals) = mpsc::channel(16);
        let (restart_tx, restarts) = mpsc::unbounded_channel();
        let clock = FakeClock::new();
        let slot = GadgetSlot::new(
            Arc::clone(&gadget) as Arc<dyn Gadget>,
            GadgetSourceKind::Builtin,
            SlotLinks {
                status: Arc::clone(&status),
                store: Arc::clone(&store) as Arc<dyn SettingsStore>,
                shortcut_signal,
                restarts: restart_tx,
                clock: Arc::clone(&clock) as Arc<dyn Clock>,
                bundled_dev_ids: BundledDevIds::default(),
                refresh: RefreshHub::new(),
            },
            console,
        );
        slot.enabled.store(active, Ordering::SeqCst);
        Fixture {
            slot: Arc::new(slot),
            gadget,
            status,
            store,
            shortcut_signals,
            clock,
            restarts,
        }
    }

    impl Fixture {
        /// A switch-off gives the native views' calls `wait`.
        fn with_native_views_wait(mut self, wait: std::time::Duration) -> Self {
            Arc::get_mut(&mut self.slot)
                .expect("the slot is not shared yet")
                .native_views_wait = wait;
            self
        }

        /// The gadget started earlier: its `enable()` returned.
        fn already_running(self) -> Self {
            self.slot.running.store(true, Ordering::SeqCst);
            self
        }

        fn enables(&self) -> usize {
            self.gadget.enables.load(Ordering::SeqCst)
        }

        fn disables(&self) -> usize {
            self.gadget.disables.load(Ordering::SeqCst)
        }

        fn events(&self) -> Vec<&'static str> {
            self.gadget.events.lock().expect("not poisoned").clone()
        }

        fn max_in_flight(&self) -> usize {
            self.gadget.max_in_flight.load(Ordering::SeqCst)
        }

        /// Start the gadget at launch on a thread of its own, as the
        /// blocking job of `start_gadgets` does.
        fn start_on_thread(&self) -> std::thread::JoinHandle<()> {
            let slot = Arc::clone(&self.slot);
            std::thread::spawn(move || slot.start())
        }

        fn setting_changes(&self) -> Vec<(String, serde_json::Value)> {
            self.gadget
                .setting_changes
                .lock()
                .expect("not poisoned")
                .clone()
        }

        /// Call the hook the host installed, as the gadget does when it
        /// crashed.
        fn crash(&self, cause: &str) {
            let hook = self
                .gadget
                .crash_hook
                .lock()
                .expect("not poisoned")
                .clone()
                .expect("the host installed a crash hook");
            hook(cause.to_string(), None);
        }

        /// Like `crash`, for a gadget whose failed call ran as operation `op`.
        fn crash_in_op(&self, cause: &str, op: torchsnap_base::console::OpId) {
            let hook = self
                .gadget
                .crash_hook
                .lock()
                .expect("not poisoned")
                .clone()
                .expect("the host installed a crash hook");
            hook(cause.to_string(), Some(op));
        }

        /// Like `crash`, with the answer of the hook.
        fn crash_answer(&self, cause: &str) -> bool {
            let hook = self
                .gadget
                .crash_hook
                .lock()
                .expect("not poisoned")
                .clone()
                .expect("the host installed a crash hook");
            hook(cause.to_string(), None)
        }

        /// Crash as often as a gadget may before the next crash turns it
        /// off.
        fn use_up_restarts(&mut self) {
            for _ in 0..3 {
                self.crash("an earlier crash");
            }
            while self.restarts.try_recv().is_ok() {}
        }

        /// Deliver the restart a crash asked for, as the host does.
        fn restart(&mut self) {
            let id = self.restarts.try_recv().expect("a restart was asked for");
            assert_eq!(&id, self.gadget.id());
            self.slot
                .submit(SlotChange::Restart, serde_json::Value::Null);
        }

        /// How many shortcut signals arrived since the last call.
        fn take_shortcut_signals(&mut self) -> usize {
            std::iter::from_fn(|| self.shortcut_signals.try_recv().ok()).count()
        }

        /// Submit `change` on a thread of its own, as the drainer
        /// that a concurrent caller finds busy.
        fn submit_on_thread(
            &self,
            change: SlotChange,
            value: serde_json::Value,
        ) -> std::thread::JoinHandle<()> {
            let slot = Arc::clone(&self.slot);
            std::thread::spawn(move || slot.submit(change, value))
        }
    }

    fn setting(key: &str) -> SlotChange {
        SlotChange::Setting(key.to_string())
    }

    // ---------------------------------------------------
    // route_setting_key
    // ---------------------------------------------------

    #[test]
    fn a_launch_start_keeps_what_turning_a_gadget_on_clears() {
        let f = fixture(RecordingGadget::default(), true);
        f.status.crashed(&gid("recorder"), "unreachable".into());
        f.status.set_problem(&gid("recorder"), Some("stale".into()));

        f.slot.start();
        assert_eq!(f.status.crashes().len(), 1);
        assert_eq!(f.status.problems().len(), 1);

        f.slot
            .submit(SlotChange::Enabled, serde_json::Value::Bool(false));
        f.slot
            .submit(SlotChange::Enabled, serde_json::Value::Bool(true));
        assert!(f.status.crashes().is_empty());
        assert!(f.status.problems().is_empty());
    }

    #[test]
    fn an_enabled_key_routes_to_the_gadgets_switch() {
        assert_eq!(
            route_setting_key("enabled.clipboard"),
            Some((gid("clipboard"), SlotChange::Enabled))
        );
    }

    #[test]
    fn a_gadget_key_routes_to_its_relative_setting() {
        assert_eq!(
            route_setting_key("gadgets.clipboard.retention_days"),
            Some((gid("clipboard"), setting("retention_days")))
        );
    }

    #[test]
    fn a_gadget_key_splits_at_the_first_dot_after_the_gadget_id() {
        assert_eq!(
            route_setting_key("gadgets.clipboard.history.limit"),
            Some((gid("clipboard"), setting("history.limit")))
        );
    }

    #[test]
    fn a_gadget_key_without_a_setting_routes_nowhere() {
        assert_eq!(route_setting_key("gadgets.clipboard"), None);
    }

    #[test]
    fn a_key_outside_the_gadget_namespaces_routes_nowhere() {
        assert_eq!(route_setting_key("global_shortcut"), None);
    }

    #[test]
    fn a_key_whose_gadget_id_breaks_the_id_rule_routes_nowhere() {
        for key in [
            "enabled.",
            "enabled.Not An Id",
            "enabled.-edge-",
            "gadgets..volume",
            "gadgets.Not An Id.volume",
            "gadgets.../etc.volume",
        ] {
            assert_eq!(route_setting_key(key), None, "{key}");
        }
    }

    // ---------------------------------------------------
    // A panicking gadget
    // ---------------------------------------------------

    #[test]
    fn a_gadget_runs_its_setting_change_inside_a_recovery_scope() {
        let fixture = fixture(RecordingGadget::default(), true);

        fixture.slot.submit(setting("any"), json!(1));

        // The panic hook reads the scope to tell this recovered panic
        // from a crash.
        assert!(
            !torchsnap_base::panics::is_recovering(),
            "the scope has ended"
        );
        assert_eq!(
            *fixture.gadget.in_scope.lock().expect("not poisoned"),
            [true]
        );
    }

    #[test]
    fn a_panic_in_setting_changed_leaves_the_slot_delivering() {
        let fixture = fixture(
            RecordingGadget {
                panic_on_setting: Some("boom"),
                ..RecordingGadget::default()
            },
            true,
        );

        fixture.slot.submit(setting("boom"), json!(1));
        fixture.slot.submit(setting("after"), json!(2));

        assert_eq!(
            fixture.setting_changes(),
            vec![
                ("boom".to_string(), json!(1)),
                ("after".to_string(), json!(2))
            ]
        );
    }

    #[test]
    fn a_panic_in_setting_changed_writes_one_error_about_its_gadget() {
        let collector = Collector::new(true);
        let fixture = fixture_logging_to(
            RecordingGadget {
                panic_on_setting: Some("boom"),
                ..RecordingGadget::default()
            },
            true,
            collector.log(),
        );

        fixture.slot.submit(setting("boom"), json!(1));

        let records: Vec<_> = collector.records().into_iter().skip(1).collect();
        assert_eq!(records.len(), 1, "{records:#?}");
        assert_eq!(records[0].level, torchsnap_base::console::Level::Error);
        assert_eq!(records[0].gadget.as_deref(), Some("recorder"));
        assert!(
            records[0].message.contains("gadget bug in setting_changed"),
            "{}",
            records[0].message
        );
    }

    #[test]
    fn a_panic_keeps_the_rest_of_its_batch() {
        let fixture = fixture(
            RecordingGadget {
                panic_on_setting: Some("boom"),
                ..RecordingGadget::default()
            },
            true,
        );

        // Queued together, so one drain handles all three in order.
        fixture.slot.dispatcher.enqueue(setting("boom"), json!(1));
        fixture.slot.dispatcher.enqueue(setting("after"), json!(2));
        fixture.slot.submit(setting("last"), json!(3));

        let keys: Vec<String> = fixture
            .setting_changes()
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        assert_eq!(keys, ["boom", "after", "last"]);
    }

    // ---------------------------------------------------
    // deliver_setting_change
    // ---------------------------------------------------

    /// Two running slots, for gadgets `first` and `second`.
    fn two_slots() -> (Vec<GadgetSlot>, Arc<RecordingGadget>, Arc<RecordingGadget>) {
        let first = fixture(
            RecordingGadget {
                id: gid("first"),
                ..RecordingGadget::default()
            },
            true,
        )
        .already_running();
        let second = fixture(
            RecordingGadget {
                id: gid("second"),
                ..RecordingGadget::default()
            },
            true,
        )
        .already_running();
        let (first_gadget, second_gadget) = (Arc::clone(&first.gadget), Arc::clone(&second.gadget));
        let slots = [first.slot, second.slot]
            .into_iter()
            .map(|slot| Arc::into_inner(slot).expect("the fixture holds the only reference"))
            .collect();
        (slots, first_gadget, second_gadget)
    }

    #[test]
    fn a_change_goes_to_the_slot_of_its_gadget() {
        let (slots, first, second) = two_slots();

        deliver_setting_change(&slots, "gadgets.second.theme", json!("dark"));
        deliver_setting_change(&slots, "enabled.first", json!(false));

        assert_eq!(first.disables.load(Ordering::SeqCst), 1);
        assert!(
            first
                .setting_changes
                .lock()
                .expect("not poisoned")
                .is_empty()
        );
        assert_eq!(second.disables.load(Ordering::SeqCst), 0);
        assert_eq!(
            *second.setting_changes.lock().expect("not poisoned"),
            [("theme".to_string(), json!("dark"))]
        );
    }

    #[test]
    fn a_change_for_a_gadget_id_that_breaks_the_id_rule_is_ignored() {
        let (slots, first, second) = two_slots();

        deliver_setting_change(&slots, "enabled.First", json!(false));
        deliver_setting_change(&slots, "gadgets.Not An Id.theme", json!("dark"));
        deliver_setting_change(&slots, "gadgets..theme", json!("dark"));

        for gadget in [first, second] {
            assert_eq!(gadget.disables.load(Ordering::SeqCst), 0);
            assert!(
                gadget
                    .setting_changes
                    .lock()
                    .expect("not poisoned")
                    .is_empty()
            );
        }
        assert!(slots.iter().all(GadgetSlot::is_active));
    }

    #[test]
    fn a_change_for_no_registered_gadget_is_ignored() {
        let (slots, first, second) = two_slots();

        deliver_setting_change(&slots, "gadgets.ghost.theme", json!("dark"));
        deliver_setting_change(&slots, "enabled.ghost", json!(false));
        deliver_setting_change(&slots, "global_shortcut", json!("Cmd+Space"));

        for gadget in [first, second] {
            assert_eq!(gadget.disables.load(Ordering::SeqCst), 0);
            assert!(
                gadget
                    .setting_changes
                    .lock()
                    .expect("not poisoned")
                    .is_empty()
            );
        }
        assert!(slots.iter().all(GadgetSlot::is_active));
    }

    // ---------------------------------------------------
    // One caller at a time
    // ---------------------------------------------------

    #[test]
    fn switching_a_running_gadget_off_stops_it_and_signals_the_shortcut_reactor() {
        let mut f = fixture(RecordingGadget::default(), true).already_running();

        f.slot.submit(SlotChange::Enabled, json!(false));

        assert_eq!(f.disables(), 1);
        assert!(!f.slot.is_active());
        assert_eq!(f.take_shortcut_signals(), 1);
    }

    #[test]
    fn switching_a_stopped_gadget_on_starts_it_and_signals_the_shortcut_reactor() {
        let mut f = fixture(RecordingGadget::default(), false);

        f.slot.submit(SlotChange::Enabled, json!(true));

        assert_eq!(f.enables(), 1);
        assert!(f.slot.is_active());
        assert_eq!(f.take_shortcut_signals(), 1);
    }

    #[test]
    fn an_enabled_value_that_is_not_a_bool_counts_as_on() {
        let f = fixture(RecordingGadget::default(), false);

        f.slot.submit(SlotChange::Enabled, json!("yes"));

        assert_eq!(f.enables(), 1);
        assert!(f.slot.is_active());
    }

    #[test]
    fn a_failed_start_is_recorded_with_the_hosts_failures() {
        let gadget = RecordingGadget {
            fail_enable: true,
            ..RecordingGadget::default()
        };
        let f = fixture(gadget, false);

        f.slot.submit(SlotChange::Enabled, json!(true));

        assert!(!f.slot.is_active());
        assert_eq!(
            f.status
                .enable_failures()
                .get("recorder")
                .map(String::as_str),
            Some("no display")
        );
    }

    #[test]
    fn a_setting_change_reaches_the_gadget_by_its_relative_key() {
        let mut f = fixture(RecordingGadget::default(), true);

        f.slot.submit(setting("theme"), json!("dark"));

        assert_eq!(f.setting_changes(), [("theme".to_string(), json!("dark"))]);
        assert_eq!(f.take_shortcut_signals(), 0);
    }

    #[test]
    fn setting_changes_arrive_in_the_order_they_were_made() {
        let f = fixture(RecordingGadget::default(), true);

        f.slot.submit(setting("theme"), json!("dark"));
        f.slot.submit(setting("limit"), json!(10));

        assert_eq!(
            f.setting_changes(),
            [
                ("theme".to_string(), json!("dark")),
                ("limit".to_string(), json!(10)),
            ]
        );
    }

    // ---------------------------------------------------
    // A second caller while a change is being delivered
    //
    // The drainer runs on its own thread and is held in the
    // gadget; the test thread is the second caller.
    // ---------------------------------------------------

    #[test]
    fn a_setting_changed_while_another_is_delivered_follows_it() {
        let (gadget, control) = RecordingGadget::default().with_setting_gate();
        let f = fixture(gadget, true);

        let drainer = f.submit_on_thread(setting("theme"), json!("dark"));
        control.wait_until_started();
        f.slot.submit(setting("limit"), json!(10));
        control.release();
        drainer.join().expect("the drainer finishes");

        assert_eq!(
            f.setting_changes(),
            [
                ("theme".to_string(), json!("dark")),
                ("limit".to_string(), json!(10)),
            ]
        );
    }

    #[test]
    fn a_switch_off_while_the_gadget_starts_stops_it_afterwards() {
        let (gadget, control) = RecordingGadget::default().with_enable_gate();
        let f = fixture(gadget, false);

        let drainer = f.submit_on_thread(SlotChange::Enabled, json!(true));
        control.wait_until_started();
        f.slot.submit(SlotChange::Enabled, json!(false));
        control.release();
        drainer.join().expect("the drainer finishes");

        assert_eq!(f.enables(), 1);
        assert_eq!(f.disables(), 1);
        assert!(!f.slot.is_active());
    }

    // A switch and a setting change land in one queue; whichever
    // caller drains it must handle both kinds.

    #[test]
    fn a_setting_changed_while_the_gadget_starts_reaches_it() {
        let (gadget, control) = RecordingGadget::default().with_enable_gate();
        let f = fixture(gadget, false);

        let drainer = f.submit_on_thread(SlotChange::Enabled, json!(true));
        control.wait_until_started();
        f.slot.submit(setting("theme"), json!("dark"));
        control.release();
        drainer.join().expect("the drainer finishes");

        assert_eq!(f.setting_changes(), [("theme".to_string(), json!("dark"))]);
    }

    #[test]
    fn a_retry_that_lands_while_a_setting_is_delivered_starts_the_gadget() {
        let (gadget, control) = RecordingGadget::default().with_setting_gate();
        let f = fixture(gadget, false);

        let drainer = f.submit_on_thread(setting("theme"), json!("dark"));
        control.wait_until_started();
        f.slot.submit(SlotChange::Enabled, json!(true));
        control.release();
        drainer.join().expect("the drainer finishes");

        assert_eq!(f.enables(), 1);
        assert!(f.slot.is_active());
        assert_eq!(f.setting_changes(), [("theme".to_string(), json!("dark"))]);
    }

    #[test]
    fn a_switch_off_that_lands_while_a_setting_is_delivered_stops_the_gadget() {
        let (gadget, control) = RecordingGadget::default().with_setting_gate();
        let f = fixture(gadget, true).already_running();

        let drainer = f.submit_on_thread(setting("theme"), json!("dark"));
        control.wait_until_started();
        f.slot.submit(SlotChange::Enabled, json!(false));
        control.release();
        drainer.join().expect("the drainer finishes");

        assert_eq!(f.disables(), 1);
        assert!(!f.slot.is_active());
        assert_eq!(f.setting_changes(), [("theme".to_string(), json!("dark"))]);
    }

    #[test]
    fn a_gadget_setting_named_like_the_switch_stays_a_setting() {
        let (gadget, control) = RecordingGadget::default().with_enable_gate();
        let f = fixture(gadget, false);

        let drainer = f.submit_on_thread(SlotChange::Enabled, json!(true));
        control.wait_until_started();
        f.slot.submit(setting("enabled.recorder"), json!(false));
        control.release();
        drainer.join().expect("the drainer finishes");

        assert!(f.slot.is_active());
        assert_eq!(f.disables(), 0);
        assert_eq!(
            f.setting_changes(),
            [("enabled.recorder".to_string(), json!(false))]
        );
    }

    #[test]
    fn the_shortcut_signal_follows_a_switch_applied_by_another_caller() {
        let (gadget, control) = RecordingGadget::default().with_setting_gate();
        let mut f = fixture(gadget, true).already_running();

        let drainer = f.submit_on_thread(setting("theme"), json!("dark"));
        control.wait_until_started();
        f.slot.submit(SlotChange::Enabled, json!(false));
        let before_the_switch_applied = f.take_shortcut_signals();
        control.release();
        drainer.join().expect("the drainer finishes");

        assert_eq!(before_the_switch_applied, 0);
        assert_eq!(f.disables(), 1);
        assert_eq!(f.take_shortcut_signals(), 1);
    }

    // ---------------------------------------------------
    // Start and quit go through the slot
    // ---------------------------------------------------

    #[test]
    fn the_start_enables_a_gadget_that_is_switched_on() {
        let f = fixture(RecordingGadget::default(), true);

        f.slot.start();

        assert_eq!(f.enables(), 1);
    }

    #[test]
    fn a_switch_off_during_the_startup_enable_waits_for_it() {
        let (gadget, control) = RecordingGadget::default().with_enable_gate();
        let f = fixture(gadget, true);

        let starter = f.start_on_thread();
        control.wait_until_started();
        f.slot.submit(SlotChange::Enabled, json!(false));
        control.release();
        starter.join().expect("the starter finishes");

        assert_eq!(
            f.events(),
            ["enable-start", "enable-end", "disable-start", "disable-end"]
        );
        assert_eq!(f.max_in_flight(), 1);
    }

    #[test]
    fn a_switch_off_before_the_start_ran_is_not_undone_by_it() {
        let f = fixture(RecordingGadget::default(), true);

        f.slot.submit(SlotChange::Enabled, json!(false));
        f.slot.start();

        assert_eq!(f.enables(), 0);
    }

    #[test]
    fn off_on_and_start_enable_the_gadget_once() {
        let f = fixture(RecordingGadget::default(), true);

        f.slot.submit(SlotChange::Enabled, json!(false));
        f.slot.submit(SlotChange::Enabled, json!(true));
        f.slot.start();

        assert_eq!(f.enables(), 1);
    }

    #[test]
    fn a_failed_start_is_recorded_and_signals_the_reactor() {
        let mut f = fixture(
            RecordingGadget {
                fail_enable: true,
                ..RecordingGadget::default()
            },
            true,
        );

        f.slot.start();

        assert!(!f.slot.is_active());
        assert_eq!(f.status.enable_failures().len(), 1);
        assert_eq!(f.take_shortcut_signals(), 1);
    }

    /// A recorder with the test-only notes view, and the view's notes.
    fn with_notes_view(
        gadget: RecordingGadget,
    ) -> (
        RecordingGadget,
        Arc<torchsnap_gadget_services::host_api::views::native::testing::Notes>,
    ) {
        let notes =
            torchsnap_gadget_services::host_api::views::native::testing::Notes::with(&["milk"]);
        let host = torchsnap_gadget_services::host_api::views::ViewHost::<
            torchsnap_gadget_services::host_api::views::native::testing::NotesView,
        >::new(Arc::clone(&notes));
        (gadget.with_views(Arc::new(host)), notes)
    }

    /// Open the notes view on the slot's lane; its sink's receiver.
    fn open_notes(
        slot: &GadgetSlot,
    ) -> tokio::sync::mpsc::UnboundedReceiver<torchsnap_gadget_services::host_api::views::ViewMessage>
    {
        let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
        slot.view_sessions()
            .expect("a running native gadget has sessions")
            .open(
                torchsnap_gadget_services::host_api::views::native::testing::request("notes", ""),
                sink,
            )
            .expect("opens");
        assert!(matches!(
            next_view_message(&mut messages),
            torchsnap_gadget_services::host_api::views::ViewMessage::Update { .. }
        ));
        messages
    }

    fn next_view_message(
        messages: &mut tokio::sync::mpsc::UnboundedReceiver<
            torchsnap_gadget_services::host_api::views::ViewMessage,
        >,
    ) -> torchsnap_gadget_services::host_api::views::ViewMessage {
        torchsnap_base::runtime::block_on(async {
            tokio::time::timeout(GATE_TIMEOUT, messages.recv())
                .await
                .expect("a message comes")
                .expect("the lane keeps the channel open")
        })
    }

    #[test]
    fn a_native_gadgets_views_run_while_it_runs_and_close_before_its_disable() {
        let (gadget, notes) = with_notes_view(RecordingGadget::default());
        let f = fixture(gadget, true);
        assert!(f.slot.views().is_empty(), "no views before the start");
        assert!(f.slot.view_sessions().is_none());

        f.slot.start();
        assert_eq!(f.slot.views()[0].name, "notes");
        assert_eq!(
            claimed_prefixes(&f.slot).len(),
            1,
            "the view's prefix routes"
        );
        let mut messages = open_notes(&f.slot);
        notes.take_log();

        f.slot.submit(SlotChange::Enabled, json!(false));

        assert!(matches!(
            next_view_message(&mut messages),
            torchsnap_gadget_services::host_api::views::ViewMessage::Ended {
                reason: torchsnap_gadget_services::host_api::views::EndReason::Disabled,
                ..
            }
        ));
        assert_eq!(notes.take_log(), ["close"]);
        assert_eq!(f.disables(), 1);
        assert!(f.slot.views().is_empty());
        assert!(f.slot.view_sessions().is_none());
    }

    /// Opens the notes view and holds its next call: the session's
    /// receiver, and the sender that releases the call.
    fn hold_a_notes_call(
        slot: &GadgetSlot,
        notes: &torchsnap_gadget_services::host_api::views::native::testing::Notes,
    ) -> (
        tokio::sync::mpsc::UnboundedReceiver<
            torchsnap_gadget_services::host_api::views::ViewMessage,
        >,
        std_mpsc::Sender<()>,
    ) {
        let sessions = slot
            .view_sessions()
            .expect("a running native gadget has sessions");
        let (sink, mut messages) = tokio::sync::mpsc::unbounded_channel();
        let id = sessions
            .open(
                torchsnap_gadget_services::host_api::views::native::testing::request("notes", ""),
                sink,
            )
            .expect("opens");
        next_view_message(&mut messages);
        let (entered, release) = notes.hold_next_update();
        sessions.send(
            id,
            torchsnap_gadget_services::host_api::views::UiEvent::Query("m".into()),
            None,
        );
        entered.recv_timeout(GATE_TIMEOUT).expect("the call runs");
        (messages, release)
    }

    #[test]
    fn a_switch_off_while_a_native_views_call_runs_skips_the_gadgets_disable() {
        let (gadget, notes) = with_notes_view(RecordingGadget::default());
        let f = fixture(gadget, true).with_native_views_wait(std::time::Duration::ZERO);
        f.slot.start();
        let (_messages, release) = hold_a_notes_call(&f.slot, &notes);

        f.slot.submit(SlotChange::Enabled, json!(false));

        assert_eq!(f.disables(), 0, "no disable beside the view's call");
        assert!(!f.slot.running.load(Ordering::SeqCst));
        release.send(()).expect("the call waits");
    }

    #[test]
    fn quit_while_a_native_views_call_runs_skips_the_gadgets_disable() {
        let (gadget, notes) = with_notes_view(RecordingGadget::default());
        let f = fixture(gadget, true);
        f.slot.start();
        let (_messages, release) = hold_a_notes_call(&f.slot, &notes);

        disable_slots_within(std::slice::from_ref(&*f.slot), std::time::Duration::ZERO);

        assert_eq!(
            f.gadget.teardown_calls().len(),
            1,
            "begin_shutdown only: {:?}",
            f.gadget.teardown_calls()
        );
        release.send(()).expect("the call waits");
    }

    #[test]
    fn a_native_gadget_that_fails_to_start_gets_no_views() {
        let (mut gadget, _notes) = with_notes_view(RecordingGadget::default());
        gadget.fail_enable = true;
        let f = fixture(gadget, true);
        f.slot.start();
        assert!(f.slot.view_sessions().is_none());
    }

    #[test]
    fn quit_ends_a_native_gadgets_views_and_closes_them_before_its_disable() {
        let (gadget, notes) = with_notes_view(RecordingGadget::default());
        let f = fixture(gadget, true);
        f.slot.start();
        let mut messages = open_notes(&f.slot);
        notes.take_log();

        disable_slots(std::slice::from_ref(&*f.slot));

        assert!(matches!(
            next_view_message(&mut messages),
            torchsnap_gadget_services::host_api::views::ViewMessage::Ended {
                reason: torchsnap_gadget_services::host_api::views::EndReason::Disabled,
                ..
            }
        ));
        assert_eq!(notes.take_log(), ["close"]);
        assert_eq!(
            f.gadget.teardown_calls().len(),
            2,
            "begin_shutdown, disable_by"
        );
        assert!(f.slot.view_sessions().is_none());
    }

    #[test]
    fn quit_waits_for_an_enable_in_flight_and_then_disables() {
        let (gadget, control) = RecordingGadget::default().with_enable_gate();
        let f = fixture(gadget, false);

        let enabler = f.submit_on_thread(SlotChange::Enabled, json!(true));
        control.wait_until_started();
        let slot = Arc::clone(&f.slot);
        let (quit_done, quit_finished) = std_mpsc::channel();
        let quitter = std::thread::spawn(move || {
            disable_slots(std::slice::from_ref(&*slot));
            quit_done.send(()).expect("the test waits for the quit");
        });
        // The quit has begun once the slot takes no more changes; it
        // then waits for the lifecycle lock the enable holds.
        wait_until("the quit begins", || {
            f.slot.shutting_down.load(Ordering::SeqCst)
        });
        assert!(
            quit_finished.try_recv().is_err(),
            "the quit waits for the enable in flight"
        );
        control.release();
        quit_finished
            .recv_timeout(GATE_TIMEOUT)
            .expect("the quit did not finish within 10 s");
        enabler.join().expect("the enabler finishes");
        quitter.join().expect("the quit finishes");

        assert_eq!(
            f.events(),
            ["enable-start", "enable-end", "disable-start", "disable-end"]
        );
        assert_eq!(f.max_in_flight(), 1);
    }

    #[test]
    fn nothing_starts_after_quit() {
        let f = fixture(RecordingGadget::default(), false);

        disable_slots(std::slice::from_ref(&*f.slot));
        f.slot.submit(SlotChange::Enabled, json!(true));
        f.slot.start();

        assert_eq!(f.enables(), 0);
    }

    #[test]
    fn quit_before_the_start_ran_calls_no_disable() {
        let f = fixture(RecordingGadget::default(), true);

        disable_slots(std::slice::from_ref(&*f.slot));
        f.slot.start();

        assert_eq!(f.disables(), 0);
        assert_eq!(f.enables(), 0);
    }

    #[test]
    fn quit_begins_every_shutdown_before_any_gadget_is_disabled_under_one_deadline() {
        let first = fixture(RecordingGadget::default(), true).already_running();
        let second = fixture(
            RecordingGadget {
                id: gid("second"),
                ..RecordingGadget::default()
            },
            true,
        )
        .already_running();
        let (one, two) = (Arc::clone(&first.gadget), Arc::clone(&second.gadget));
        let slots: Vec<GadgetSlot> = [first, second]
            .into_iter()
            .map(|fixture| {
                Arc::try_unwrap(fixture.slot)
                    .unwrap_or_else(|_| panic!("the fixture holds the only slot handle"))
            })
            .collect();

        disable_slots(&slots);

        let (a, b) = (one.teardown_calls(), two.teardown_calls());
        let names = |calls: &[(&'static str, usize)]| calls.iter().map(|c| c.0).collect::<Vec<_>>();
        assert_eq!(names(&a), ["begin_shutdown", "disable_by"]);
        assert_eq!(names(&b), ["begin_shutdown", "disable_by"]);
        let (da, db) = (
            one.deadline
                .lock()
                .expect("not poisoned")
                .expect("a deadline"),
            two.deadline
                .lock()
                .expect("not poisoned")
                .expect("a deadline"),
        );
        assert_eq!(da, db, "one shared deadline");
        let latest_begin = a[0].1.max(b[0].1);
        let earliest_disable = a[1].1.min(b[1].1);
        assert!(
            latest_begin < earliest_disable,
            "every shutdown begins before the first disable: {a:?} {b:?}"
        );
    }

    /// Slots for `count` running gadgets that do not stop until they are cut.
    fn stuck_slots(count: usize) -> (Vec<GadgetSlot>, Vec<Arc<RecordingGadget>>) {
        let fixtures: Vec<Fixture> = (0..count)
            .map(|_| fixture(RecordingGadget::default().stuck_until_cut(), true).already_running())
            .collect();
        let gadgets = fixtures.iter().map(|f| Arc::clone(&f.gadget)).collect();
        let slots = fixtures
            .into_iter()
            .map(|f| {
                Arc::try_unwrap(f.slot)
                    .unwrap_or_else(|_| panic!("the fixture holds the only slot handle"))
            })
            .collect();
        (slots, gadgets)
    }

    #[test]
    fn quit_cuts_every_stuck_gadget_at_the_deadline_without_waiting_for_the_others() {
        let (slots, gadgets) = stuck_slots(3);

        disable_slots_within(&slots, std::time::Duration::from_millis(20));

        for gadget in &gadgets {
            assert!(
                gadget.ended_cut.load(Ordering::SeqCst),
                "the cut came before the wait of this gadget ended"
            );
            let deadline = gadget
                .deadline
                .lock()
                .expect("not poisoned")
                .expect("a deadline");
            let cuts = gadget.cut_times();
            assert_eq!(cuts.len(), 1, "one cut per gadget");
            assert!(cuts[0] >= deadline, "no cut before the deadline");
        }
    }

    /// The quit disables the gadgets side by side under its one deadline, so
    /// it lasts as long as the slowest gadget and not as long as all of them
    /// one after another.
    #[test]
    fn quit_disables_the_gadgets_side_by_side() {
        const EACH: std::time::Duration = std::time::Duration::from_millis(300);
        let fixtures: Vec<Fixture> = (0..4)
            .map(|index| {
                fixture(
                    RecordingGadget {
                        id: gid(&format!("slow-{index}")),
                        ..RecordingGadget::default().disabling_for(EACH)
                    },
                    true,
                )
                .already_running()
            })
            .collect();
        let gadgets: Vec<_> = fixtures.iter().map(|f| Arc::clone(&f.gadget)).collect();
        let slots = owned_slots(fixtures);
        let started = std::time::Instant::now();

        disable_slots(&slots);

        let elapsed = started.elapsed();
        assert!(
            gadgets
                .iter()
                .all(|gadget| gadget.disables.load(Ordering::SeqCst) == 1),
            "every gadget is disabled"
        );
        assert!(
            elapsed < EACH * 3,
            "four disables of {EACH:?} took {elapsed:?}: they ran one after another"
        );
    }

    /// A gadget gets one promise for saving and cleaning up, whether it is
    /// turned off or the app quits.
    #[test]
    fn the_quit_waits_as_long_as_a_gadget_may_take_to_tear_down() {
        assert_eq!(
            QUIT_TIMEOUT,
            torchsnap_gadget_runtime::runtime::limits::TEARDOWN_LIMIT
        );
    }

    #[test]
    fn quit_cuts_nothing_when_every_gadget_stops_before_the_deadline() {
        let first = fixture(RecordingGadget::default(), true).already_running();
        let second = fixture(
            RecordingGadget {
                id: gid("second"),
                ..RecordingGadget::default()
            },
            true,
        )
        .already_running();
        let gadgets = [Arc::clone(&first.gadget), Arc::clone(&second.gadget)];
        let slots: Vec<GadgetSlot> = [first, second]
            .into_iter()
            .map(|f| Arc::try_unwrap(f.slot).unwrap_or_else(|_| panic!("one handle")))
            .collect();
        let (done, finished) = std_mpsc::channel();

        let quitter = std::thread::spawn(move || {
            disable_slots_within(&slots, std::time::Duration::from_secs(60));
            done.send(()).expect("the test waits for the quit");
        });

        finished
            .recv_timeout(GATE_TIMEOUT)
            .expect("the quit does not wait for the deadline of a gadget that stopped");
        quitter.join().expect("the quit finishes");
        assert!(gadgets.iter().all(|g| g.cut_times().is_empty()));
    }

    #[test]
    fn quit_cuts_no_gadget_that_is_off() {
        let off = fixture(RecordingGadget::default().stuck_until_cut(), false);
        let busy = fixture(
            RecordingGadget {
                id: gid("busy"),
                ..RecordingGadget::default().stuck_until_cut()
            },
            true,
        )
        .already_running();
        let gadgets = [Arc::clone(&off.gadget), Arc::clone(&busy.gadget)];
        let slots: Vec<GadgetSlot> = [off, busy]
            .into_iter()
            .map(|f| Arc::try_unwrap(f.slot).unwrap_or_else(|_| panic!("one handle")))
            .collect();

        disable_slots_within(&slots, std::time::Duration::from_millis(20));

        assert_eq!(gadgets[0].cut_times().len(), 0, "off");
        assert_eq!(gadgets[1].cut_times().len(), 1, "stuck");
    }

    /// The slots of `fixtures`, owned, for a quit over several gadgets.
    fn owned_slots(fixtures: Vec<Fixture>) -> Vec<GadgetSlot> {
        fixtures
            .into_iter()
            .map(|fixture| {
                Arc::try_unwrap(fixture.slot)
                    .unwrap_or_else(|_| panic!("the fixture holds the only slot handle"))
            })
            .collect()
    }

    /// A running gadget that panics as `gadget` says, and a running one
    /// after it that does not.
    fn quit_after_a_panicking_gadget(
        gadget: RecordingGadget,
    ) -> (Arc<RecordingGadget>, Arc<RecordingGadget>, Vec<GadgetSlot>) {
        let panicking = fixture(gadget, true).already_running();
        let next = fixture(
            RecordingGadget {
                id: gid("next"),
                ..RecordingGadget::default()
            },
            true,
        )
        .already_running();
        let (one, two) = (Arc::clone(&panicking.gadget), Arc::clone(&next.gadget));
        (one, two, owned_slots(vec![panicking, next]))
    }

    #[test]
    fn a_panic_in_disable_leaves_the_quit_to_the_other_gadgets() {
        let (panicking, next, slots) = quit_after_a_panicking_gadget(RecordingGadget {
            panic_on_disable: true,
            ..RecordingGadget::default()
        });

        disable_slots(&slots);

        assert_eq!(panicking.disables.load(Ordering::SeqCst), 1);
        assert_eq!(next.disables.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_panic_in_begin_shutdown_leaves_the_quit_to_every_gadget() {
        let (panicking, next, slots) = quit_after_a_panicking_gadget(RecordingGadget {
            panic_on_begin_shutdown: true,
            ..RecordingGadget::default()
        });

        disable_slots(&slots);

        let names = |gadget: &RecordingGadget| {
            gadget
                .teardown_calls()
                .iter()
                .map(|call| call.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&next), ["begin_shutdown", "disable_by"]);
        assert_eq!(names(&panicking), ["begin_shutdown", "disable_by"]);
        assert_eq!(panicking.disables.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_panic_during_quit_writes_one_error_about_its_gadget() {
        let collector = Collector::new(true);
        let f = fixture_logging_to(
            RecordingGadget {
                panic_on_disable: true,
                ..RecordingGadget::default()
            },
            true,
            collector.log(),
        )
        .already_running();

        disable_slots(std::slice::from_ref(&*f.slot));

        let records: Vec<_> = collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.disable")
            .collect();
        assert_eq!(records.len(), 1, "{records:#?}");
        assert_eq!(records[0].level, torchsnap_base::console::Level::Error);
        assert_eq!(records[0].gadget.as_deref(), Some("recorder"));
        assert!(
            records[0].message.contains("gadget bug in disable"),
            "{}",
            records[0].message
        );
    }

    #[test]
    fn switching_a_gadget_off_cuts_its_start_before_it_waits_for_the_lifecycle() {
        let (gadget, gate) = RecordingGadget::default().with_enable_gate();
        let f = fixture(gadget, true);
        let starting = {
            let slot = Arc::clone(&f.slot);
            std::thread::spawn(move || slot.start())
        };
        gate.wait_until_started();

        f.slot
            .submit(SlotChange::Enabled, serde_json::Value::Bool(false));

        let calls: Vec<&str> = f.gadget.teardown_calls().iter().map(|c| c.0).collect();
        assert_eq!(calls, ["abort_start"], "while enable() still runs");
        gate.release();
        starting.join().expect("the start thread ends");
    }

    #[test]
    fn a_pending_off_cuts_the_start_that_runs() {
        let f = fixture(RecordingGadget::default(), true);
        f.slot.dispatcher.enqueue(SlotChange::Enabled, json!(false));

        f.slot.cut_start_for_pending_off();

        let calls: Vec<&str> = f.gadget.teardown_calls().iter().map(|c| c.0).collect();
        assert_eq!(calls, ["abort_start"]);
    }

    #[test]
    fn a_switch_back_on_queued_after_the_off_keeps_the_start() {
        let f = fixture(RecordingGadget::default(), true);
        f.slot.dispatcher.enqueue(SlotChange::Enabled, json!(false));
        f.slot.dispatcher.enqueue(SlotChange::Enabled, json!(true));

        f.slot.cut_start_for_pending_off();

        assert!(f.gadget.teardown_calls().is_empty());
    }

    #[test]
    fn an_off_a_drain_already_took_cuts_nothing() {
        let f = fixture(RecordingGadget::default(), true);

        f.slot.cut_start_for_pending_off();

        assert!(f.gadget.teardown_calls().is_empty());
    }

    #[test]
    fn a_switch_off_is_queued_before_the_start_is_cut() {
        let (gadget, gate) = RecordingGadget::default().with_enable_gate();
        let f = fixture(gadget, true);
        let starting = f.start_on_thread();
        gate.wait_until_started();

        f.slot.submit(SlotChange::Enabled, json!(false));

        assert_eq!(
            f.slot.dispatcher.pending(&SlotChange::Enabled),
            Some(json!(false)),
            "the start's drain has not reached the off yet"
        );
        gate.release();
        starting.join().expect("the start thread ends");
    }

    #[test]
    fn quit_disables_a_running_gadget_once_and_skips_one_that_is_off() {
        let running = fixture(RecordingGadget::default(), true);
        running.slot.start();
        let off = fixture(RecordingGadget::default(), false);

        disable_slots(std::slice::from_ref(&*running.slot));
        disable_slots(std::slice::from_ref(&*off.slot));

        assert_eq!(running.disables(), 1);
        assert_eq!(off.disables(), 0);
    }

    #[test]
    fn nothing_starts_after_the_quit() {
        let f = fixture(RecordingGadget::default(), true);
        f.slot.start();

        disable_slots(std::slice::from_ref(&*f.slot));
        f.slot.submit(SlotChange::Enabled, json!(true));

        assert_eq!(f.enables(), 1);
    }

    #[test]
    fn a_gadget_panic_does_not_block_a_later_switch_or_the_quit() {
        let f = fixture(
            RecordingGadget {
                panic_on_setting: Some("boom"),
                ..RecordingGadget::default()
            },
            true,
        );
        f.slot.start();
        f.slot.submit(setting("boom"), json!(1));

        f.slot.submit(SlotChange::Enabled, json!(false));
        disable_slots(std::slice::from_ref(&*f.slot));

        assert_eq!(f.disables(), 1, "the switch still disables the gadget");
    }

    #[test]
    fn a_crash_during_quit_changes_nothing() {
        let mut f = fixture(RecordingGadget::default(), true);
        f.slot.start();
        f.use_up_restarts();
        disable_slots(std::slice::from_ref(&*f.slot));

        f.crash("unreachable");

        assert!(f.status.crashes().is_empty());
        assert_eq!(f.store.get("enabled.recorder"), Some(json!(true)));
    }

    // ---------------------------------------------------
    // A crashed gadget is started again
    // ---------------------------------------------------

    #[test]
    fn the_first_three_crashes_ask_for_a_restart_and_leave_the_switch() {
        let mut f = fixture(RecordingGadget::default(), true).already_running();
        f.status.set_problem(&gid("recorder"), Some("stale".into()));

        for _ in 0..3 {
            f.crash("unreachable");
            f.restart();
        }

        assert!(f.slot.is_active());
        assert_eq!(f.enables(), 3);
        assert_eq!(f.disables(), 0, "a crashed instance is already gone");
        assert_eq!(f.store.save_count(), 0);
        assert!(f.store.notified().is_empty());
        assert!(f.status.crashes().is_empty(), "no notice");
        assert!(f.status.problems().is_empty());
        assert_eq!(f.take_shortcut_signals(), 0, "the shortcuts stay");
    }

    #[test]
    fn crashes_older_than_an_hour_do_not_count() {
        let mut f = fixture(RecordingGadget::default(), true);
        f.use_up_restarts();
        f.clock.advance(std::time::Duration::from_secs(60 * 60));

        assert!(!f.crash_answer("unreachable"));

        f.restart();
        assert!(f.slot.is_active());
    }

    #[test]
    fn crashes_just_under_an_hour_old_count() {
        let mut f = fixture(RecordingGadget::default(), true);
        f.use_up_restarts();
        f.clock.advance(std::time::Duration::from_secs(60 * 60 - 1));

        assert!(f.crash_answer("unreachable"));

        assert!(f.restarts.try_recv().is_err(), "no restart");
    }

    #[test]
    fn turning_the_gadget_on_again_starts_the_count_of_crashes_at_zero() {
        let mut f = fixture(RecordingGadget::default(), true);
        f.use_up_restarts();
        f.crash("unreachable");
        f.slot.submit(SlotChange::Enabled, json!(true));

        assert!(!f.crash_answer("unreachable"), "it is started again");

        f.restart();
        assert!(f.slot.is_active());
    }

    #[test]
    fn a_restart_takes_a_new_place_in_the_start_order_and_ends_the_start_notes() {
        let mut f = fixture(RecordingGadget::default(), true);
        f.slot.start();
        let first_place = f.slot.start_order.load(Ordering::SeqCst);
        let console = Collector::new(false).log();
        for kind in [HostNoteKind::Pictures, HostNoteKind::SqlWorker] {
            f.status
                .set_host_note(&gid("recorder"), kind, "note".into(), &console);
        }

        f.crash("unreachable");
        f.restart();

        assert!(f.slot.start_order.load(Ordering::SeqCst) > first_place);
        assert_eq!(
            notes_of(&f.status, &gid("recorder")),
            [(HostNoteKind::SqlWorker, "note".to_owned())]
        );
    }

    #[test]
    fn a_gadget_turned_off_before_its_restart_stays_off() {
        let mut f = fixture(RecordingGadget::default(), true).already_running();
        f.crash("unreachable");
        f.slot.submit(SlotChange::Enabled, json!(false));

        f.restart();

        assert_eq!(f.enables(), 0);
        assert_eq!(f.disables(), 0);
        assert!(!f.slot.is_active());
    }

    #[test]
    fn a_gadget_turned_off_and_on_before_its_restart_starts_once() {
        let mut f = fixture(RecordingGadget::default(), true).already_running();
        f.crash("unreachable");
        f.slot.submit(SlotChange::Enabled, json!(false));
        f.slot.submit(SlotChange::Enabled, json!(true));

        f.restart();

        assert_eq!(f.enables(), 1);
    }

    #[test]
    fn a_restart_that_arrives_during_the_quit_starts_nothing() {
        let mut f = fixture(RecordingGadget::default(), true).already_running();
        f.crash("unreachable");
        disable_slots(std::slice::from_ref(&*f.slot));

        f.restart();

        assert_eq!(f.enables(), 0);
    }

    #[test]
    fn a_restart_that_fails_shows_as_a_failed_start() {
        let mut f = fixture(
            RecordingGadget {
                fail_enable: true,
                ..RecordingGadget::default()
            },
            true,
        )
        .already_running();
        f.crash("unreachable");

        f.restart();

        assert!(!f.slot.is_active());
        assert_eq!(f.status.enable_failures().len(), 1);
        assert_eq!(f.store.get("enabled.recorder"), Some(json!(true)));
        assert_eq!(f.take_shortcut_signals(), 1, "its shortcuts are dropped");
    }

    #[test]
    fn a_crash_while_the_gadget_still_starts_is_followed_by_a_restart() {
        let (gadget, gate) = RecordingGadget::default().with_enable_gate();
        let mut f = fixture(gadget, true);
        let start = f.start_on_thread();
        gate.wait_until_started();
        f.crash("unreachable");
        gate.release();
        start.join().expect("the start ends");

        f.restart();

        assert_eq!(f.enables(), 2);
        assert!(f.slot.running.load(Ordering::SeqCst));
    }

    // ---------------------------------------------------
    // A crashed gadget is turned off after its restarts
    // ---------------------------------------------------

    #[test]
    fn a_fourth_crash_within_the_hour_turns_the_gadget_off_and_stores_the_switch() {
        let mut f = fixture(RecordingGadget::default(), true);

        f.use_up_restarts();

        f.crash("call the gadget's search(): wasm trap: unreachable");

        assert!(!f.slot.is_active());
        assert_eq!(f.store.get("enabled.recorder"), Some(json!(false)));
        assert_eq!(f.store.save_count(), 1, "the switch is saved at once");
        assert_eq!(f.store.notified(), ["enabled.recorder"]);
        assert_eq!(
            f.status.crashes().get("recorder").map(String::as_str),
            Some("call the gadget's search(): wasm trap: unreachable")
        );
        assert_eq!(f.take_shortcut_signals(), 1, "its shortcuts are dropped");
    }

    #[test]
    fn the_hook_answers_whether_it_turned_the_gadget_off() {
        let f = fixture(RecordingGadget::default(), true);

        for _ in 0..3 {
            assert!(!f.crash_answer("unreachable"), "it is started again");
        }
        assert!(
            f.crash_answer("unreachable"),
            "the fourth crash turns it off"
        );
        assert!(!f.crash_answer("unreachable"), "it is already off");
        let mut quitting = fixture(RecordingGadget::default(), true);
        quitting.use_up_restarts();
        disable_slots(std::slice::from_ref(&*quitting.slot));
        assert!(
            !quitting.crash_answer("unreachable"),
            "quit leaves the switch"
        );
    }

    #[test]
    fn the_echo_of_the_crash_write_keeps_the_note_and_calls_no_disable() {
        let mut f = fixture(RecordingGadget::default(), true);
        f.use_up_restarts();
        f.crash("unreachable");

        f.slot.submit(SlotChange::Enabled, json!(false));

        assert_eq!(f.disables(), 0, "the crashed instance is already gone");
        assert_eq!(f.status.crashes().len(), 1);
    }

    #[test]
    fn a_crash_of_a_gadget_the_user_turned_off_records_nothing() {
        let mut f = fixture(RecordingGadget::default(), false);

        f.crash("unreachable");

        assert!(f.restarts.try_recv().is_err(), "no restart is asked for");
        assert!(f.status.crashes().is_empty());
        assert_eq!(f.store.get("enabled.recorder"), Some(json!(true)));
        assert_eq!(f.store.save_count(), 0);
    }

    #[test]
    fn switching_a_crashed_gadget_on_clears_the_note_and_starts_it_again() {
        let mut f = fixture(RecordingGadget::default(), true);
        f.use_up_restarts();
        f.crash("unreachable");

        f.slot.submit(SlotChange::Enabled, json!(true));

        assert!(f.slot.is_active());
        assert_eq!(f.enables(), 1);
        assert!(f.status.crashes().is_empty());
    }

    #[test]
    fn a_failed_save_at_a_crash_is_written_to_the_console() {
        let collector = Collector::new(true);
        let mut f = fixture_with(
            RecordingGadget::default(),
            true,
            collector.log(),
            MemorySettings::with_keys(&["enabled.recorder"]).failing_save(),
        );

        f.use_up_restarts();
        f.crash("unreachable");

        let warning = collector
            .records()
            .into_iter()
            .find(|record| record.target == "gadget.crash")
            .expect("the failed save is written to the console");
        assert_eq!(warning.level, torchsnap_base::console::Level::Warn);
        assert!(warning.message.contains("disk full"), "{}", warning.message);
        assert_eq!(warning.gadget.as_deref(), Some("recorder"));
    }

    #[test]
    fn the_warning_of_a_failed_save_carries_the_operation_of_the_crashed_call() {
        let collector = Collector::new(true);
        let mut f = fixture_with(
            RecordingGadget::default(),
            true,
            collector.log(),
            MemorySettings::with_keys(&["enabled.recorder"]).failing_save(),
        );

        f.use_up_restarts();
        f.crash_in_op("unreachable", 41);

        let warning = collector
            .records()
            .into_iter()
            .find(|record| record.target == "gadget.crash")
            .expect("the failed save is written to the console");
        assert_eq!(warning.op, Some(41));
    }

    #[test]
    fn the_warning_of_a_failed_save_has_no_operation_when_the_call_had_none() {
        let collector = Collector::new(true);
        let mut f = fixture_with(
            RecordingGadget::default(),
            true,
            collector.log(),
            MemorySettings::with_keys(&["enabled.recorder"]).failing_save(),
        );

        f.use_up_restarts();
        f.crash("unreachable");

        let warning = collector
            .records()
            .into_iter()
            .find(|record| record.target == "gadget.crash")
            .expect("the failed save is written to the console");
        assert_eq!(warning.op, None);
    }

    #[test]
    fn a_failed_save_still_turns_the_gadget_off() {
        let mut f = fixture_on_store(
            RecordingGadget::default(),
            true,
            MemorySettings::with_keys(&["enabled.recorder"]).failing_save(),
        );

        f.use_up_restarts();
        f.crash("unreachable");

        assert!(!f.slot.is_active());
        assert_eq!(f.store.get("enabled.recorder"), Some(json!(false)));
        assert_eq!(f.status.crashes().len(), 1);
        assert_eq!(f.store.save_count(), 1, "the save was tried once");
        assert!(
            f.store
                .entries()
                .contains(&("enabled.recorder".to_string(), json!(false))),
            "the next save writes the switch the failed one held in memory"
        );
    }
}

/// The rows of `hits`, as values a test can compare.
pub(super) fn rows_of(hits: &Hits) -> Vec<SourcedEntry> {
    (0..hits.len())
        .map(|at| {
            let row = hits.row(at);
            SourcedEntry::new(
                row.source.clone(),
                ScoredEntry {
                    id: row.id.clone(),
                    subtitle: row.subtitle.map(str::to_owned),
                    icon: row.icon.cloned(),
                    score: row.score,
                    title_positions: Utf16Positions(hits.title_marks(at).into_owned()),
                    subtitle_positions: Utf16Positions(hits.subtitle_marks(at).to_vec()),
                    actions: row.actions.clone(),
                    title: row.title.into_owned(),
                },
            )
        })
        .collect()
}

/// The catalog rows `gadgets` have for `query`.
fn catalog_rows(
    console: &Log,
    gadgets: &[Arc<dyn Gadget>],
    frecency: &FrecencyStore,
    query: &str,
) -> Vec<SourcedEntry> {
    rows_of(&GadgetHost::search_catalogs_static(
        console, gadgets, frecency, query,
    ))
}
