// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Status Handler
//
// Reports the launcher state the host knows without a frontend
// round trip: whether the launcher is visible and focused, whether it
// can be driven, and where it was placed. Query text and the selected
// result need `snapshot`.
// =========================================================

use serde_json::Value;

use crate::control::handler::{ControlError, Handler};
use crate::control::host::ControlHost;

pub struct StatusHandler;

impl Handler for StatusHandler {
    fn handle(&self, _params: Value, host: &dyn ControlHost) -> Result<Value, ControlError> {
        let report = host.status()?;
        Ok(serde_json::to_value(report).expect("a status report serializes"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::host::testing::MockControlHost;
    use crate::control::host::{StatusReport, TargetMonitor};

    #[test]
    fn status_field_names() {
        let host = MockControlHost::default();
        *host.status.lock().expect("not poisoned") = Some(StatusReport {
            visible: true,
            focused: false,
            ready: true,
            target_monitor: None,
        });

        assert_eq!(
            StatusHandler.handle(Value::Null, &host).expect("answers"),
            serde_json::json!({
                "visible": true,
                "focused": false,
                "ready": true,
                "targetMonitor": null,
            })
        );
    }

    #[test]
    fn status_carries_the_target_monitor() {
        let host = MockControlHost::default();
        *host.status.lock().expect("not poisoned") = Some(StatusReport {
            visible: true,
            focused: true,
            ready: true,
            target_monitor: Some(TargetMonitor {
                name: Some("Built-in Retina Display".into()),
                x: 0.0,
                y: 0.0,
                width: 1512.0,
                height: 982.0,
                scale_factor: 2.0,
            }),
        });

        let answer = StatusHandler.handle(Value::Null, &host).expect("answers");

        assert_eq!(
            answer["targetMonitor"],
            serde_json::json!({
                "name": "Built-in Retina Display",
                "x": 0.0,
                "y": 0.0,
                "width": 1512.0,
                "height": 982.0,
                "scaleFactor": 2.0,
            })
        );
    }

    #[test]
    fn a_host_error_fails_the_method() {
        let host = MockControlHost::default();
        *host.fail_with.lock().expect("not poisoned") = Some(|| ControlError::Internal {
            message: "dispatch to main thread".to_string(),
        });

        let error = StatusHandler
            .handle(Value::Null, &host)
            .expect_err("host fails");

        assert_eq!(error.code(), -3);
    }
}
