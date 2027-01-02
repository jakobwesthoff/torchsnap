// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::GadgetHost;
use crate::test_support::mock_gadget::{MockGadget, rows_of};
use std::sync::Arc;
use torchsnap_base::console::Log;
use torchsnap_gadget_manifest::ItemId;
use torchsnap_gadget_manifest::test_support::entry as address;
use torchsnap_gadget_services::host_api::commands::types::{CatalogEntry, SourcedEntry};
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, HostLinks};
use torchsnap_ui_kit::Actions;

// ---- the catalog of a WASM gadget -----------------------

/// app-torchsnap-hello-world's catalog entry, in the host's own types.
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
fn catalog_fixture() -> torchsnap_gadget_runtime::bridge::WasmGadgetBridge {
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
        HostLinks::unheard(
            &source.manifest().gadget.id,
            torchsnap_base::console::testing::quiet_console(),
        ),
        source,
        compile_cache,
        Arc::default(),
    )
    .expect("bridge");
    Gadget::enable(&bridge).expect("the fixture enables");
    bridge
}

#[test]
fn a_published_wasm_catalog_matches_like_the_same_mock_catalog() {
    let mut mock = MockGadget::new("catalog-gadget");
    mock.catalog_entries = vec![greeting_entry()];
    let mock: Arc<dyn Gadget> = Arc::new(mock);
    let wasm = catalog_fixture();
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
        assert_eq!(search(&wasm, query), search(&mock, query), "{query}");
    }

    // The values both give, pinned: a title match is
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
fn a_decomposed_title_lights_the_letters_the_query_matched() {
    // Every grapheme of this title starts with an ASCII char, so nucleo
    // reads it byte by byte. The combining acute after `e` is one UTF-16
    // unit, so "noir" sits at units 6 to 9 of what the row draws.
    let mut mock = MockGadget::new("apps");
    mock.catalog_entries = vec![CatalogEntry {
        title: "Cafe\u{301} noir".to_owned(),
        ..greeting_entry()
    }];
    let mock: Arc<dyn Gadget> = Arc::new(mock);
    let (frecency, _dir) = FrecencyStore::for_tests();

    let hits = catalog_rows(
        &torchsnap_base::console::testing::quiet_console(),
        &[mock],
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
    let mut mock = MockGadget::new("apps");
    mock.catalog_entries = entries;
    let mock: Arc<dyn Gadget> = Arc::new(mock);
    let (frecency, _dir) = FrecencyStore::for_tests();
    rows_of(&GadgetHost::search_catalogs_static(
        &torchsnap_base::console::testing::quiet_console(),
        &[mock],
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
