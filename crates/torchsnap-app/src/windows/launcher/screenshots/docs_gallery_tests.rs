// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gallery shows only trees a gadget may send: a tree the host's check
//! refuses fails the scene instead of becoming a picture.

use super::*;
use crate::ports::launcher::ResultSource;
use crate::test_support::hits;
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;

/// A scene whose view is `tree`, opened by the prefix `bad `.
fn scene_of(tree: fn() -> Tree) -> GalleryScene {
    GalleryScene::new("refused", "bad ", "bad ", tree)
}

/// A `div` that holds nothing, under `key`.
fn keyed(key: &str) -> Tree {
    Tree::from(DivProps {
        key: Some(key.to_owned()),
        ..DivProps::default()
    })
}

/// A column with `children`, the root a view's tree must have.
fn view_of(children: Vec<Tree>) -> Tree {
    stacked(0.0, children)
}

fn duplicate_keys() -> Tree {
    view_of(vec![keyed("same"), keyed("same")])
}

fn overlong_key() -> Tree {
    view_of(vec![keyed(&"k".repeat(5_000))])
}

#[test]
#[ignore = "renders a picture; `just docs-gallery` runs it"]
#[should_panic(expected = "used by an earlier sibling")]
fn docs_gallery_refuses_two_siblings_under_one_key() {
    picture(WindowAppearance::Light, &scene_of(duplicate_keys));
}

#[test]
#[ignore = "renders a picture; `just docs-gallery` runs it"]
#[should_panic(expected = "a key is 1 to")]
fn docs_gallery_refuses_a_key_over_the_limit() {
    picture(WindowAppearance::Light, &scene_of(overlong_key));
}

#[test]
fn a_tree_a_gadget_may_send_passes_the_check() {
    let tree = view_of(vec![keyed("first"), keyed("second")]);
    assert!(checked_with_markdown(&tree).is_ok());
}

#[test]
fn the_check_names_the_duplicate_key_in_its_refusal() {
    let Err(refusal) = checked_with_markdown(&duplicate_keys()) else {
        panic!("two siblings under one key are refused");
    };
    assert!(
        refusal.contains("the key \"same\" is used by an earlier sibling"),
        "{refusal}"
    );
}

#[test]
fn the_check_names_the_key_limit_in_its_refusal() {
    let Err(refusal) = checked_with_markdown(&overlong_key()) else {
        panic!("a key over the limit is refused");
    };
    assert!(refusal.contains("a key is 1 to"), "{refusal}");
}

// =========================================================
// The figure
// =========================================================

/// The alpha channel of `image`, row by row.
fn alpha_of(image: &RgbaImage) -> Vec<u8> {
    image.pixels().map(|pixel| pixel[3]).collect()
}

#[test]
fn the_default_figure_is_the_plain_snappy_in_the_centre() {
    let figure = Figure::load(FigureSpec::DEFAULT);

    assert_eq!(figure.prepared.variant, ORIGINAL);
    assert_eq!(figure.prepared.mode, MascotMode::Center);
    assert_eq!(figure.prepared.file_size, 384);
    assert_eq!(figure.placement.anchor_from_right, None);
}

#[test]
fn a_figure_takes_the_variant_it_is_given_with_its_facts() {
    let figure = Figure::load(FigureSpec::new("dino-kigurumi", MascotMode::Center));

    assert_eq!(figure.prepared.variant, "dino-kigurumi");
    let info = figure
        .prepared
        .info
        .as_ref()
        .expect("the export knows the variant");
    assert_eq!(info.character, "dino-kigurumi");
}

#[test]
fn a_sidekick_figure_is_half_size_and_stands_at_the_right_edge() {
    let figure = Figure::load(FigureSpec::new(ORIGINAL, MascotMode::Sidekick));

    assert_eq!(figure.prepared.mode, MascotMode::Sidekick);
    assert_eq!(figure.placement.size, 96.0);
    assert_eq!(figure.prepared.file_size, 192);
    assert!(figure.placement.left > CARD_WIDTH / 2.0);
    assert!(figure.placement.anchor_from_right.is_some());
}

#[test]
fn the_pixels_of_a_figure_lie_where_the_launcher_draws_its_image() {
    for mode in [MascotMode::Center, MascotMode::Sidekick] {
        let figure = Figure::load(FigureSpec::new(ORIGINAL, mode));
        let drawn = torchsnap_ui::image::rgba_from_render_image(&figure.prepared.image)
            .expect("the decoded image has a frame");

        assert_eq!(
            alpha_of(&figure.pixels),
            alpha_of(&drawn),
            "{mode:?}: the pixels differ from the drawn image"
        );
    }
}

#[test]
fn the_figure_the_sidekick_mirrors_is_not_symmetric() {
    // The mirror test above proves nothing for a figure that looks the
    // same flipped.
    let figure = Figure::load(FigureSpec::new(ORIGINAL, MascotMode::Sidekick));
    let flipped = image::imageops::flip_horizontal(&figure.pixels);

    assert_ne!(alpha_of(&figure.pixels), alpha_of(&flipped));
}

// =========================================================
// The rows scenes
// =========================================================

/// The messages a search of `backend` sends.
fn search_messages(backend: &rows::RowsBackend) -> Vec<SearchMessage> {
    let messages = Arc::new(std::sync::Mutex::new(Vec::new()));
    let in_sink = Arc::clone(&messages);
    let _handle = backend.search(
        "any".into(),
        Box::new(move |message| {
            in_sink
                .lock()
                .expect("the sink holds the lock alone")
                .push(message)
        }),
    );
    std::mem::take(&mut *messages.lock().expect("the search is done"))
}

fn row_of(title: &str) -> SourcedEntry {
    SourcedEntry {
        source: gid("fixture"),
        id: title.into(),
        title: title.into(),
        subtitle: None,
        icon: Some(crate::test_support::mock_launcher::app_icon(
            std::path::Path::new(&format!("{title}.png")),
        )),
        score: 1,
        title_positions: Vec::new(),
        subtitle_positions: Vec::new(),
        actions: Vec::new(),
    }
}

// =========================================================
// The made-up system of the gadgets' pictures
// =========================================================

use super::system_fixture::{
    FixtureApp, FixturePane, IconLog, LoggedIcons, SystemFixture, SystemSource,
};
use torchsnap_platform::{Icons, OpenLimit, PlatformError, SettingsPane, SystemSettings};

static ONE_APP_ONE_PANE: SystemFixture = SystemFixture {
    apps: &[FixtureApp {
        name: "Ghostty",
        path: "/Applications/Ghostty.app",
    }],
    panes: &[FixturePane {
        id: "com.apple.Sound-Settings.extension",
        name: "Sound",
    }],
};

/// A source whose system holds a pane under a bundle of its own and
/// whose apps are installed where `installed` says.
fn source_installing(installed: fn(&std::path::Path) -> bool) -> SystemSource {
    let standing_in = SystemSource::stand_in(&ONE_APP_ONE_PANE, Vec::new());
    SystemSource {
        installed,
        panes: Arc::new(SystemPanes(vec![SettingsPane {
            id: "com.apple.Sound-Settings.extension".into(),
            // The language of the Mac that renders the picture.
            name: "Ton".into(),
            keywords: Vec::new(),
            icon_source: "/System/Library/ExtensionKit/Extensions/Sound.appex".into(),
        }])),
        ..standing_in
    }
}

struct SystemPanes(Vec<SettingsPane>);

impl SystemSettings for SystemPanes {
    fn panes(&self) -> torchsnap_platform::PlatformResult<Vec<SettingsPane>> {
        Ok(self.0.clone())
    }

    fn open(
        &self,
        _pane: &SettingsPane,
        _limit: &OpenLimit,
    ) -> torchsnap_platform::PlatformResult<()> {
        Ok(())
    }
}

#[test]
fn an_installed_app_is_listed_where_the_scene_puts_it() {
    let source = source_installing(|_| true);

    let (apps, _) = source
        .resolve(&ONE_APP_ONE_PANE)
        .expect("the app is installed");

    let [app] = apps.as_slice() else {
        panic!("one app was listed: {apps:?}");
    };
    assert_eq!(app.name, "Ghostty");
    assert_eq!(app.path, std::path::Path::new("/Applications/Ghostty.app"));
}

#[test]
fn an_app_that_is_not_installed_fails_the_scene_naming_it() {
    let source = source_installing(|_| false);

    let refusal = source
        .resolve(&ONE_APP_ONE_PANE)
        .expect_err("a picture with a generic icon would look right and be wrong");

    assert!(refusal.contains("Ghostty"), "{refusal}");
    assert!(refusal.contains("/Applications/Ghostty.app"), "{refusal}");
}

#[test]
fn a_pane_keeps_the_scenes_name_and_takes_the_systems_icon_source() {
    let source = source_installing(|_| true);

    let (_, panes) = source.resolve(&ONE_APP_ONE_PANE).expect("the pane exists");

    let [pane] = panes.as_slice() else {
        panic!("one pane was listed: {panes:?}");
    };
    assert_eq!(pane.name, "Sound", "the system's language must not show");
    assert_eq!(
        pane.icon_source,
        std::path::Path::new("/System/Library/ExtensionKit/Extensions/Sound.appex")
    );
}

#[test]
fn a_pane_the_system_lacks_fails_the_scene_naming_it_and_the_panes_it_has() {
    static WANTS_OTHER: SystemFixture = SystemFixture {
        apps: &[],
        panes: &[FixturePane {
            id: "com.apple.Missing-Settings.extension",
            name: "Missing",
        }],
    };
    let source = source_installing(|_| true);

    let refusal = source
        .resolve(&WANTS_OTHER)
        .expect_err("the pane does not exist");

    assert!(refusal.contains("Missing"), "{refusal}");
    assert!(
        refusal.contains("com.apple.Missing-Settings.extension"),
        "{refusal}"
    );
    assert!(
        refusal.contains("com.apple.Sound-Settings.extension"),
        "the refusal lists the ids the system has: {refusal}"
    );
}

#[test]
fn a_fixture_without_panes_asks_the_system_for_none() {
    static NO_PANES: SystemFixture = SystemFixture {
        apps: &[],
        panes: &[],
    };
    struct Refusing;
    impl SystemSettings for Refusing {
        fn panes(&self) -> torchsnap_platform::PlatformResult<Vec<SettingsPane>> {
            Err(PlatformError::failed("SystemSettings::panes", "asked"))
        }

        fn open(
            &self,
            _pane: &SettingsPane,
            _limit: &OpenLimit,
        ) -> torchsnap_platform::PlatformResult<()> {
            Err(PlatformError::failed("SystemSettings::open", "asked"))
        }
    }
    let source = SystemSource {
        panes: Arc::new(Refusing),
        ..source_installing(|_| true)
    };

    assert!(source.resolve(&NO_PANES).is_ok());
}

#[test]
fn the_icon_log_keeps_the_first_failure() {
    struct DrawsOnlyFirst;
    impl Icons for DrawsOnlyFirst {
        fn file_icon(
            &self,
            path: &std::path::Path,
            _size: u32,
        ) -> torchsnap_platform::PlatformResult<torchsnap_platform::IconImage> {
            if path.ends_with("first.app") {
                Ok(torchsnap_platform::IconImage::Png(vec![1]))
            } else {
                Err(PlatformError::failed("Icons::file_icon", "no icon"))
            }
        }
    }
    let (icons, log): (LoggedIcons, Arc<IconLog>) = LoggedIcons::new(Arc::new(DrawsOnlyFirst));

    assert!(icons.file_icon("/first.app".as_ref(), 8).is_ok());
    assert_eq!(log.failure(), None);
    assert!(icons.file_icon("/second.app".as_ref(), 8).is_err());
    assert!(icons.file_icon("/third.app".as_ref(), 8).is_err());

    let failure = log.failure().expect("the second request failed");
    assert!(failure.contains("/second.app"), "{failure}");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn only_macos_offers_the_systems_icons() {
    let refusal = super::system_fixture::system()
        .err()
        .expect("no other system draws these icons");

    assert!(refusal.contains("macOS"), "{refusal}");
}

// =========================================================
// The rows the gadgets answer with
// =========================================================

/// The rows a backend's search sends, in the order it sends them.
fn rows_of(backend: &rows::RowsBackend) -> Vec<SourcedEntry> {
    search_messages(backend)
        .into_iter()
        .flat_map(|message| match message {
            SearchMessage::Results { entries, .. } | SearchMessage::Refreshed { entries, .. } => {
                hits::rows(&entries)
            }
            _ => Vec::new(),
        })
        .collect()
}

/// The rows of a backend's search in the order the launcher lists them.
fn listed(backend: &rows::RowsBackend) -> Vec<SourcedEntry> {
    let mut set = crate::windows::launcher::results::ResultSet::default();
    for message in search_messages(backend) {
        match message {
            SearchMessage::Results { source, entries } => {
                set.apply_batch(source, entries, |_, _| true)
            }
            SearchMessage::Refreshed { source, entries } => {
                set.apply_batch(source, entries, |_, _| true)
            }
            _ => {}
        }
    }
    set.rows().collect()
}

#[test]
fn the_search_scene_finds_the_app_by_the_gadgets_own_ranking() {
    use crate::test_support::wasm_gadgets::{Edge, build_for_test};

    if build_for_test("app-torchsnap-launcher", Edge::Host).is_none() {
        return;
    }
    let backend = rows::stand_in_backend(&rows::SEARCH);

    let found = rows_of(&backend);

    let first = found.first().expect("the query finds Ghostty");
    assert_eq!(first.title, "Ghostty");
    assert_eq!(first.subtitle.as_deref(), Some("/Applications/Ghostty.app"));
    assert_eq!(first.source, gid("app-torchsnap-launcher"));
    assert_eq!(
        first.title_positions,
        [0, 1, 2, 3, 4],
        "the highlight is the gadget's match of \"ghost\""
    );
    assert_eq!(found.len(), 1, "Calendar and Notes do not match: {found:?}");
}

#[test]
fn the_apps_row_shows_the_icon_file_the_gadget_wrote() {
    use crate::test_support::wasm_gadgets::{Edge, build_for_test};

    if build_for_test("app-torchsnap-launcher", Edge::Host).is_none() {
        return;
    }
    let backend = rows::stand_in_backend(&rows::SEARCH);
    let found = rows_of(&backend);
    let icon = found[0].icon.clone().expect("the row has an icon");

    assert!(matches!(icon, EntryIcon::Cached(_)), "{icon:?}");
    let served = backend
        .icon_bytes(&icon)
        .expect("the file the gadget wrote is served");
    assert_eq!(served.format, crate::ports::launcher::IconFormat::Webp);
}

#[test]
fn the_system_settings_scene_finds_the_sound_pane() {
    use crate::test_support::wasm_gadgets::{Edge, build_for_test};

    if build_for_test("app-torchsnap-system-preferences", Edge::Host).is_none() {
        return;
    }
    let backend = rows::stand_in_backend(&rows::GADGET_SYSTEM_PREFERENCES);

    let found = rows_of(&backend);

    let [pane] = found.as_slice() else {
        panic!("one pane matches \"sound\": {found:?}");
    };
    assert_eq!(pane.title, "Sound");
    assert_eq!(pane.subtitle.as_deref(), Some("Settings"));
    assert!(matches!(pane.icon, Some(EntryIcon::Cached(_))), "{pane:?}");
}

#[test]
fn the_commands_scene_finds_quit_without_a_system() {
    use crate::test_support::wasm_gadgets::{Edge, build_for_test};

    if build_for_test("app-torchsnap-builtin-commands", Edge::Host).is_none() {
        return;
    }
    let prepared = rows::prepare(
        &rows::GADGET_BUILTIN_COMMANDS,
        Err("no system icons".to_owned()),
    );
    let rows::Prepared::Ready(backend) = prepared else {
        panic!("the scene needs nothing of the system");
    };

    let found = rows_of(&backend);

    let first = found.first().expect("the query finds Quit");
    assert_eq!(first.title, "Quit Torchsnap");
    assert_eq!(first.subtitle.as_deref(), Some("Exit the application"));
    assert_eq!(first.title_positions, [0, 1, 2, 3]);
}

#[test]
fn a_scene_that_needs_the_systems_icons_is_skipped_where_there_are_none() {
    for scene in [
        &rows::SEARCH,
        &rows::GADGET_APP_LAUNCHER,
        &rows::GADGET_SYSTEM_PREFERENCES,
        &rows::GADGET_SYSTEM_COMMANDS,
    ] {
        let prepared = rows::prepare(scene, Err("no icons here".to_owned()));

        let rows::Prepared::Skipped(reason) = prepared else {
            panic!("{} must not be drawn without the system", scene.name);
        };
        assert!(reason.contains("no icons here"), "{}: {reason}", scene.name);
    }
}

#[test]
fn a_scene_whose_app_is_missing_fails_instead_of_drawing_a_wrong_icon() {
    use crate::test_support::wasm_gadgets::{Edge, build_for_test};

    if build_for_test("app-torchsnap-launcher", Edge::Host).is_none() {
        return;
    }
    let source = SystemSource {
        installed: |_| false,
        ..SystemSource::stand_in(&ONE_APP_ONE_PANE, Vec::new())
    };

    let prepared = rows::prepare(&rows::SEARCH, Ok(source));

    let rows::Prepared::Failed(why) = prepared else {
        panic!("the scene lists an app the system lacks");
    };
    assert!(why.contains("not installed"), "{why}");
    assert!(why.contains("Ghostty"), "{why}");
}

#[test]
fn a_scene_whose_icon_cannot_be_drawn_fails_naming_the_app() {
    use crate::test_support::wasm_gadgets::{Edge, build_for_test};

    if build_for_test("app-torchsnap-launcher", Edge::Host).is_none() {
        return;
    }
    struct DrawsNothing;
    impl Icons for DrawsNothing {
        fn file_icon(
            &self,
            _path: &std::path::Path,
            _size: u32,
        ) -> torchsnap_platform::PlatformResult<torchsnap_platform::IconImage> {
            Err(PlatformError::failed("Icons::file_icon", "no icon"))
        }
    }
    let source = SystemSource {
        icons: Arc::new(DrawsNothing),
        ..SystemSource::stand_in(&ONE_APP_ONE_PANE, Vec::new())
    };

    let prepared = rows::prepare(&rows::SEARCH, Ok(source));

    let rows::Prepared::Failed(why) = prepared else {
        panic!("a row without its icon would be a wrong picture");
    };
    assert!(why.contains("Ghostty.app"), "{why}");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn the_search_scene_is_skipped_on_this_system() {
    let prepared = rows::prepare(&rows::SEARCH, super::system_fixture::system());

    assert!(matches!(prepared, rows::Prepared::Skipped(_)));
}

fn row_with(source: &str, icon: EntryIcon) -> SourcedEntry {
    SourcedEntry {
        source: gid(source),
        icon: Some(icon),
        ..row_of("Row")
    }
}

fn found(rows: Vec<SourcedEntry>) -> Vec<SearchMessage> {
    vec![
        SearchMessage::Results {
            source: ResultSource::Gadget { id: gid("any") },
            entries: hits::answered(rows),
        },
        SearchMessage::Done,
    ]
}

#[test]
fn an_answer_without_a_row_is_not_settled() {
    assert!(!super::launcher_rows::is_settled(&found(Vec::new())));
}

#[test]
fn an_answer_with_a_row_is_settled() {
    let answer = found(vec![row_with(
        "app-torchsnap-builtin-commands",
        EntryIcon::Hero("x-circle".into()),
    )]);

    assert!(super::launcher_rows::is_settled(&answer));
}

/// The two "is done" functions of the gadgets whose rows carry icon files,
/// each with the gadget it asks for.
type IsDone = fn(&[SourcedEntry]) -> bool;
const DRAWN_ROWS: [(IsDone, &str); 2] = [
    (super::gadget_rows::apps_are_done, "app-torchsnap-launcher"),
    (
        super::gadget_rows::system_preferences_is_done,
        "app-torchsnap-system-preferences",
    ),
];

#[test]
fn apps_and_panes_are_not_done_without_a_row_of_their_gadget() {
    let other = row_with(
        "app-torchsnap-builtin-commands",
        EntryIcon::Hero("x-circle".into()),
    );
    for (is_done, _) in DRAWN_ROWS {
        assert!(!is_done(std::slice::from_ref(&other)));
    }
}

#[test]
fn apps_and_panes_are_done_only_with_the_clipboard_row() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let drawn = |source| row_with(source, crate::test_support::icons::cached_icon(dir.path()));
    let mut rows = vec![
        drawn("app-torchsnap-launcher"),
        drawn("app-torchsnap-system-preferences"),
    ];

    assert!(!super::gadget_rows::apps_and_panes_are_done(&rows));

    rows.push(row_with(
        "app-torchsnap-clipboard-manager",
        EntryIcon::Hero("clipboard-document-list".into()),
    ));
    assert!(super::gadget_rows::apps_and_panes_are_done(&rows));
}

#[test]
fn apps_and_panes_are_done_once_no_row_of_their_gadget_shows_a_glyph() {
    let dir = tempfile::tempdir().expect("a temp dir");
    for (is_done, source) in DRAWN_ROWS {
        let drawn = row_with(source, crate::test_support::icons::cached_icon(dir.path()));
        let glyph = row_with(source, EntryIcon::Hero("rocket-launch".into()));

        assert!(is_done(std::slice::from_ref(&drawn)));
        assert!(!is_done(&[drawn, glyph]));
    }
}

#[test]
#[ignore = "renders pictures with stand-in icons; `just docs-gallery` runs it"]
fn docs_gallery_stand_in_system_rows() {
    for scene in [
        &rows::SEARCH,
        &rows::GADGET_APP_LAUNCHER,
        &rows::GADGET_SYSTEM_PREFERENCES,
    ] {
        rows::write_stand_in(scene);
    }
}

// =========================================================
// The rows of the gadgets built as WASM
// =========================================================

fn without_a_build() -> Result<crate::test_support::gadget_launcher::Setup, String> {
    Err(
        "bangs has no build: target/bundled-gadgets/app-torchsnap-bangs.torchsnap does not exist"
            .into(),
    )
}

#[test]
fn a_wasm_scene_whose_gadget_has_no_build_fails_naming_it() {
    let scene = rows::RowsScene::gadgets("any", "query", without_a_build, |_| true, None);

    let rows::Prepared::Failed(why) = rows::prepare(
        &scene,
        Ok(SystemSource::stand_in(&SystemFixture::EMPTY, Vec::new())),
    ) else {
        panic!("a gadget without a build is no picture");
    };

    assert!(why.starts_with("bangs has no build"), "{why}");
}

#[test]
fn a_wasm_scene_of_a_gadget_that_needs_a_mac_is_skipped_where_there_is_none() {
    let prepared = rows::prepare(&rows::GADGET_AWAKE, Err("this system is not macOS".into()));

    let rows::Prepared::Skipped(reason) = prepared else {
        panic!("awake cannot be drawn without a Mac");
    };
    assert!(reason.contains("Amphetamine"), "{reason}");
    assert!(reason.contains("not macOS"), "{reason}");
}

fn row_of_gadget(source: &str, title: &str, subtitle: Option<&str>) -> SourcedEntry {
    SourcedEntry {
        source: gid(source),
        subtitle: subtitle.map(str::to_owned),
        ..row_of(title)
    }
}

#[test]
fn the_rows_of_an_answer_come_from_every_source_and_every_kind_of_batch() {
    let answer = vec![
        SearchMessage::Results {
            source: ResultSource::Gadget { id: gid("a") },
            entries: hits::answered(vec![row_of("first")]),
        },
        SearchMessage::Refreshed {
            source: ResultSource::Gadget { id: gid("b") },
            entries: hits::answered(vec![row_of("second")]),
        },
        SearchMessage::Inline(None),
        SearchMessage::Done,
    ];

    let titles: Vec<String> = super::launcher_rows::rows_of(&answer)
        .into_iter()
        .map(|row| row.title)
        .collect();

    assert_eq!(titles, ["first", "second"]);
}

#[test]
fn awake_is_done_with_the_row_that_starts_the_session_it_was_asked_for() {
    let done = row_of_gadget(
        "app-torchsnap-awake",
        "Keep Mac awake for 4 hours",
        Some("Starts a new session"),
    );
    let hint = row_of_gadget(
        "app-torchsnap-awake",
        "Keep Mac awake",
        Some("No active session"),
    );
    let other = row_of_gadget("app-torchsnap-bangs", "Keep Mac awake for 4 hours", None);

    assert!(super::gadget_rows::awake_is_done(std::slice::from_ref(
        &done
    )));
    assert!(!super::gadget_rows::awake_is_done(std::slice::from_ref(
        &hint
    )));
    assert!(!super::gadget_rows::awake_is_done(std::slice::from_ref(
        &other
    )));
    assert!(!super::gadget_rows::awake_is_done(&[]));
}

#[test]
fn open_url_is_done_once_the_row_carries_the_title_of_the_page() {
    let titled = row_of_gadget(
        "app-torchsnap-open-url",
        super::gadget_rows::TORCHSNAP_TITLE,
        Some("Open https://torchsnap.app"),
    );
    let fallback = row_of_gadget(
        "app-torchsnap-open-url",
        "torchsnap.app",
        Some("Open https://torchsnap.app"),
    );

    assert!(super::gadget_rows::open_url_is_done(std::slice::from_ref(
        &titled
    )));
    assert!(!super::gadget_rows::open_url_is_done(std::slice::from_ref(
        &fallback
    )));
}

#[test]
fn zerotier_is_done_once_the_daemon_listed_the_network_as_connected() {
    let connected = row_of_gadget(
        "app-torchsnap-zerotier",
        "harbor-lab",
        Some("Connected \u{b7} 10.147.17.42/24"),
    );
    let remembered = row_of_gadget(
        "app-torchsnap-zerotier",
        "harbor-lab",
        Some("Stored \u{b7} 3f9a5c1e7b2d4086"),
    );

    assert!(super::gadget_rows::zerotier_is_done(std::slice::from_ref(
        &connected
    )));
    assert!(!super::gadget_rows::zerotier_is_done(std::slice::from_ref(
        &remembered
    )));
}

#[test]
fn bangs_is_done_with_a_row_of_the_bangs_gadget() {
    let bang = row_of_gadget("app-torchsnap-bangs", "Open 'torchsnap' in GitHub", None);
    let command = row_of_gadget("app-torchsnap-builtin-commands", "Quit Torchsnap", None);

    assert!(super::gadget_rows::bangs_is_done(&[
        command.clone(),
        bang.clone()
    ]));
    assert!(!super::gadget_rows::bangs_is_done(std::slice::from_ref(
        &command
    )));
}

// =========================================================
// The views of the gadgets
// =========================================================

/// Whether the characters of `typed` stand in `text` in the same order,
/// which is what the calculator's history matches a typed expression by.
fn contains_in_order(text: &str, typed: &str) -> bool {
    let mut rest = text.chars();
    typed
        .chars()
        .all(|wanted| rest.any(|found| found == wanted))
}

#[test]
fn every_earlier_calculation_of_the_calculator_picture_matches_the_typed_expression() {
    let typed = views::GADGET_CALCULATOR.query.trim_start_matches('=');

    for (expression, _) in views::CALCULATOR_HISTORY {
        assert!(
            contains_in_order(expression, typed),
            "{expression} does not match {typed}"
        );
    }
}

#[test]
fn the_pictures_ages_list_as_minutes_so_the_hour_of_the_day_cannot_change_them() {
    let clipboard = views::clipboard_history();
    let ages = views::CALCULATOR_HISTORY
        .iter()
        .map(|(_, minutes)| *minutes)
        .chain(clipboard.iter().map(|entry| entry.minutes_ago));

    for minutes in ages {
        assert!((1..=30).contains(&minutes), "{minutes} minutes");
    }
}

#[test]
fn the_calculator_history_is_made_by_the_gadget_and_dated_back() {
    let Some(_) = crate::test_support::wasm_gadgets::build_for_test(
        "app-torchsnap-calculator",
        crate::test_support::wasm_gadgets::Edge::Host,
    ) else {
        return;
    };
    let gadgets = views::start(&views::GADGET_CALCULATOR).expect("the scene's gadgets start");
    let calculator = crate::test_support::wasm_gadgets::WasmGadget::bundled(
        "app-torchsnap-calculator",
        crate::test_support::wasm_gadgets::Edge::Host,
    )
    .expect("the build exists");
    let database = calculator
        .database(gadgets.workspace())
        .expect("the gadget's database opens");

    let records: Vec<(String, String, String)> = database
        .query_map(
            "SELECT expression, result, computed_at FROM calc_history ORDER BY computed_at DESC",
            &[],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("the history reads");

    let made: Vec<(&str, &str)> = records
        .iter()
        .map(|(expression, result, _)| (expression.as_str(), result.as_str()))
        .collect();
    assert_eq!(
        made,
        [
            ("42+23*2", "88"),
            ("42+23+8", "73"),
            ("420+23", "443"),
            ("(42+23)/5", "13"),
            ("142+23", "165")
        ],
        "the gadget calculated each result itself"
    );
    for ((expression, minutes_ago), (_, _, computed_at)) in
        views::CALCULATOR_HISTORY.iter().zip(&records)
    {
        let at: jiff::Timestamp = computed_at.parse().expect("the gadget stores RFC 3339");
        let age = jiff::Timestamp::now().as_second() - at.as_second();
        let wanted = i64::from(*minutes_ago) * 60;
        assert!(
            (wanted..wanted + 120).contains(&age),
            "{expression} is {age} s old, not {wanted} s"
        );
    }
}

/// `start` returns once the view that `cal ` opens has drawn a tree that
/// stays the same.
#[test]
fn the_calendar_scene_opens_the_gadgets_month_behind_its_prefix() {
    let Some(_) = crate::test_support::wasm_gadgets::build_for_test(
        "app-torchsnap-calendar",
        crate::test_support::wasm_gadgets::Edge::Host,
    ) else {
        return;
    };

    let started = views::start(&views::GADGET_CALENDAR);

    assert!(started.is_ok(), "{:?}", started.err());
}

// =========================================================
// The Dictionary's picture
// =========================================================

#[test]
fn the_dictionary_scene_is_a_view_the_host_accepts() {
    let tree = (GADGET_DICTIONARY.tree)();

    let checked = checked_with_markdown(&tree);

    assert!(checked.is_ok(), "{:?}", checked.err());
}

#[test]
fn the_showcase_dictionary_scene_is_a_view_the_host_accepts() {
    let tree = (SHOWCASE_DICTIONARY.tree)();

    let checked = checked_with_markdown(&tree);

    assert!(checked.is_ok(), "{:?}", checked.err());
}

// =========================================================
// The website's pictures
// =========================================================

/// The figure of a website scene.
fn web_figure(scene: &web::WebScene) -> FigureSpec {
    match &scene.shot {
        web::WebShot::Rows(rows_scene) => rows_scene.figure,
        web::WebShot::View(view_scene) => view_scene.figure,
    }
}

#[test]
fn each_website_picture_finds_its_snappy_in_the_mascot_export() {
    for scene in [
        &web::WEB_EMOJI_PICKER,
        &web::WEB_CALCULATOR,
        &web::WEB_BANGS,
    ] {
        let figure = Figure::load(web_figure(scene));
        assert_eq!(
            figure.prepared.file_size, 384,
            "{}: the full size figure",
            scene.name
        );
    }
}

#[test]
fn a_website_picture_is_as_wide_as_the_pictures_it_replaces() {
    let card = gpui::Bounds {
        origin: point(px(SHADOW_PADDING), px(CARD_TOP_OFFSET)),
        size: size(px(CARD_WIDTH), px(300.0)),
    };

    let frame = web::web_frame(web::card_pixels(card), 12);

    assert_eq!(frame.right - frame.left, 1568);
    assert_eq!(frame.top, 12, "the figure's head is the top edge");
    let card_bottom = ((CARD_TOP_OFFSET + 300.0) * SCALE as f32).round() as u32;
    assert_eq!(frame.bottom - card_bottom, 136);
}

#[test]
fn the_matte_gives_back_the_colour_and_coverage_of_a_half_covering_layer() {
    let colour = [200.0_f32, 100.0, 50.0];
    let coverage = 0.5;
    let blend = |backdrop: f32| {
        let channel = |value: f32| (value * coverage + backdrop * (1.0 - coverage)).round() as u8;
        image::Rgba([
            channel(colour[0]),
            channel(colour[1]),
            channel(colour[2]),
            255,
        ])
    };
    let over_black = RgbaImage::from_pixel(1, 1, blend(0.0));
    let over_white = RgbaImage::from_pixel(1, 1, blend(255.0));

    let layer = web::matte(&over_black, &over_white);

    let pixel = layer.get_pixel(0, 0);
    assert!((i32::from(pixel[3]) - 128).abs() <= 1, "{pixel:?}");
    for (channel, wanted) in colour.iter().enumerate() {
        assert!(
            (f32::from(pixel[channel]) - wanted).abs() <= 2.0,
            "{pixel:?}"
        );
    }
}

#[test]
fn the_matte_keeps_what_covers_both_backdrops_and_drops_what_covers_neither() {
    let surface = image::Rgba([240, 238, 235, 255]);
    let over_black = RgbaImage::from_fn(2, 1, |x, _| {
        if x == 0 {
            surface
        } else {
            image::Rgba([0, 0, 0, 255])
        }
    });
    let over_white = RgbaImage::from_fn(2, 1, |x, _| {
        if x == 0 {
            surface
        } else {
            image::Rgba([255, 255, 255, 255])
        }
    });

    let layer = web::matte(&over_black, &over_white);

    assert_eq!(*layer.get_pixel(0, 0), surface);
    assert_eq!(layer.get_pixel(1, 0)[3], 0);
}

#[test]
fn a_pixel_drawn_over_another_mixes_by_its_coverage() {
    let figure = image::Rgba([200, 100, 0, 255]);
    let shadow = image::Rgba([0, 0, 0, 40]);
    let nothing = image::Rgba([0, 0, 0, 0]);

    assert_eq!(web::over(figure, shadow), figure);
    assert_eq!(web::over(nothing, shadow), shadow);
    assert_eq!(web::over(nothing, nothing), nothing);
    let half = web::over(image::Rgba([200, 100, 0, 128]), nothing);
    assert_eq!(half, image::Rgba([200, 100, 0, 128]));
    let edge = web::over(
        image::Rgba([255, 255, 255, 128]),
        image::Rgba([0, 0, 0, 255]),
    );
    assert_eq!(edge, image::Rgba([128, 128, 128, 255]));
}

#[test]
fn the_calculator_is_done_with_its_inline_view() {
    let calculator = InlineView {
        owner: gid("app-torchsnap-calculator"),
        ..fixture_answer()
    };
    let answer = vec![
        SearchMessage::Inline(Some(Box::new(calculator))),
        SearchMessage::Done,
    ];
    let other = InlineView {
        owner: gid("app-torchsnap-dictionary"),
        ..fixture_answer()
    };

    assert!(super::gadget_rows::calculator_is_done(&answer));
    assert!(!super::gadget_rows::calculator_is_done(&[
        SearchMessage::Inline(Some(Box::new(other))).clone(),
        SearchMessage::Done.clone()
    ]));
    assert!(!super::gadget_rows::calculator_is_done(&[
        SearchMessage::Inline(None).clone(),
        SearchMessage::Done.clone()
    ]));
}

#[test]
fn an_answer_with_only_an_inline_view_is_settled() {
    let answer = vec![
        SearchMessage::Inline(Some(Box::new(fixture_answer()))),
        SearchMessage::Done,
    ];

    assert!(super::launcher_rows::is_settled(&answer));
}

#[test]
fn the_calculator_picture_shows_the_calculators_own_result() {
    let Some(_) = crate::test_support::wasm_gadgets::build_for_test(
        "app-torchsnap-calculator",
        crate::test_support::wasm_gadgets::Edge::Host,
    ) else {
        return;
    };
    let web::WebShot::Rows(scene) = &web::WEB_CALCULATOR.shot else {
        panic!("the calculator picture shows the launcher's rows");
    };

    let rows::Prepared::Ready(backend) = rows::prepare(scene, Err("no system".into())) else {
        panic!("the calculator picture needs nothing of the system");
    };
    let messages = search_messages(&backend);

    let inline = messages
        .iter()
        .find_map(|message| match message {
            SearchMessage::Inline(Some(inline)) => Some(inline),
            _ => None,
        })
        .expect("the calculator answers with its inline view");
    assert_eq!(inline.title, "4294967295");
    assert!(rows_of(&backend).is_empty(), "only the result shows");
}

#[test]
fn the_bangs_picture_opens_crates_io_above_the_settings_panes_of_the_earlier_picture() {
    let Some(_) = crate::test_support::wasm_gadgets::build_for_test(
        "app-torchsnap-bangs",
        crate::test_support::wasm_gadgets::Edge::NoNetwork,
    ) else {
        return;
    };
    let web::WebShot::Rows(scene) = &web::WEB_BANGS.shot else {
        panic!("the bangs picture shows the launcher's rows");
    };

    let found = listed(&rows::stand_in_backend(scene));

    // The bang database is DuckDuckGo's, downloaded at build time, and its
    // names change. The link below says which bang the row is.
    let titles: Vec<&str> = found.iter().map(|row| row.title.as_str()).collect();
    assert!(titles[0].starts_with("Open 'pantine' in "), "{titles:?}");
    assert_eq!(
        titles[1..],
        [
            "Printers & Scanners",
            "Apple Account",
            "Appearance",
            "AirDrop & Handoff",
            "AppleCare & Warranty",
        ]
    );
    assert_eq!(
        found[0].subtitle.as_deref(),
        Some("https://crates.io/search?q=pantine")
    );
    for pane in &found[1..] {
        assert_eq!(pane.subtitle.as_deref(), Some("Settings"));
    }
}

#[test]
#[ignore = "renders pictures with stand-in icons; `just docs-gallery` runs it"]
fn docs_gallery_stand_in_web_bangs() {
    web::write_stand_in(&web::WEB_BANGS);
}

#[test]
fn the_shadow_fades_out_towards_the_sides_and_the_bottom_but_not_the_top() {
    let size = web::FADE * 4;
    let mut picture = RgbaImage::from_pixel(size, size, image::Rgba([0, 0, 0, 200]));

    web::fade_edges(&mut picture);

    let alpha = |x: u32, y: u32| picture.get_pixel(x, y)[3];
    let middle = size / 2;
    assert!(alpha(0, middle) < 10, "left edge: {}", alpha(0, middle));
    assert!(alpha(size - 1, middle) < 10, "right edge");
    assert!(alpha(middle, size - 1) < 10, "bottom edge");
    assert_eq!(alpha(middle, 0), 200, "the top edge is the figure's head");
    assert_eq!(
        alpha(middle, middle),
        200,
        "inside the fade nothing changes"
    );
    assert!(alpha(web::FADE / 2, middle) < alpha(web::FADE - 1, middle));
}
