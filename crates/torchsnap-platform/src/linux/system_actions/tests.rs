// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use ashpd::zbus;

use super::*;

/// What a call of a method answers with the D-Bus error `name`.
fn method_error(name: &str) -> zbus::Error {
    let call = zbus::message::Message::method_call("/", "Reboot")
        .expect("a method call")
        .build(&())
        .expect("a message");
    let name = zbus::names::OwnedErrorName::try_from(name).expect("an error name");
    zbus::Error::MethodError(name, None, call)
}

#[test]
fn a_cancelled_dialog_of_the_desktop_is_no_error() {
    assert!(cancelled_is_done(method_error(CANCELLED)).is_ok());
}

#[test]
fn every_other_error_of_a_method_stays_one() {
    let refused = method_error("org.freedesktop.DBus.Error.AccessDenied");
    assert!(cancelled_is_done(refused).is_err());
}

#[test]
fn a_command_without_a_way_answers_unsupported() {
    let actions = LinuxSystemActions {
        session_bus: None,
        calls: SystemCalls::default(),
    };

    let error = actions.restart().expect_err("no way to restart");

    assert!(
        matches!(
            error,
            PlatformError::Unsupported {
                operation: "UserSession::restart"
            }
        ),
        "{error}"
    );
}
