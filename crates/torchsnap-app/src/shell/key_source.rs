// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The shortcut recorder's key source over the platform services.

use std::rc::Rc;
use std::sync::Arc;
use torchsnap_base::error::Chain;

#[cfg(target_os = "macos")]
use torchsnap_platform::macos::key_capture::accelerator_name;
use torchsnap_platform::{Hotkeys, KeyCapture};
use torchsnap_ui::controls::shortcut_recorder::KeySource;

use crate::ports::shortcuts::ShortcutsPort;

/// Joins the two platform services a recording uses. A recording is
/// bracketed by `pause_hotkeys` and `resume_hotkeys`, so those also start and
/// stop the key capture. The shortcuts port is how a shortcut the OS refuses
/// when the recording ends reaches Settings: the host registers the
/// shortcuts again and shows the refusal.
pub struct PlatformKeySource {
    capture: Rc<dyn KeyCapture>,
    hotkeys: Rc<dyn Hotkeys>,
    shortcuts: Arc<dyn ShortcutsPort>,
}

impl PlatformKeySource {
    pub fn new(
        capture: Rc<dyn KeyCapture>,
        hotkeys: Rc<dyn Hotkeys>,
        shortcuts: Arc<dyn ShortcutsPort>,
    ) -> Self {
        Self {
            capture,
            hotkeys,
            shortcuts,
        }
    }
}

impl KeySource for PlatformKeySource {
    fn physical_code(&self) -> Option<u16> {
        self.capture.current_key().map(|key| key.0)
    }

    fn physical_name(&self) -> Option<&'static str> {
        self.capture.current_key().and_then(accelerator_name)
    }

    /// A failure is logged and the recording goes on: the recorder still
    /// works for every combination that no registered shortcut owns.
    fn pause_hotkeys(&self) {
        if let Err(error) = self.hotkeys.pause() {
            log::warn!(
                "cannot pause the global shortcuts while recording: {}",
                Chain(&error)
            );
        }
        if let Err(error) = self.capture.begin() {
            log::warn!(
                "cannot capture physical key codes while recording: {}",
                Chain(&error)
            );
        }
    }

    /// The shortcuts come back even if the capture was never started, so a
    /// recording never leaves the launcher shortcut dead.
    ///
    /// Settings does not read the refusals from here. Asking the host to
    /// register again makes its next round the one that reports them, and
    /// that round's refusals are what the rows show. The round also
    /// clears the row of a key an earlier round refused and this resume
    /// registered. The log lines below name the reason for the console.
    fn resume_hotkeys(&self) {
        self.capture.end();
        match self.hotkeys.resume() {
            Ok(resumed) if resumed.refused.is_empty() && resumed.recovered.is_empty() => {}
            Ok(resumed) => {
                for (key, error) in &resumed.refused {
                    log::warn!(
                        "cannot register the global shortcut {key} after recording: {}",
                        Chain(error)
                    );
                }
                self.shortcuts.reregister();
            }
            Err(error) => {
                log::warn!(
                    "cannot resume the global shortcuts after recording: {}",
                    Chain(&error)
                );
                self.shortcuts.reregister();
            }
        }
    }
}

/// Off macOS the key capture reports no key at all (`Unsupported` in
/// torchsnap-platform), so no physical code ever needs a name here.
// TODO: name the physical keys of a Linux key capture, see
// 01M7H1W2BGH7N08DN985Q25S4Y-build-the-gpui-app-on-linux.md.
#[cfg(not(target_os = "macos"))]
fn accelerator_name(_code: torchsnap_platform::KeyCode) -> Option<&'static str> {
    None
}

#[cfg(test)]
#[path = "key_source_tests.rs"]
mod tests;
