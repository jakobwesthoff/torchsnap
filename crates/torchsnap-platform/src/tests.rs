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
    let error = PlatformError::Cancelled {
        operation: "Bundle::install",
    };
    assert_eq!(
        error.into_cause().to_string(),
        "Bundle::install was cancelled"
    );
}

#[test]
fn a_failure_from_a_message_has_that_message_as_its_source() {
    let error = PlatformError::failed("Tray::show", "no menu bar");
    assert_eq!(chain(&error), "Tray::show failed: no menu bar");
}

#[test]
fn a_failed_swap_names_where_the_previous_version_is_kept() {
    let kept = PlatformError::NotReplaced {
        operation: "BundleInstaller::install",
        source: "Permission denied".into(),
        kept_backup: Some(PathBuf::from("/Applications/T (previous version).app")),
    };
    assert_eq!(
        kept.to_string(),
        "BundleInstaller::install failed, the previous version is kept at \
             /Applications/T (previous version).app"
    );
    assert_eq!(
        chain(&kept).rsplit_once(": ").map(|(_, root)| root),
        Some("Permission denied")
    );
}

#[test]
fn a_failed_swap_without_a_backup_names_only_the_operation() {
    let not_replaced = PlatformError::NotReplaced {
        operation: "BundleInstaller::install",
        source: "Permission denied".into(),
        kept_backup: None,
    };
    assert_eq!(not_replaced.to_string(), "BundleInstaller::install failed");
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
    assert_eq!(
        PlatformError::Cancelled {
            operation: "BundleInstaller::install"
        }
        .to_string(),
        "BundleInstaller::install was cancelled"
    );
}
