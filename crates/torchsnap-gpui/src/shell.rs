// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher's life outside its view: the one window, showing and
//! hiding it, and the mascot prepared for the next show.
//!
//! Two hide strategies exist so their memory and latency can be compared
//! (`TORCHSNAP_GPUI_HIDE`): `order-out` keeps the window and orders it out
//! like the Tauri build does; `close` removes the window, which frees its
//! drawable and atlas, and creates it again on the next show. Both go
//! through [`open_window`].
//!
//! Everything here runs at the `App` level. Views call in through
//! `cx.defer`, because these functions update the launcher's window and an
//! entity cannot be updated inside its own update.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    App, AppContext as _, Bounds, Global, RenderImage, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, point, px, size,
};

use crate::backend::Backend;
use crate::icons::HeroIconAssets;
use crate::launcher::{CARD_TOP_OFFSET, Launcher, WINDOW_WIDTH};
use crate::mascot::{self, MascotCatalog, MascotMode, RecentCharacters};
use crate::{native, placement, theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HideMode {
    OrderOut,
    Close,
}

impl HideMode {
    pub fn from_env() -> Self {
        match std::env::var("TORCHSNAP_GPUI_HIDE").as_deref() {
            Ok("close") => Self::Close,
            _ => Self::OrderOut,
        }
    }
}

/// The mascot drawn for the next show, already decoded.
#[derive(Clone)]
pub struct PreparedMascot {
    pub mode: MascotMode,
    pub info: Option<mascot::MascotInfo>,
    pub image: Arc<RenderImage>,
}

pub struct Shell {
    pub backend: Arc<dyn Backend>,
    pub hero_icons: Arc<HeroIconAssets>,
    hide_mode: HideMode,
    window: Option<WindowHandle<Launcher>>,
    visible: bool,
    repo_root: PathBuf,
    mascots: Option<Arc<MascotCatalog>>,
    recent_mascots: RecentCharacters,
    pub mascot: Option<PreparedMascot>,
}

impl Global for Shell {}

impl Shell {
    pub fn new(
        backend: Arc<dyn Backend>,
        hero_icons: Arc<HeroIconAssets>,
        repo_root: PathBuf,
        hide_mode: HideMode,
    ) -> Self {
        let mascots = match MascotCatalog::load(&repo_root) {
            Ok(catalog) => Some(Arc::new(catalog)),
            Err(error) => {
                eprintln!("torchsnap-gpui: no mascots: {error}");
                None
            }
        };
        Self {
            backend,
            hero_icons,
            hide_mode,
            window: None,
            visible: false,
            repo_root,
            mascots,
            recent_mascots: RecentCharacters::default(),
            mascot: None,
        }
    }
}

pub fn shell(cx: &App) -> &Shell {
    cx.global::<Shell>()
}

pub fn is_visible(cx: &App) -> bool {
    cx.try_global::<Shell>().is_some_and(|shell| shell.visible)
}

/// The view of the launcher window while one exists.
pub fn launcher_window(cx: &App) -> Option<WindowHandle<Launcher>> {
    cx.try_global::<Shell>().and_then(|shell| shell.window)
}

// =========================================================
// Window
// =========================================================

/// Creates the launcher window, hidden. Its size and place are set on show.
pub fn open_window(cx: &mut App) -> WindowHandle<Launcher> {
    let bounds = Bounds::new(
        point(px(0.), px(0.)),
        size(px(WINDOW_WIDTH), px(CARD_TOP_OFFSET + 60.)),
    );
    let handle = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // No titlebar: GPUI hides the title and makes the bar
                // transparent; `prepare_panel` hides the buttons.
                titlebar: None,
                kind: WindowKind::PopUp,
                window_background: WindowBackgroundAppearance::Transparent,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                focus: false,
                show: false,
                ..Default::default()
            },
            |window, cx| {
                if let Some(ns_window) = native::ns_window(window) {
                    native::prepare_panel(&ns_window);
                }
                theme::set_appearance(window.appearance(), cx);
                cx.new(|cx| Launcher::new(window, cx))
            },
        )
        .expect("the launcher window options are valid");
    cx.global_mut::<Shell>().window = Some(handle);
    handle
}

pub fn toggle(cx: &mut App) {
    if is_visible(cx) {
        dismiss(cx);
    } else {
        show(cx);
    }
}

/// Places the launcher on the work area of the screen under the cursor and
/// makes it key without activating the app.
pub fn show(cx: &mut App) {
    if is_visible(cx) {
        return;
    }
    let handle = launcher_window(cx).unwrap_or_else(|| open_window(cx));
    let shown = handle.update(cx, |launcher, window, cx| {
        theme::set_appearance(window.appearance(), cx);
        launcher.prepare_show(window, cx);
        let Some(ns_window) = native::ns_window(window) else {
            return false;
        };
        let Some(work_area) =
            placement::work_area_under_cursor(&native::screens(), native::cursor())
        else {
            return false;
        };
        let frame = placement::launcher_frame(
            work_area,
            f64::from(WINDOW_WIDTH),
            f64::from(launcher.window_height(cx)),
            f64::from(CARD_TOP_OFFSET),
        );
        native::set_frame(&ns_window, frame);
        native::show(&ns_window);
        true
    });
    if matches!(shown, Ok(true)) {
        cx.global_mut::<Shell>().visible = true;
    }
}

/// Hides the launcher and resets it for the next show: empty query, first
/// row, no error. Draws the next mascot.
pub fn dismiss(cx: &mut App) {
    if !is_visible(cx) {
        return;
    }
    cx.global_mut::<Shell>().visible = false;
    let hide_mode = shell(cx).hide_mode;
    if let Some(handle) = launcher_window(cx) {
        handle
            .update(cx, |launcher, window, cx| {
                launcher.reset(window, cx);
                match hide_mode {
                    HideMode::OrderOut => {
                        if let Some(ns_window) = native::ns_window(window) {
                            native::hide(&ns_window);
                        }
                    }
                    HideMode::Close => window.remove_window(),
                }
            })
            .ok();
        if hide_mode == HideMode::Close {
            cx.global_mut::<Shell>().window = None;
        }
    }
    prepare_next_mascot(cx);
}

// =========================================================
// Mascot
// =========================================================

/// Draws the mascot for the next show and decodes it in the background.
/// The previous image leaves the atlas once the new one is ready, so only
/// one mascot's pixels are held at a time.
pub fn prepare_next_mascot(cx: &mut App) {
    let shell = shell(cx);
    let setting = |key: &str| shell.backend.setting(key);
    let mode = MascotMode::from_setting(setting("mascotMode").as_ref().and_then(|v| v.as_str()));
    let random_mascots = setting("randomMascots")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let allow_nsfw = setting("showNsfwMascots")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let Some(catalog) = shell.mascots.clone() else {
        return;
    };
    if mode == MascotMode::Off {
        replace_mascot(None, cx);
        return;
    }
    let variant = if random_mascots {
        mascot::draw(&catalog, allow_nsfw, &shell.recent_mascots, rand::random)
    } else {
        mascot::ORIGINAL.to_owned()
    };
    let info = catalog.mascots.get(&variant).cloned();
    let path = mascot::image_path(
        &shell.repo_root,
        &variant,
        mascot::file_size_for(mode.size(), native::main_screen_scale() as f32),
    );

    let state = cx.global_mut::<Shell>();
    if let Some(info) = &info {
        state.recent_mascots.push(&info.character);
    }

    cx.spawn(async move |cx| {
        let decoded = cx
            .background_spawn(async move { mascot::decode(&path, mode == MascotMode::Sidekick) })
            .await;
        match decoded {
            Ok(image) => {
                cx.update(|cx| replace_mascot(Some(PreparedMascot { mode, info, image }), cx))
            }
            Err(error) => eprintln!("torchsnap-gpui: mascot {variant}: {error}"),
        }
    })
    .detach();
}

fn replace_mascot(next: Option<PreparedMascot>, cx: &mut App) {
    let previous = std::mem::replace(&mut cx.global_mut::<Shell>().mascot, next);
    if let Some(previous) = previous {
        cx.drop_image(previous.image, None);
    }
    cx.refresh_windows();
}
