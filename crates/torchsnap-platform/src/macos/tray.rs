// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The status item over the `tray-icon` and `muda` crates, the code the
//! Tauri build ran. Both are plain AppKit wrappers without a run loop, so
//! they work under GPUI's `NSApplication` as long as they are built and
//! touched on the main thread.

use std::cell::RefCell;
use std::sync::Arc;

use muda::accelerator::Accelerator;
use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use objc2::MainThreadMarker;
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use anyhow::Context as _;

use crate::{PlatformError, PlatformResult, Tray, TrayEvent, TrayMenuItem};

const TOOLTIP: &str = "Torchsnap";

/// One row of the menu as shown. `muda` has no hidden state for an item,
/// so a hidden row stays in this list and is left out when the menu is
/// built again.
enum Entry {
    Item { item: MenuItem, visible: bool },
    Separator,
}

struct Shown {
    icon: TrayIcon,
    entries: Vec<Entry>,
}

pub struct MacTray {
    /// Proves the main thread for the AppKit objects held in `shown`.
    _main_thread: MainThreadMarker,
    shown: RefCell<Option<Shown>>,
}

impl MacTray {
    /// Routes menu choices and left clicks to `on_event`. Both crates keep
    /// one process-wide handler and ignore a second one, so only one
    /// `MacTray` may exist.
    ///
    /// The handlers run inside an AppKit callback on the main thread, so
    /// `on_event` must only queue the work.
    pub fn new(
        main_thread: MainThreadMarker,
        on_event: Arc<dyn Fn(TrayEvent) + Send + Sync>,
    ) -> Self {
        let on_menu = on_event.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            on_menu(TrayEvent::MenuItem {
                id: event.id.0.clone(),
            });
        }));
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            // The button-up half of a left click toggles; the button-down
            // half and right clicks (which open the menu) do not.
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                on_event(TrayEvent::LeftClick);
            }
        }));
        Self {
            _main_thread: main_thread,
            shown: RefCell::new(None),
        }
    }
}

/// Decodes a PNG into the RGBA bytes `tray-icon` takes. It has no decoder
/// of its own.
fn decode_icon(png: &[u8]) -> anyhow::Result<Icon> {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .context("decode the PNG")?
        .into_rgba8();
    let (width, height) = image.dimensions();
    Icon::from_rgba(image.into_raw(), width, height).context("build the icon from its pixels")
}

fn build_entry(item: &TrayMenuItem) -> anyhow::Result<Entry> {
    match item {
        TrayMenuItem::Separator => Ok(Entry::Separator),
        TrayMenuItem::Item {
            id,
            label,
            accelerator,
        } => {
            let accelerator = accelerator
                .as_deref()
                .map(str::parse::<Accelerator>)
                .transpose()
                .with_context(|| format!("parse the accelerator of {id}"))?;
            Ok(Entry::Item {
                item: MenuItem::with_id(id.as_str(), label, true, accelerator),
                visible: true,
            })
        }
    }
}

fn build_menu(entries: &[Entry]) -> anyhow::Result<Menu> {
    let menu = Menu::new();
    for entry in entries {
        match entry {
            Entry::Item {
                item,
                visible: true,
            } => {
                menu.append(item).context("append a menu item")?;
            }
            Entry::Item { visible: false, .. } => {}
            Entry::Separator => {
                menu.append(&PredefinedMenuItem::separator())
                    .context("append a separator")?;
            }
        }
    }
    Ok(menu)
}

impl MacTray {
    /// Runs `f` on the shown status item, or fails when `show` has not run.
    fn with_shown(
        &self,
        operation: &'static str,
        f: impl FnOnce(&mut Shown) -> anyhow::Result<()>,
    ) -> PlatformResult<()> {
        let mut shown = self.shown.borrow_mut();
        let shown = shown
            .as_mut()
            .ok_or_else(|| PlatformError::failed(operation, "the tray is not shown"))?;
        f(shown).map_err(|source| PlatformError::failed(operation, source))
    }

    fn show_icon(&self, icon_png: &[u8], menu: &[TrayMenuItem]) -> anyhow::Result<()> {
        let entries = menu
            .iter()
            .map(build_entry)
            .collect::<anyhow::Result<Vec<_>>>()
            .context("build the menu entries")?;
        let native_menu = build_menu(&entries).context("build the menu")?;
        let icon = decode_icon(icon_png).context("decode the icon")?;
        let tray_icon = TrayIconBuilder::new()
            .with_icon(icon)
            // A template image is tinted by the menu bar for light, dark
            // and highlighted states.
            .with_icon_as_template(true)
            .with_tooltip(TOOLTIP)
            .with_menu(Box::new(native_menu))
            // A left click toggles the launcher; only a right click opens
            // the menu.
            .with_menu_on_left_click(false)
            .build()
            .context("create the status item")?;
        // Replacing the value drops an earlier `TrayIcon`, which removes
        // its status item.
        *self.shown.borrow_mut() = Some(Shown {
            icon: tray_icon,
            entries,
        });
        Ok(())
    }
}

impl Tray for MacTray {
    fn show(&self, icon_png: &[u8], menu: Vec<TrayMenuItem>) -> PlatformResult<()> {
        self.show_icon(icon_png, &menu)
            .map_err(|source| PlatformError::failed("Tray::show", source))
    }

    fn set_label(&self, id: &str, label: &str) -> PlatformResult<()> {
        self.with_shown("Tray::set_label", |shown| {
            let item = shown
                .entries
                .iter()
                .find_map(|entry| match entry {
                    Entry::Item { item, .. } if item.id().0 == id => Some(item),
                    _ => None,
                })
                .with_context(|| format!("find the menu item {id}"))?;
            item.set_text(label);
            Ok(())
        })
    }

    fn set_visible(&self, id: &str, visible: bool) -> PlatformResult<()> {
        self.with_shown("Tray::set_visible", |shown| {
            let slot = shown
                .entries
                .iter_mut()
                .find_map(|entry| match entry {
                    Entry::Item { item, visible } if item.id().0 == id => Some(visible),
                    _ => None,
                })
                .with_context(|| format!("find the menu item {id}"))?;
            if *slot == visible {
                return Ok(());
            }
            *slot = visible;
            let menu = build_menu(&shown.entries).context("rebuild the menu")?;
            shown.icon.set_menu(Some(Box::new(menu)));
            Ok(())
        })
    }

    fn id(&self) -> Option<String> {
        self.shown
            .borrow()
            .as_ref()
            .map(|shown| shown.icon.id().0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &[u8] = include_bytes!("../../../../assets/tray-icon/tray-icon-template.png");

    #[test]
    fn decodes_the_template_icon() {
        assert!(decode_icon(TEMPLATE).is_ok());
    }

    #[test]
    fn refuses_bytes_that_are_not_a_png() {
        let error = decode_icon(b"not a png").expect_err("the bytes are no PNG");
        let text = format!("{error:#}");
        assert!(
            text.starts_with("decode the PNG: "),
            "the step comes first, then the decoder's reason: {text}"
        );
    }

    #[test]
    fn a_menu_entry_names_the_item_whose_accelerator_is_malformed() {
        let item = TrayMenuItem::Item {
            id: "quit".into(),
            label: "Quit".into(),
            accelerator: Some("Nonsense+++".into()),
        };
        let error = build_entry(&item)
            .err()
            .expect("the accelerator does not parse");
        assert!(
            format!("{error:#}").starts_with("parse the accelerator of quit: "),
            "{error:#}"
        );
    }

    #[test]
    fn the_quit_accelerator_parses() {
        assert!("CmdOrCtrl+Q".parse::<Accelerator>().is_ok());
        assert!("Nonsense+++".parse::<Accelerator>().is_err());
    }
}
