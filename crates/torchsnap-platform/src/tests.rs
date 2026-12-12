// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::error::Error as _;
use std::io;

use super::*;

use crate::error_summary::chain;

#[test]
fn a_failure_keeps_the_os_error_as_its_source() {
    let denied = io::Error::from(io::ErrorKind::PermissionDenied);
    let error = PlatformError::failed("Opener::open_url", denied);
    assert_eq!(error.to_string(), "Opener::open_url failed");
    let source = error.source().expect("the failure has a source");
    let io = source
        .downcast_ref::<io::Error>()
        .expect("the source is the io error itself");
    assert_eq!(io.kind(), io::ErrorKind::PermissionDenied);
}

#[test]
fn the_cause_of_a_failure_comes_out_without_its_operation() {
    let error = PlatformError::failed("Tray::show", "no menu bar");
    assert_eq!(error.into_cause().to_string(), "no menu bar");
}

#[test]
fn an_error_without_a_cause_is_its_own_cause() {
    let error = PlatformError::Unsupported {
        operation: "Bundle::install",
    };
    assert_eq!(
        error.into_cause().to_string(),
        "Bundle::install is not supported on this platform"
    );
}

#[test]
fn a_refused_swap_comes_out_as_its_cause() {
    let not_writable = PlatformError::NotWritable {
        operation: "BundleInstaller::install",
        source: "Permission denied".into(),
    };
    let cannot_swap = PlatformError::CannotSwap {
        operation: "BundleInstaller::install",
        source: "Operation not supported".into(),
    };
    assert_eq!(
        not_writable.to_string(),
        "BundleInstaller::install may not change the app's folder"
    );
    assert_eq!(
        cannot_swap.to_string(),
        "BundleInstaller::install cannot swap two folders on the app's volume"
    );
    assert_eq!(not_writable.into_cause().to_string(), "Permission denied");
    assert_eq!(
        cannot_swap.into_cause().to_string(),
        "Operation not supported"
    );
}

#[test]
fn a_failure_from_a_message_has_that_message_as_its_source() {
    let error = PlatformError::failed("Tray::show", "no menu bar");
    assert_eq!(chain(&error), "Tray::show failed: no menu bar");
}

#[test]
fn the_other_variants_read_as_before() {
    assert_eq!(
        PlatformError::Unsupported {
            operation: "Tray::show"
        }
        .to_string(),
        "Tray::show is not supported on this platform"
    );
    assert_eq!(
        PlatformError::NotMainThread {
            operation: "Tray::show"
        }
        .to_string(),
        "Tray::show must run on the main thread"
    );
}

/// A platform built on top of `unsupported()` keeps every feature off
/// until it names the ones it implements.
#[test]
fn an_unsupported_platform_has_no_feature() {
    assert_eq!(Platform::unsupported().features, Features::NONE);
}

#[test]
fn toggling_dark_mode_writes_the_opposite_of_what_it_reads() {
    let fake = fake::Fake::new();
    let dark_mode = fake.platform().dark_mode;

    dark_mode.toggle().expect("the fake switches");
    assert!(fake.state().dark_mode);
    dark_mode.toggle().expect("the fake switches back");

    assert!(!fake.state().dark_mode);
    assert_eq!(
        fake.calls(),
        [
            "DarkMode::is_enabled",
            "DarkMode::set_enabled true",
            "DarkMode::is_enabled",
            "DarkMode::set_enabled false",
        ]
    );
}

#[test]
fn toggling_dark_mode_writes_nothing_when_the_setting_cannot_be_read() {
    let fake = fake::Fake::new();
    fake.fail("DarkMode::is_enabled");

    let error = fake
        .platform()
        .dark_mode
        .toggle()
        .expect_err("the read fails");

    assert_eq!(error.to_string(), "DarkMode::is_enabled failed");
    assert_eq!(fake.calls(), ["DarkMode::is_enabled"]);
    assert!(!fake.state().dark_mode);
}
