// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The plain launcher: a search field, result rows and a figure on the
//! card. The scenes of the other groups open a gadget's view; these show
//! what the launcher itself draws, which is what the docs' pages on the
//! launcher, the mascot and the gadgets' result rows picture.

use super::gadget_rows;
use super::native_rows::{self, NativeLauncher};
use super::system_fixture::{FixtureApp, FixturePane, SystemFixture, SystemSource, system};
use super::*;
use crate::ports::launcher::ResultSource;
use crate::ports::launcher::{IconBytes, Route};
use crate::test_support::builtin_launcher::Setup;
use crate::test_support::screenshots::{docs_gallery_dir, write_both, write_site};

/// What the gallery shows of the plain launcher.
pub(super) struct RowsScene {
    /// The file stem of the pictures, as the docs site names them.
    pub name: &'static str,
    /// What the user typed. It stands in the search field.
    pub query: &'static str,
    /// Where the rows come from.
    pub rows: Rows,
    /// How many rows down the selection moves from the first.
    pub selected: usize,
    /// Which Snappy stands on the card, and how.
    pub figure: FigureSpec,
}

/// Where a scene's rows come from.
pub(super) enum Rows {
    /// Rows written into the scene, the same for every query.
    Fixed {
        entries: fn() -> Vec<SourcedEntry>,
        /// The pictures the rows' asset icons name, by the path of the icon.
        icons: fn() -> Vec<(&'static str, IconBytes)>,
    },
    /// What the app's own gadgets answer the query with, over the made-up
    /// system of `fixture`.
    Native {
        fixture: &'static SystemFixture,
        /// Why only macOS can show the scene's rows, for a scene whose
        /// gadgets or icons exist nowhere else. Such a scene is skipped on
        /// other systems.
        needs_macos: Option<&'static str>,
    },
    /// What the app's own gadgets and gadgets built as WASM answer the
    /// query with, over the services `setup` makes and the made-up system
    /// of `fixture`.
    Gadgets {
        setup: fn() -> Result<Setup, String>,
        fixture: &'static SystemFixture,
        /// Why only macOS can show the scene's rows, as for `Native`.
        needs_macos: Option<&'static str>,
        /// Whether an answer is the one the scene shows. A gadget that
        /// looks something up answers with less before the lookup is in.
        done: fn(&[SearchMessage]) -> bool,
    },
}

/// No rows: the launcher before the user has typed.
fn no_entries() -> Vec<SourcedEntry> {
    Vec::new()
}

/// No icon pictures.
fn no_icons() -> Vec<(&'static str, IconBytes)> {
    Vec::new()
}

impl RowsScene {
    /// The launcher with `query` typed and no rows, the default Snappy in
    /// the centre.
    const fn empty(name: &'static str, query: &'static str) -> Self {
        Self {
            name,
            query,
            rows: Rows::Fixed {
                entries: no_entries,
                icons: no_icons,
            },
            selected: 0,
            figure: FigureSpec::DEFAULT,
        }
    }

    /// The scene with `figure` on the card.
    pub(super) const fn with_figure(self, figure: FigureSpec) -> Self {
        Self { figure, ..self }
    }

    /// The launcher with `query` typed, showing what the app's gadgets
    /// find on the system of `fixture`.
    const fn native(
        name: &'static str,
        query: &'static str,
        fixture: &'static SystemFixture,
        needs_macos: Option<&'static str>,
    ) -> Self {
        Self {
            rows: Rows::Native {
                fixture,
                needs_macos,
            },
            ..Self::empty(name, query)
        }
    }
}

pub(super) const LAUNCHER: RowsScene = RowsScene::empty("launcher", "");

pub(super) const MASCOT_COSPLAY: RowsScene = RowsScene::empty("mascot-cosplay", "")
    .with_figure(FigureSpec::new("dino-kigurumi", MascotMode::Center));

pub(super) const MASCOT_SIDEKICK: RowsScene = RowsScene::empty("mascot-sidekick", "")
    .with_figure(FigureSpec::new(ORIGINAL, MascotMode::Sidekick));

// =========================================================
// The rows of the native gadgets
//
// Each scene lists the few apps and panes its picture needs. Ghostty is not
// one of Apple's apps: the page on searching shows a third-party app, so the
// picture needs it installed on the Mac that renders it.
// =========================================================

static GHOSTTY_SYSTEM: SystemFixture = SystemFixture {
    apps: &[
        FixtureApp {
            name: "Ghostty",
            path: "/Applications/Ghostty.app",
        },
        FixtureApp {
            name: "Calendar",
            path: "/System/Applications/Calendar.app",
        },
        FixtureApp {
            name: "Notes",
            path: "/System/Applications/Notes.app",
        },
    ],
    panes: &[],
};

static APPLE_SYSTEM: SystemFixture = SystemFixture {
    apps: &[FixtureApp {
        name: "App Store",
        path: "/System/Applications/App Store.app",
    }],
    panes: &[
        FixturePane {
            id: "com.apple.Appearance-Settings.extension",
            name: "Appearance",
        },
        FixturePane {
            id: "com.apple.systempreferences.AppleIDSettings",
            name: "Apple Account",
        },
    ],
};

static SOUND_SYSTEM: SystemFixture = SystemFixture {
    apps: &[],
    panes: &[FixturePane {
        id: "com.apple.Sound-Settings.extension",
        name: "Sound",
    }],
};

pub(super) const SYSTEM_ICONS: &str = "the icons of apps and settings panes come from macOS";

pub(super) const SEARCH: RowsScene =
    RowsScene::native("search", "ghost", &GHOSTTY_SYSTEM, Some(SYSTEM_ICONS));

pub(super) const GADGET_APP_LAUNCHER: RowsScene = RowsScene::native(
    "gadget-app-launcher",
    "app",
    &APPLE_SYSTEM,
    Some(SYSTEM_ICONS),
);

/// The app search for `app` in front of the showcase picture in
/// `assets/showcase/`, with the torch bearer on it.
pub(super) const SHOWCASE_APP_LAUNCHER: RowsScene = RowsScene {
    name: "showcase-app-launcher",
    ..GADGET_APP_LAUNCHER
}
.with_figure(FigureSpec::new("torch-raised", MascotMode::Center));

pub(super) const GADGET_SYSTEM_PREFERENCES: RowsScene = RowsScene::native(
    "gadget-system-preferences",
    "sound",
    &SOUND_SYSTEM,
    Some(SYSTEM_ICONS),
);

pub(super) const GADGET_BUILTIN_COMMANDS: RowsScene = RowsScene::native(
    "gadget-builtin-commands",
    "quit",
    &SystemFixture::EMPTY,
    None,
);

pub(super) const GADGET_SYSTEM_COMMANDS: RowsScene = RowsScene::native(
    "gadget-system-commands",
    "light",
    &SystemFixture::EMPTY,
    Some("the System Commands gadget lists commands on macOS only"),
);

// =========================================================
// The rows of the WASM gadgets
//
// The gadgets are the builds `just stage-bundled-gadgets` stages, and
// ZeroTier's, which `just bundle-gadget app-torchsnap-zerotier` packs. A scene whose
// gadget has no build fails.
// =========================================================

impl RowsScene {
    /// The launcher with `query` typed, showing what the gadgets of `setup`
    /// answer with once `done` says so.
    pub(super) const fn gadgets(
        name: &'static str,
        query: &'static str,
        setup: fn() -> Result<Setup, String>,
        done: fn(&[SearchMessage]) -> bool,
        needs_macos: Option<&'static str>,
    ) -> Self {
        Self {
            rows: Rows::Gadgets {
                setup,
                fixture: &SystemFixture::EMPTY,
                needs_macos,
                done,
            },
            ..Self::empty(name, query)
        }
    }

    /// The scene of WASM gadgets whose native gadgets also list what
    /// `fixture` holds.
    pub(super) const fn over(self, fixture: &'static SystemFixture) -> Self {
        let Rows::Gadgets {
            setup,
            needs_macos,
            done,
            ..
        } = self.rows
        else {
            panic!("only a scene of WASM gadgets runs over a made-up system")
        };
        Self {
            rows: Rows::Gadgets {
                setup,
                fixture,
                needs_macos,
                done,
            },
            ..self
        }
    }
}

pub(super) const GADGET_AWAKE: RowsScene = RowsScene::gadgets(
    "gadget-awake",
    "awake 4h",
    gadget_rows::awake,
    |answer| gadget_rows::awake_is_done(&native_rows::rows_of(answer)),
    Some("Awake drives Amphetamine, which runs on a Mac only"),
);

pub(super) const GADGET_BANGS: RowsScene = RowsScene::gadgets(
    "gadget-bangs",
    "torchsnap !gh",
    gadget_rows::bangs,
    |answer| gadget_rows::bangs_is_done(&native_rows::rows_of(answer)),
    None,
);

pub(super) const GADGET_OPEN_URL: RowsScene = RowsScene::gadgets(
    "gadget-open-url",
    "torchsnap.app",
    gadget_rows::open_url,
    |answer| gadget_rows::open_url_is_done(&native_rows::rows_of(answer)),
    None,
);

pub(super) const GADGET_ZEROTIER: RowsScene = RowsScene::gadgets(
    "gadget-zerotier",
    "harbor",
    gadget_rows::zerotier,
    |answer| gadget_rows::zerotier_is_done(&native_rows::rows_of(answer)),
    None,
);

// =========================================================
// The backend
// =========================================================

/// Answers every query with the same messages and draws the asset icons
/// the scene hands it. It opens no view: a query always routes to the
/// plain launcher.
pub(super) struct RowsBackend {
    rows: FixtureBackend,
    messages: Vec<SearchMessage>,
    icons: HashMap<String, IconBytes>,
    /// The gadgets that wrote the icon files the rows name.
    gadgets: Option<NativeLauncher>,
}

impl RowsBackend {
    /// A backend whose search finds `entries` and whose asset icons are
    /// `icons`.
    pub(super) fn new(
        entries: Vec<SourcedEntry>,
        icons: impl IntoIterator<Item = (&'static str, IconBytes)>,
    ) -> Self {
        Self {
            rows: FixtureBackend(Vec::new()),
            messages: vec![
                SearchMessage::Results {
                    source: ResultSource::Gadget { id: gid("fixture") },
                    entries,
                },
                SearchMessage::Done,
            ],
            icons: icons
                .into_iter()
                .map(|(path, bytes)| (path.to_owned(), bytes))
                .collect(),
            gadgets: None,
        }
    }

    /// A backend that answers with `messages`, which `gadgets` sent, and
    /// draws the icon files those gadgets wrote.
    pub(super) fn found_by(messages: Vec<SearchMessage>, gadgets: NativeLauncher) -> Self {
        Self {
            messages,
            gadgets: Some(gadgets),
            ..Self::new(Vec::new(), [])
        }
    }
}

impl LauncherPort for RowsBackend {
    fn search(&self, _query: String, sink: SearchSink) -> SearchHandle {
        for message in &self.messages {
            sink(message.clone());
        }
        SearchHandle::new(|| {})
    }

    fn execute(
        &self,
        entry: &EntryRef,
        slot: Slot,
        stamp: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_base::error::SharedError> {
        self.rows.execute(entry, slot, stamp)
    }

    fn execute_inline(
        &self,
        gadget: &GadgetId,
        inline: &str,
        version: u64,
        slot: Slot,
        stamp: torchsnap_gadget_services::host_api::user_stamp::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_base::error::SharedError> {
        self.rows
            .execute_inline(gadget, inline, version, slot, stamp)
    }

    fn icon_bytes(&self, icon: &Icon) -> Option<IconBytes> {
        match icon {
            Icon::AssetIcon(path) => self
                .icons
                .get(path)
                .cloned()
                .or_else(|| self.gadgets.as_ref()?.launcher.icon_bytes(icon))
                .or_else(|| self.rows.icon_bytes(icon)),
            _ => None,
        }
    }

    fn route(&self, _query: &str) -> Route {
        Route::Plain
    }

    fn open_view(
        &self,
        gadget: &torchsnap_gadget_manifest::GadgetId,
        request: crate::ports::launcher::OpenView,
        sink: crate::ports::launcher::ViewSink,
    ) -> Result<crate::ports::launcher::ViewSession, crate::ports::launcher::OpenRefused> {
        self.rows.open_view(gadget, request, sink)
    }

    fn send(
        &self,
        session: &crate::ports::launcher::ViewSession,
        input: crate::ports::launcher::ViewInput,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> Option<u64> {
        self.rows.send(session, input, stamp)
    }

    fn activate(
        &self,
        session: &crate::ports::launcher::ViewSession,
        version: u64,
        control: &str,
        slot: Slot,
        activation: crate::views::activation::UserActivation,
    ) -> bool {
        self.rows
            .activate(session, version, control, slot, activation)
    }

    fn report_painted(&self, session: &crate::ports::launcher::ViewSession, version: u64) {
        self.rows.report_painted(session, version);
    }

    fn close(&self, session: &crate::ports::launcher::ViewSession) {
        self.rows.close(session);
    }
}

// =========================================================
// The picture of a scene
// =========================================================

/// What preparing a scene's backend came to.
pub(super) enum Prepared {
    Ready(RowsBackend),
    /// The scene cannot be drawn on this system. The reason names what is
    /// missing.
    Skipped(String),
    /// The scene's content is wrong for this system, such as an app that is
    /// not installed.
    Failed(String),
}

/// The backend of `scene`, over `system` for a scene whose gadgets list
/// apps and panes.
pub(super) fn prepare(scene: &RowsScene, system: Result<SystemSource, String>) -> Prepared {
    let (fixture, needs_macos, setup, done) = match &scene.rows {
        Rows::Fixed { entries, icons } => {
            return Prepared::Ready(RowsBackend::new(entries(), icons()));
        }
        Rows::Native {
            fixture,
            needs_macos,
        } => (*fixture, *needs_macos, None, None),
        Rows::Gadgets {
            setup,
            fixture,
            needs_macos,
            done,
        } => (*fixture, *needs_macos, Some(*setup), Some(*done)),
    };
    let source = match (system, needs_macos) {
        (Ok(source), _) => source,
        (Err(why), Some(reason)) => return Prepared::Skipped(format!("{reason}: {why}")),
        // Nothing of this scene comes from the system, so any source does.
        (Err(_), None) => SystemSource::stand_in(fixture, Vec::new()),
    };
    let found = match setup {
        Some(setup) => setup(),
        None => Ok(Setup::native()),
    }
    .and_then(|setup| native_rows::start(fixture, &source, setup))
    .and_then(|gadgets| {
        let messages = match done {
            Some(done) => gadgets.search_until(scene.query, |messages| {
                native_rows::is_settled(messages) && done(messages)
            })?,
            None => gadgets.search(scene.query)?,
        };
        Ok(RowsBackend::found_by(messages, gadgets))
    });
    match found {
        Ok(backend) => Prepared::Ready(backend),
        Err(why) => Prepared::Failed(why),
    }
}

/// Writes the pictures of `scene` into the site folder, light and dark. A
/// scene this system cannot draw writes nothing and says why.
pub(super) fn write(scene: &RowsScene) {
    let backend = match prepare(scene, system()) {
        Prepared::Ready(backend) => Arc::new(backend),
        Prepared::Skipped(reason) => {
            note_skip(scene.name, &reason);
            return;
        }
        Prepared::Failed(why) => panic!("docs gallery: {} cannot be drawn: {why}", scene.name),
    };
    write_site(scene.name, |appearance| {
        picture(appearance, scene, Arc::clone(&backend))
    });
}

/// Says that the scene `name` was skipped, and why. A passing test's output
/// is not shown, so the skip also leaves a file where the run's pictures
/// are.
pub(super) fn note_skip(name: &str, reason: &str) {
    let message = format!("docs gallery: {name} is skipped: {reason}");
    log::warn!("{message}");
    let folder = docs_gallery_dir().join("skipped");
    std::fs::create_dir_all(&folder).expect("the skipped folder can be created");
    std::fs::write(folder.join(format!("{name}.txt")), format!("{message}\n"))
        .expect("the skip note can be written");
}

/// Writes the pictures of a scene that lists apps and panes with a stand-in
/// icon for each, into the `stand-in` folder of the gallery directory. They
/// show the layout on a system that draws no real icons and never belong
/// on the site.
pub(super) fn write_stand_in(scene: &RowsScene) {
    let backend = Arc::new(stand_in_backend(scene));
    write_both(
        &docs_gallery_dir().join("stand-in"),
        scene.name,
        |appearance| picture(appearance, scene, Arc::clone(&backend)),
    );
}

/// The backend of a scene that lists apps and panes, over a system that
/// draws a stand-in icon for each.
pub(super) fn stand_in_backend(scene: &RowsScene) -> RowsBackend {
    let (Rows::Native { fixture, .. } | Rows::Gadgets { fixture, .. }) = &scene.rows else {
        panic!("{} lists no apps or panes", scene.name);
    };
    let source = SystemSource::stand_in(fixture, gradient_png());
    match prepare(scene, Ok(source)) {
        Prepared::Ready(backend) => backend,
        Prepared::Skipped(reason) => panic!("{} is skipped: {reason}", scene.name),
        Prepared::Failed(why) => panic!("{} cannot be drawn: {why}", scene.name),
    }
}

/// The launcher over `backend` with `scene`'s query typed and its figure on
/// the card.
pub(super) fn picture(
    appearance: WindowAppearance,
    scene: &RowsScene,
    backend: Arc<RowsBackend>,
) -> RgbaImage {
    card_picture(capture_window(appearance, scene, backend))
}

/// The window of [`picture`], uncropped.
pub(super) fn capture_window(
    appearance: WindowAppearance,
    scene: &RowsScene,
    backend: Arc<RowsBackend>,
) -> LauncherCapture {
    let selected = scene.selected;
    launcher_capture(
        appearance,
        backend,
        scene.query,
        scene.figure,
        move |cx, handle| {
            // The rows ask for their pictures, the decodes finish, and the
            // rows draw what they got.
            draw_frames(cx, handle, 3);
            for _ in 0..selected {
                handle
                    .update(cx, |_, window, cx| {
                        window
                            .dispatch_action(Box::new(MoveSelection(ViewSelectionMove::Next)), cx);
                    })
                    .expect("the window is open");
                draw_frames(cx, handle, 1);
            }
        },
    )
}

/// The window of a launcher picture before it is cropped: what the window
/// drew, the radius of the card's corners, where the card is and the figure
/// on it.
pub(super) struct LauncherCapture {
    pub window: RgbaImage,
    pub radius: f32,
    /// The card's bounds in the window, in points.
    pub card: gpui::Bounds<gpui::Pixels>,
    pub figure: Figure,
}

/// The card of `capture` with the figure on it, as the docs show it.
pub(super) fn card_picture(capture: LauncherCapture) -> RgbaImage {
    let LauncherCapture {
        window,
        radius,
        card,
        figure,
    } = capture;
    // The window is as tall as a full page of rows. Without rows the card
    // is only the search field, so the window is cut to where the card
    // ends, with the margin `card_with_snappy` expects below it.
    let top = CARD_TOP_OFFSET.round() as u32 * SCALE;
    let bottom_margin = SHADOW_PADDING as u32 * SCALE;
    let card_height = f32::from(card.size.height);
    let kept =
        (top + (card_height * SCALE as f32).round() as u32 + bottom_margin).min(window.height());
    let window = image::imageops::crop_imm(&window, 0, 0, window.width(), kept).to_image();
    card_with_snappy(window, radius, &figure)
}

/// The launcher over `backend` with `query` typed and `figure` on the card,
/// as the window drew it. `settle` runs once the query is typed and takes
/// the window to what the picture shows.
pub(super) fn launcher_capture(
    appearance: WindowAppearance,
    backend: Arc<dyn LauncherPort>,
    query: &'static str,
    figure: FigureSpec,
    settle: impl FnOnce(&mut HeadlessAppContext, &WindowHandle<Launcher>),
) -> LauncherCapture {
    let radius = Rc::new(Cell::new(0.0));
    let radius_in_drive = Rc::clone(&radius);
    let card_bounds = Rc::new(Cell::new(None));
    let card_bounds_in_drive = Rc::clone(&card_bounds);
    let figure = Figure::load(figure);
    let shown = figure.prepared.clone();
    let window = capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::super::super::tests::test_settings(cx);
            let services =
                LauncherServices::without_gadgets(backend, launcher_session, settings, cx)
                    .on_test_executor();
            cx.set_global(services);
        },
        move |window: &mut Window, cx: &mut App| {
            cx.new(|cx| {
                let mut launcher = Launcher::new(window, cx);
                launcher.mascot = Some(shown);
                launcher
            })
        },
        move |cx: &mut HeadlessAppContext, handle: &WindowHandle<Launcher>| {
            handle
                .update(cx, |launcher, window, cx| {
                    radius_in_drive.set(f32::from(Card::corner_radius(cx)));
                    launcher.set_query(query, window, cx);
                })
                .expect("the window is open");
            settle(cx, handle);
            cx.run_until_parked();
            let card = handle
                .update(cx, |launcher, _, _| launcher.card_bounds.get())
                .expect("the window is open")
                .expect("the card was drawn");
            card_bounds_in_drive.set(Some(card));
        },
    ));
    LauncherCapture {
        window,
        radius: radius.get(),
        card: card_bounds.get().expect("the drive read the card's bounds"),
        figure,
    }
}
