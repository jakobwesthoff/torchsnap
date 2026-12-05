// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `torchsnap-gpui`: the Torchsnap launcher rendered with GPUI instead of a
//! WebView, built to compare memory use with the Tauri build.
//!
//! Environment:
//! - `TORCHSNAP_GPUI_HIDE=close|order-out`: how the launcher hides (see
//!   `shell.rs`), default `close`.
//! - `TORCHSNAP_GPUI_SHOW=1`: show the launcher right after start.
//! - `TORCHSNAP_GPUI_QUERY=<text>`: type `<text>` after start.
//! - `TORCHSNAP_REPO_ROOT`: the repository with the mascot export, by
//!   default the checkout this binary was built from.
//! - `TORCHSNAP_RESOURCE_DIR`: where bundled gadgets are read from (see
//!   `core_setup.rs`).
//! - `TORCHSNAP_GPUI_BACKEND=mock`: search the mock backend instead of
//!   `torchsnap-core`, without control channel.

mod backend;
mod bridge;
mod components;
mod core_setup;
mod hotkey;
mod icons;
mod launcher;
mod mascot;
mod native;
mod placement;
mod results;
#[cfg(test)]
mod screenshot;
mod search_input;
mod shell;
mod slots;
mod theme;

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{ActivationPolicy, App};

use crate::backend::Backend;
use crate::backend::mock::MockBackend;
use crate::icons::HeroIconAssets;
use crate::shell::{HideMode, Shell, Shutdown};

/// The launcher's text font. Its two static instances ship in
/// `assets/fonts/`, made from the repository's `public/fonts/
/// Inter-Variable.woff2` (Inter 4.001, SIL Open Font License 1.1,
/// https://github.com/rsms/inter) with fontTools 4.68's instancer at
/// `wght` 400 and 600, name IDs 16/17 set to `Inter` and the style. GPUI
/// cannot load woff2, and the launcher uses only these two weights.
pub const FONT_FAMILY: &str = "Inter";

/// Key caps use `font-mono`, which is SF Mono in WebKit; Menlo is the
/// monospace face AppKit exposes by name.
pub const MONO_FONT_FAMILY: &str = "Menlo";

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn repo_root() -> PathBuf {
    std::env::var_os("TORCHSNAP_REPO_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate_dir().join("../.."))
}

/// The settings file the Tauri build writes; both builds share it.
fn settings_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("Library/Application Support/app.torchsnap/settings.json")
}

fn load_fonts(dir: &Path, cx: &App) -> Result<(), String> {
    let fonts = ["Inter-Regular.ttf", "Inter-SemiBold.ttf"]
        .iter()
        .map(|name| {
            std::fs::read(dir.join(name))
                .map(Cow::Owned)
                .map_err(|error| format!("read {name}: {error}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    cx.text_system()
        .add_fonts(fonts)
        .map_err(|error| format!("register fonts: {error}"))
}

fn main() {
    let assets_dir = crate_dir().join("assets");
    gpui_platform::application()
        .with_assets(HeroIconAssets::new(assets_dir.clone()))
        .run(move |cx: &mut App| {
            // No Dock icon and no menu bar, like the Tauri build (ADR 0007).
            cx.set_activation_policy(ActivationPolicy::Accessory);
            if let Err(error) = load_fonts(&assets_dir.join("fonts"), cx) {
                eprintln!("torchsnap-gpui: {error}; the system font stands in");
            }
            theme::set_appearance(cx.window_appearance(), cx);
            launcher::bind_keys(cx);

            let use_mock = std::env::var("TORCHSNAP_GPUI_BACKEND").as_deref() == Ok("mock");
            let (backend, on_quit): (Arc<dyn Backend>, Option<Shutdown>) = if use_mock {
                (Arc::new(MockBackend::new(settings_path())), None)
            } else {
                match core_setup::start(&repo_root(), cx) {
                    Ok(core) => (core.backend, Some(core.shutdown)),
                    Err(error) => {
                        eprintln!("torchsnap-gpui: the core did not start: {error:#}");
                        std::process::exit(1);
                    }
                }
            };
            let hide_mode = HideMode::from_env();
            let mut state = Shell::new(
                backend.clone(),
                Arc::new(HeroIconAssets::new(assets_dir.clone())),
                repo_root(),
                hide_mode,
            );
            state.on_quit = on_quit;
            cx.set_global(state);
            shell::prepare_next_mascot(cx);

            // The Tauri build creates its window at start; with `close`
            // hiding the window exists only while shown.
            if hide_mode == HideMode::OrderOut {
                shell::open_window(cx);
            }

            // With the core, the gadget host registers the launcher's
            // shortcut along with the gadgets' (`bridge.rs`).
            if use_mock {
                let shortcut = backend
                    .setting("globalShortcut")
                    .and_then(|value| value.as_str().map(str::to_owned))
                    .unwrap_or_else(|| hotkey::DEFAULT_SHORTCUT.to_owned());
                if let Err(error) = hotkey::register(&shortcut, cx) {
                    eprintln!("torchsnap-gpui: {error}");
                }
            }

            if std::env::var_os("TORCHSNAP_GPUI_SHOW").is_some() {
                show_on_start(cx);
            }
        });
}

/// Shows the launcher once the start-up mascot is decoded, and types
/// `TORCHSNAP_GPUI_QUERY` into it, for screenshots without a key press.
fn show_on_start(cx: &mut App) {
    let query = std::env::var("TORCHSNAP_GPUI_QUERY").ok();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(300))
            .await;
        cx.update(|cx| {
            shell::show(cx);
            if let (Some(query), Some(handle)) = (query, shell::launcher_window(cx)) {
                handle
                    .update(cx, |launcher, window, cx| {
                        launcher.set_query(&query, window, cx)
                    })
                    .ok();
            }
        });
    })
    .detach();
}
