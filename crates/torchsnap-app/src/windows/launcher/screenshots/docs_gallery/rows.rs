// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The plain launcher: a search field, result rows and a figure on the
//! card. The scenes of the other groups open a gadget's view; these show
//! what the launcher itself draws, which is what the docs' pages on the
//! launcher, the mascot and the gadgets' result rows picture.

use super::*;
use crate::ports::launcher::{IconBytes, Route};
use crate::test_support::screenshots::write_site;

/// What the gallery shows of the plain launcher.
pub(super) struct RowsScene {
    /// The file stem of the pictures, as the docs site names them.
    pub name: &'static str,
    /// What the user typed. It stands in the search field.
    pub query: &'static str,
    /// The rows the search finds, whatever the query.
    pub entries: fn() -> Vec<SourcedEntry>,
    /// The pictures the rows' asset icons name, by the path of the icon.
    pub icons: fn() -> Vec<(&'static str, IconBytes)>,
    /// How many rows down the selection moves from the first.
    pub selected: usize,
    /// Which Snappy stands on the card, and how.
    pub figure: FigureSpec,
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
            entries: no_entries,
            icons: no_icons,
            selected: 0,
            figure: FigureSpec::DEFAULT,
        }
    }

    /// The scene with `figure` on the card.
    const fn with_figure(self, figure: FigureSpec) -> Self {
        Self { figure, ..self }
    }
}

pub(super) const LAUNCHER: RowsScene = RowsScene::empty("launcher", "");

pub(super) const MASCOT_COSPLAY: RowsScene = RowsScene::empty("mascot-cosplay", "")
    .with_figure(FigureSpec::new("dino-kigurumi", MascotMode::Center));

pub(super) const MASCOT_SIDEKICK: RowsScene = RowsScene::empty("mascot-sidekick", "")
    .with_figure(FigureSpec::new(ORIGINAL, MascotMode::Sidekick));

// =========================================================
// The backend
// =========================================================

/// Answers every query with the same rows and draws the asset icons the
/// scene hands it. It opens no view: a query always routes to the plain
/// launcher.
pub(super) struct RowsBackend {
    rows: FixtureBackend,
    icons: HashMap<String, IconBytes>,
}

impl RowsBackend {
    pub(super) fn new(
        entries: Vec<SourcedEntry>,
        icons: impl IntoIterator<Item = (&'static str, IconBytes)>,
    ) -> Self {
        Self {
            rows: FixtureBackend(entries),
            icons: icons
                .into_iter()
                .map(|(path, bytes)| (path.to_owned(), bytes))
                .collect(),
        }
    }
}

impl LauncherPort for RowsBackend {
    fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
        self.rows.search(query, sink)
    }

    fn execute(
        &self,
        entry: &EntryRef,
        slot: Slot,
        stamp: torchsnap_core::gadgets::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_core::error::SharedError> {
        self.rows.execute(entry, slot, stamp)
    }

    fn execute_inline(
        &self,
        gadget: &GadgetId,
        inline: &str,
        version: u64,
        slot: Slot,
        stamp: torchsnap_core::gadgets::UserStamp,
    ) -> Result<crate::ports::launcher::PostAction, torchsnap_core::error::SharedError> {
        self.rows
            .execute_inline(gadget, inline, version, slot, stamp)
    }

    fn icon_bytes(&self, icon: &Icon) -> Option<IconBytes> {
        match icon {
            Icon::AssetIcon(path) => self
                .icons
                .get(path)
                .cloned()
                .or_else(|| self.rows.icon_bytes(icon)),
            _ => None,
        }
    }

    fn route(&self, _query: &str) -> Route {
        Route::Plain
    }

    fn open_view(
        &self,
        request: crate::ports::launcher::OpenViewRequest,
        sink: crate::ports::launcher::ViewSink,
    ) -> Result<crate::ports::launcher::ViewSession, crate::ports::launcher::OpenRefused> {
        self.rows.open_view(request, sink)
    }

    fn send(
        &self,
        session: &crate::ports::launcher::ViewSession,
        input: crate::ports::launcher::ViewInput,
        stamp: Option<torchsnap_core::gadgets::UserStamp>,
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

/// Writes the pictures of `scene` into the site folder, light and dark.
pub(super) fn write(scene: &RowsScene) {
    write_site(scene.name, |appearance| picture(appearance, scene));
}

/// The launcher with `scene`'s query typed, its rows found and its figure
/// on the card.
pub(super) fn picture(appearance: WindowAppearance, scene: &RowsScene) -> RgbaImage {
    let backend = Arc::new(RowsBackend::new((scene.entries)(), (scene.icons)()));
    let (query, selected) = (scene.query, scene.selected);
    let radius = Rc::new(Cell::new(0.0));
    let radius_in_drive = Rc::clone(&radius);
    let card_height = Rc::new(Cell::new(0.0));
    let card_height_in_drive = Rc::clone(&card_height);
    let figure = Figure::load(scene.figure);
    let shown = figure.prepared.clone();
    let window = capture(Scene::new(
        size(px(WINDOW_WIDTH), px(unplaced_window_height())),
        appearance,
        move |cx: &mut App| {
            Theme::set_reduce_motion(true, cx);
            cx.bind_keys(crate::keymap::all_bindings());
            let launcher_session = cx.new(|_| LauncherSession::default());
            let settings = super::super::super::tests::test_settings(cx);
            cx.set_global(
                LauncherWindow::new(
                    backend,
                    Arc::new(HeroIconAssets::new()),
                    launcher_session,
                    settings,
                )
                .on_test_executor(),
            );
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
            cx.run_until_parked();
            let card = handle
                .update(cx, |launcher, _, _| launcher.card_bounds.get())
                .expect("the window is open")
                .expect("the card was drawn");
            card_height_in_drive.set(f32::from(card.size.height));
        },
    ));
    // The window is as tall as a full page of rows. Without rows the card
    // is only the search field, so the window is cut to where the card
    // ends, with the margin `card_with_snappy` expects below it.
    let top = CARD_TOP_OFFSET.round() as u32 * SCALE;
    let bottom_margin = SHADOW_PADDING as u32 * SCALE;
    let kept = (top + (card_height.get() * SCALE as f32).round() as u32 + bottom_margin)
        .min(window.height());
    let window = image::imageops::crop_imm(&window, 0, 0, window.width(), kept).to_image();
    card_with_snappy(window, radius.get(), &figure)
}
