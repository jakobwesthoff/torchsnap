// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
