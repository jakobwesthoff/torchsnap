// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::Cursor;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use torchsnap_platform::fake::Fake;
use torchsnap_platform::{DiscoveredApp, IconImage, PlatformError, SettingsPane};

use super::*;

use LaunchableKind::{Application, SettingsPane as Pane};

fn png() -> IconImage {
    let image = image::RgbaImage::from_pixel(8, 8, image::Rgba([1, 2, 3, 255]));
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("encode a PNG");
    IconImage::Png(bytes.into_inner())
}

/// An application named `name` at `/apps/<name>`, its id the path.
fn app(name: &str) -> DiscoveredApp {
    DiscoveredApp {
        id: format!("/apps/{name}"),
        name: name.to_owned(),
        path: PathBuf::from(format!("/apps/{name}")),
        keywords: vec!["key".to_owned()],
    }
}

fn pane(id: &str) -> SettingsPane {
    SettingsPane {
        id: id.to_owned(),
        name: format!("Pane {id}"),
        keywords: Vec::new(),
        icon_source: PathBuf::from(format!("/panes/{id}")),
    }
}

/// The answer of a list, which the test thread waits for.
#[expect(
    clippy::disallowed_methods,
    reason = "a test thread may block until the list's thread answers"
)]
fn answer<T>(receiver: tokio::sync::oneshot::Receiver<T>) -> T {
    torchsnap_base::runtime::block_on(receiver).expect("an answer")
}

struct Harness {
    fake: Fake,
    launchables: Arc<PlatformLaunchables>,
    dir: tempfile::TempDir,
}

fn harness() -> Harness {
    harness_drawing_with(|fake| fake.platform().icons)
}

fn harness_drawing_with(icons: impl FnOnce(&Fake) -> Arc<dyn Icons>) -> Harness {
    let fake = Fake::new();
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut platform = fake.platform();
    platform.icons = icons(&fake);
    let launchables = Arc::new(PlatformLaunchables::new(
        &platform,
        Arc::new(IconCache::new(dir.path().to_path_buf())),
    ));
    Harness {
        fake,
        launchables,
        dir,
    }
}

impl Harness {
    /// Lists `kind` and waits until the drawing has ended too. Returns the
    /// launchables and how often a picture was drawn after the answer.
    fn list(&self, kind: LaunchableKind) -> (Vec<HostLaunchable>, usize) {
        let (drawn, drawings) = mpsc::channel();
        let receiver = self.launchables.start_list(
            kind,
            Box::new(move || drawn.send(()).expect("the test counts")),
        );
        let listed = answer(receiver).expect("the platform lists");
        // The sender goes with the list's thread.
        (listed, drawings.into_iter().count())
    }

    fn opens(&self, kind: LaunchableKind, id: &str) -> Result<(), HostError> {
        self.launchables.open(kind, id, &OpenLimit::none())
    }

    /// The platform calls that opened something.
    fn opened(&self) -> Vec<String> {
        self.fake
            .calls()
            .into_iter()
            .filter(|call| {
                call.starts_with("AppLauncher::launch") || call.starts_with("SystemSettings::open")
            })
            .collect()
    }

    /// How often the platform was asked to draw the icon of `source`.
    fn drawings_of(&self, source: &str) -> usize {
        let drawing = format!("Icons::file_icon {source} {ICON_SIZE}");
        self.fake
            .calls()
            .into_iter()
            .filter(|call| *call == drawing)
            .count()
    }

    fn set_icon(&self, source: &str) {
        self.fake
            .state()
            .file_icons
            .insert(PathBuf::from(source), png());
    }
}

#[test]
fn an_application_is_listed_with_hashes_for_its_id_and_icon() {
    let harness = harness();
    harness.fake.state().apps = vec![app("Notes")];

    let (listed, _) = harness.list(Application);

    let [notes] = listed.as_slice() else {
        panic!("one application, got {listed:?}");
    };
    assert_eq!(notes.id, StorageKey::new("/apps/Notes").to_string());
    assert_eq!(notes.name, "Notes");
    assert_eq!(notes.keywords, ["key"]);
    assert_eq!(notes.path.as_deref(), Some("/apps/Notes"));
    assert_eq!(notes.icon, StorageKey::new("/apps/Notes").to_string());
}

#[test]
fn a_pane_has_no_path_and_the_theme_is_part_of_every_icon_reference() {
    let harness = harness();
    harness.fake.state().apps = vec![app("Notes")];
    harness.fake.state().settings_panes = vec![pane("wifi")];
    harness.fake.state().icon_theme = Some("Adwaita".to_owned());

    let (listed, _) = harness.list(Pane);

    assert_eq!(listed[0].id, StorageKey::new("wifi").to_string());
    assert_eq!(listed[0].path, None);
    assert_eq!(listed[0].icon, StorageKey::new("wifi:Adwaita").to_string());
    let (apps, _) = harness.list(Application);
    assert_eq!(
        apps[0].icon,
        StorageKey::new("/apps/Notes:Adwaita").to_string()
    );
}

#[test]
fn an_entry_with_a_blank_name_or_a_taken_id_is_left_out() {
    let harness = harness();
    let mut blank = app("Blank");
    blank.name = "\u{200d} ".to_owned();
    harness.fake.state().apps = vec![blank, app("Notes"), app("Notes")];

    let (listed, _) = harness.list(Application);

    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "Notes");
}

#[test]
fn an_open_hands_the_platform_what_the_id_stands_for() {
    let harness = harness();
    harness.fake.state().apps = vec![app("Notes")];
    harness.fake.state().settings_panes = vec![pane("wifi")];
    let (apps, _) = harness.list(Application);
    let (panes, _) = harness.list(Pane);

    harness.opens(Application, &apps[0].id).expect("opens");
    harness.opens(Pane, &panes[0].id).expect("opens");

    assert_eq!(
        harness.opened(),
        [
            "AppLauncher::launch /apps/Notes",
            "SystemSettings::open wifi"
        ]
    );
}

#[test]
fn a_failed_open_carries_the_platforms_cause() {
    let harness = harness();
    harness.fake.state().apps = vec![app("Notes")];
    harness.fake.state().settings_panes = vec![pane("wifi")];
    let (apps, _) = harness.list(Application);
    let (panes, _) = harness.list(Pane);
    harness.fake.fail("AppLauncher::launch");
    harness.fake.fail("SystemSettings::open");

    for (kind, id, operation) in [
        (Application, &apps[0].id, "AppLauncher::launch"),
        (Pane, &panes[0].id, "SystemSettings::open"),
    ] {
        let reported = harness
            .opens(kind, id)
            .expect_err("the platform fails")
            .reported();
        assert!(
            reported.contains(operation) && reported.contains("set to fail by the test"),
            "{reported}"
        );
    }
}

/// The system's own names are no ids of this interface, and an id of one
/// kind is none of the other.
#[test]
fn an_open_refuses_an_id_the_last_list_of_the_kind_did_not_hand_out() {
    let harness = harness();
    harness.fake.state().apps = vec![app("Notes")];
    harness.fake.state().settings_panes = vec![pane("wifi")];
    let (apps, _) = harness.list(Application);
    harness.list(Pane);

    for (kind, id) in [
        (Application, "/apps/Notes"),
        (Pane, "wifi"),
        (Pane, apps[0].id.as_str()),
        (Application, ""),
    ] {
        let error = harness.opens(kind, id).expect_err("unknown");
        assert_eq!(
            error.reported(),
            format!("the last list of the {} kind holds no such id", kind.name())
        );
    }

    harness.fake.state().apps = Vec::new();
    harness.list(Application);
    harness
        .opens(Application, &apps[0].id)
        .expect_err("no longer listed");
    assert!(harness.opened().is_empty());
}

#[test]
fn ids_of_the_system_that_look_alike_open_their_own() {
    let harness = harness();
    let mut marked = app("Notes");
    marked.id = "/apps/Notes\u{200e}".to_owned();
    marked.path = PathBuf::from("/apps/Other");
    harness.fake.state().apps = vec![app("Notes"), marked];

    let (listed, _) = harness.list(Application);
    assert_eq!(listed.len(), 2);
    for entry in &listed {
        harness.opens(Application, &entry.id).expect("opens");
    }

    assert_eq!(
        harness.opened(),
        [
            "AppLauncher::launch /apps/Notes",
            "AppLauncher::launch /apps/Other"
        ]
    );
}

#[test]
fn a_glyph_stands_in_until_the_picture_is_drawn() {
    let harness = harness();
    harness.fake.state().apps = vec![app("Notes"), app("Blank")];
    harness.set_icon("/apps/Notes");

    let (listed, drawings) = harness.list(Application);

    assert_eq!(drawings, 1);
    let icon_of = |name: &str| {
        let entry = listed.iter().find(|e| e.name == name).expect("listed");
        harness.launchables.icon(&entry.icon)
    };
    let Some(EntryIcon::Cached(picture)) = icon_of("Notes") else {
        panic!("a picture");
    };
    assert!(picture.path().starts_with(harness.dir.path()));
    // An icon that cannot be drawn keeps the glyph.
    assert_eq!(
        icon_of("Blank"),
        Some(EntryIcon::Hero("rocket-launch".to_owned()))
    );
    assert_eq!(harness.launchables.icon("never handed out"), None);
}

#[test]
fn a_template_icon_takes_the_place_of_the_glyph() {
    let harness = harness();
    let svg = harness.dir.path().join("wifi-symbolic.svg");
    harness.fake.state().settings_panes = vec![pane("wifi"), pane("sound")];
    harness.fake.state().file_icons.insert(
        PathBuf::from("/panes/wifi"),
        IconImage::TemplateIcon(svg.clone()),
    );

    let (listed, drawings) = harness.list(Pane);

    assert_eq!(drawings, 1);
    assert_eq!(
        harness.launchables.icon(&listed[0].icon),
        TemplateIcon::new(svg).map(EntryIcon::Template)
    );
    assert_eq!(
        harness.launchables.icon(&listed[1].icon),
        Some(EntryIcon::Hero("cog-6-tooth".to_owned()))
    );
}

#[test]
fn a_template_icon_is_not_cached_and_is_asked_for_on_every_list() {
    let harness = harness();
    let svg = PathBuf::from("/usr/share/icons/Adwaita/symbolic/wifi-symbolic.svg");
    harness.fake.state().settings_panes = vec![pane("wifi")];
    harness
        .fake
        .state()
        .file_icons
        .insert(PathBuf::from("/panes/wifi"), IconImage::TemplateIcon(svg));

    harness.list(Pane);
    harness.list(Pane);

    assert_eq!(harness.drawings_of("/panes/wifi"), 2);
    let cached = harness.dir.path().join(SETTINGS_PANE_ICONS.as_str());
    assert!(
        std::fs::read_dir(cached).map_or(true, |mut files| files.next().is_none()),
        "nothing is cached"
    );
}

#[test]
fn a_second_list_keeps_the_pictures_and_reports_none_drawn() {
    let harness = harness();
    harness.fake.state().apps = vec![app("Notes")];
    harness.set_icon("/apps/Notes");
    let (first, _) = harness.list(Application);
    let picture = harness.launchables.icon(&first[0].icon);

    let (second, drawings) = harness.list(Application);

    assert_eq!(second, first);
    assert_eq!(drawings, 0);
    assert_eq!(harness.launchables.icon(&second[0].icon), picture);
}

#[test]
fn a_reference_of_an_application_that_is_gone_draws_nothing_and_its_file_is_deleted() {
    let harness = harness();
    harness.fake.state().apps = vec![app("Notes")];
    harness.set_icon("/apps/Notes");
    let (first, _) = harness.list(Application);
    let Some(EntryIcon::Cached(picture)) = harness.launchables.icon(&first[0].icon) else {
        panic!("a picture");
    };

    harness.fake.state().apps = vec![app("Mail")];
    harness.list(Application);

    assert_eq!(harness.launchables.icon(&first[0].icon), None);
    assert!(!picture.path().exists());
}

#[test]
fn a_failed_scan_answers_the_error_and_keeps_the_last_list() {
    let harness = harness();
    harness.fake.state().apps = vec![app("Notes")];
    harness.set_icon("/apps/Notes");
    let (listed, _) = harness.list(Application);
    let shown = harness.launchables.icon(&listed[0].icon);
    let Some(EntryIcon::Cached(picture)) = &shown else {
        panic!("a picture, got {shown:?}");
    };
    harness.fake.fail("AppDiscovery::applications");

    let receiver = harness.launchables.start_list(Application, Box::new(|| {}));

    answer(receiver).expect_err("the scan failed");
    harness
        .opens(Application, &listed[0].id)
        .expect("still known");
    assert_eq!(harness.launchables.icon(&listed[0].icon), shown);
    assert!(picture.path().exists());
}

#[test]
fn an_application_that_changed_since_its_picture_was_drawn_is_drawn_again() {
    let harness = harness();
    // A real file, so that the application has a change time.
    let source = harness.dir.path().join("Notes");
    std::fs::write(&source, "").expect("write the application");
    let mut notes = app("Notes");
    notes.path = source.clone();
    harness.fake.state().apps = vec![notes];
    let source = source.display().to_string();
    harness.set_icon(&source);
    let (listed, _) = harness.list(Application);
    let Some(EntryIcon::Cached(picture)) = harness.launchables.icon(&listed[0].icon) else {
        panic!("a picture");
    };
    harness.list(Application);
    assert_eq!(harness.drawings_of(&source), 1, "the picture is current");

    // An older picture stands for a later change of the application.
    std::fs::File::options()
        .write(true)
        .open(picture.path())
        .expect("open the picture")
        .set_modified(SystemTime::now() - Duration::from_secs(3600))
        .expect("age the picture");
    harness.list(Application);

    assert_eq!(harness.drawings_of(&source), 2);
}

/// Icons that block until the test lets them go.
struct HeldIcons(Mutex<mpsc::Receiver<()>>);

impl Icons for HeldIcons {
    #[expect(
        clippy::disallowed_methods,
        reason = "the held drawing stands for a slow system; the bound keeps a failing test from hanging"
    )]
    fn file_icon(&self, _path: &Path, _size: u32) -> PlatformResult<IconImage> {
        self.0
            .lock()
            .expect("not poisoned")
            .recv_timeout(Duration::from_secs(10))
            .map_err(|error| PlatformError::failed("Icons::file_icon", error.to_string()))?;
        Ok(png())
    }
}

#[test]
fn the_answer_comes_while_an_icon_is_still_drawn() {
    let (release, held) = mpsc::channel();
    let harness = harness_drawing_with(|_| Arc::new(HeldIcons(Mutex::new(held))));
    harness.fake.state().apps = vec![app("Notes")];
    let (drawn, drawings) = mpsc::channel();

    let receiver = harness.launchables.start_list(
        Application,
        Box::new(move || drawn.send(()).expect("the test waits")),
    );
    let listed = answer(receiver).expect("the platform lists");

    assert_eq!(
        harness.launchables.icon(&listed[0].icon),
        Some(EntryIcon::Hero("rocket-launch".to_owned()))
    );
    release.send(()).expect("the drawing waits");
    #[expect(
        clippy::disallowed_methods,
        reason = "the test waits for the drawing thread, bounded"
    )]
    drawings
        .recv_timeout(Duration::from_secs(10))
        .expect("the picture is reported");
    assert!(matches!(
        harness.launchables.icon(&listed[0].icon),
        Some(EntryIcon::Cached(_))
    ));
}
