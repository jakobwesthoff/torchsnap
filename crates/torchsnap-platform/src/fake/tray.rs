// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{PlatformResult, Tray, TrayMenuItem};

use super::Fake;

/// The id the fake status item has once shown.
const FAKE_TRAY_ID: &str = "fake-tray";

impl Tray for Fake {
    fn show(&self, _icon_png: &[u8], menu: Vec<TrayMenuItem>) -> PlatformResult<()> {
        self.record("Tray::show", menu.len())?;
        let mut state = self.state();
        state.tray_menu = menu;
        state.tray_id = Some(FAKE_TRAY_ID.to_owned());
        Ok(())
    }
    fn set_label(&self, id: &str, label: &str) -> PlatformResult<()> {
        self.record("Tray::set_label", format!("{id}={label}"))?;
        for item in &mut self.state().tray_menu {
            if let TrayMenuItem::Item {
                id: item_id,
                label: item_label,
                ..
            } = item
                && item_id == id
            {
                *item_label = label.to_owned();
            }
        }
        Ok(())
    }
    fn set_visible(&self, id: &str, visible: bool) -> PlatformResult<()> {
        self.record("Tray::set_visible", format!("{id}={visible}"))?;
        let mut state = self.state();
        if visible {
            state.hidden_tray_items.remove(id);
        } else {
            state.hidden_tray_items.insert(id.to_owned());
        }
        Ok(())
    }
    fn id(&self) -> Option<String> {
        self.state().tray_id.clone()
    }
}
