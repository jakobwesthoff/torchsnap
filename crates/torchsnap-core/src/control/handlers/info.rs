// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Info Handler
//
// Identifies the running app: process, build, where its data
// and control socket live, the tray icon's id and, on Linux,
// the display it is connected to. A client that runs several
// instances side by side (a desktop session and a headless
// one, each with its own data folder) tells them apart by
// these values.
// =========================================================

use std::path::PathBuf;

use serde::Serialize;
use serde_json::Value;

use crate::control::handler::{ControlError, Handler};
use crate::control::host::{BuildInfo, ControlHost, DisplayInfo};

pub struct InfoHandler;

impl Handler for InfoHandler {
    fn handle(&self, _params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        let info = app_info(host)?;
        Ok(serde_json::to_value(info).expect("app info serializes"))
    }
}

/// The `info` answer.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    pid: u32,
    #[serde(flatten)]
    build: BuildInfo,
    data_dir: PathBuf,
    socket_path: PathBuf,
    tray_id: Option<String>,
    display: Option<DisplayInfo>,
}

fn app_info(host: &dyn ControlHost) -> Result<AppInfo, ControlError> {
    let info = host.info()?;
    Ok(AppInfo {
        pid: std::process::id(),
        build: info.build,
        data_dir: info.data_dir,
        socket_path: host.socket_path(),
        tray_id: info.tray_id,
        display: info.display,
    })
}

#[cfg(test)]
#[path = "info_tests.rs"]
mod tests;
