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
mod tests {
    use super::*;
    use crate::control::host::testing::MockControlHost;

    #[test]
    fn info_identifies_the_process_and_build() {
        let info = serde_json::to_value(app_info(&MockControlHost::default()).expect("info"))
            .expect("serializes");

        assert_eq!(info["pid"], serde_json::json!(std::process::id()));
        assert_eq!(info["version"], "1.2.3");
        assert_eq!(info["gitHash"], "abc1234");
    }

    #[test]
    fn info_names_the_data_folder_and_the_hosts_socket() {
        let info = app_info(&MockControlHost::default()).expect("info");

        assert_eq!(info.data_dir, PathBuf::from("/data"));
        assert_eq!(info.socket_path, PathBuf::from("/data/control.sock"));
    }

    #[test]
    fn info_reports_the_tray_id_and_no_display() {
        let info = serde_json::to_value(app_info(&MockControlHost::default()).expect("info"))
            .expect("serializes");

        assert_eq!(info["trayId"], "77-1");
        assert_eq!(info["display"], serde_json::Value::Null);
    }

    #[test]
    fn a_host_error_fails_the_method() {
        let host = MockControlHost::default();
        *host.fail_with.lock().expect("not poisoned") = Some(|| ControlError::Internal {
            message: "resolve app data dir".to_string(),
        });

        assert_eq!(
            InfoHandler
                .handle(Value::Null, &host)
                .expect_err("host fails")
                .code(),
            -3
        );
    }
}
