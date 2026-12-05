// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ControlHost` for core's control server: each call asks the main thread
//! and reaches the launcher through the controls it registered.

use std::path::PathBuf;

use gpui::App;
use torchsnap_core::control::handler::ControlError;
use torchsnap_core::control::host::{BuildInfo, ControlHost, HostInfo, StatusReport, WindowInfo};
use torchsnap_core::control::snapshot::LauncherSnapshot;

use crate::bridge::main_thread::{BridgeError, MainThread};
use crate::shell::registry::{self, LauncherControl};
use crate::tray::TrayId;

pub struct GpuiControl {
    main_thread: MainThread,
    socket: PathBuf,
    data_dir: PathBuf,
    tray_id: TrayId,
}

impl GpuiControl {
    pub fn new(main_thread: MainThread, data_dir: PathBuf, tray_id: TrayId) -> Self {
        Self {
            main_thread,
            socket: data_dir.join("control.sock"),
            data_dir,
            tray_id,
        }
    }

    /// Runs `f` with the launcher's controls on the main thread.
    fn with_launcher<T: Send + 'static>(
        &self,
        f: impl FnOnce(LauncherControl, &mut App) -> T + Send + 'static,
    ) -> Result<T, ControlError> {
        self.main_thread
            .ask(move |cx| registry::launcher_control(cx).map(|launcher| f(launcher, cx)))
            .map_err(control_error)?
            .ok_or_else(|| ControlError::Internal {
                message: "the launcher is not registered".into(),
            })
    }
}

fn control_error(error: BridgeError) -> ControlError {
    match error {
        BridgeError::Timeout => ControlError::Unanswered {
            message: "the launcher did not answer in time".into(),
        },
        BridgeError::ShuttingDown | BridgeError::OnMainThread | BridgeError::TaskFailed => {
            ControlError::Internal {
                message: error.to_string(),
            }
        }
    }
}

impl ControlHost for GpuiControl {
    fn socket_path(&self) -> PathBuf {
        self.socket.clone()
    }

    fn status(&self) -> Result<StatusReport, ControlError> {
        self.with_launcher(|launcher, cx| (launcher.status)(cx))
    }

    fn show(&self) -> Result<(), ControlError> {
        self.with_launcher(|launcher, cx| (launcher.show)(cx))
    }

    fn hide(&self) -> Result<(), ControlError> {
        self.with_launcher(|launcher, cx| (launcher.hide)(cx))
    }

    fn toggle(&self) -> Result<(), ControlError> {
        self.with_launcher(|launcher, cx| (launcher.toggle)(cx))
    }

    fn dismiss(&self) -> Result<(), ControlError> {
        self.with_launcher(|launcher, cx| (launcher.dismiss)(cx))
    }

    fn set_query(&self, text: &str) -> Result<(), ControlError> {
        let text = text.to_owned();
        self.with_launcher(move |launcher, cx| (launcher.set_query)(text, cx))
    }

    fn snapshot(&self) -> Result<LauncherSnapshot, ControlError> {
        self.with_launcher(|launcher, cx| (launcher.snapshot)(cx))
    }

    // TODO: list the registry's windows (`registry::list`) and add
    // `window.open`, `window.close`, `window.snapshot` (F9a).
    fn windows(&self) -> Vec<WindowInfo> {
        Vec::new()
    }

    fn info(&self) -> Result<HostInfo, ControlError> {
        Ok(HostInfo {
            build: BuildInfo {
                version: env!("CARGO_PKG_VERSION"),
                git_hash: "gpui",
            },
            data_dir: self.data_dir.clone(),
            tray_id: self.tray_id.get(),
            display: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::tray::tray_id;

    fn control(cx: &mut TestAppContext) -> (GpuiControl, crate::tray::TrayId) {
        cx.update(|cx| {
            let tray_id = tray_id(cx);
            let control = GpuiControl::new(
                MainThread::start(cx),
                PathBuf::from("/data"),
                tray_id.clone(),
            );
            (control, tray_id)
        })
    }

    #[gpui::test]
    fn info_has_no_tray_id_before_the_tray_is_shown(cx: &mut TestAppContext) {
        let (control, _) = control(cx);
        assert_eq!(control.info().expect("info answers").tray_id, None);
    }

    #[gpui::test]
    fn info_reports_the_id_of_the_shown_tray(cx: &mut TestAppContext) {
        let (control, tray_id) = control(cx);
        tray_id.set(Some("tray-7".into()));
        assert_eq!(
            control.info().expect("info answers").tray_id.as_deref(),
            Some("tray-7")
        );
    }
}
