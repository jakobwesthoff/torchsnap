// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The fake installer moves no files and starts nothing. It records each
//! call and answers with the error a test chose in
//! [`FakeState::bundle_errors`](super::FakeState::bundle_errors), so the
//! update model's failure paths run without a bundle on disk. Its staging
//! root is the bundle's parent.

use std::path::{Path, PathBuf};

use crate::{BundleInstaller, PlatformError, PlatformResult, SignaturePolicy};

use super::Fake;

impl Fake {
    /// Records the call, then fails with the error chosen for `operation`,
    /// if any.
    fn bundle_call(
        &self,
        operation: &'static str,
        detail: impl std::fmt::Display,
    ) -> PlatformResult<()> {
        self.record(operation, detail)?;
        match self.state().bundle_errors.get(operation) {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }
}

impl BundleInstaller for Fake {
    fn locate(&self) -> PlatformResult<PathBuf> {
        self.bundle_call("BundleInstaller::locate", "")?;
        self.state()
            .bundle_path
            .clone()
            .ok_or_else(|| PlatformError::failed("BundleInstaller::locate", "no bundle set"))
    }

    fn staging_root(&self, bundle: &Path) -> PlatformResult<PathBuf> {
        self.bundle_call("BundleInstaller::staging_root", bundle.display())?;
        bundle.parent().map(Path::to_path_buf).ok_or_else(|| {
            PlatformError::failed("BundleInstaller::staging_root", "the bundle has no parent")
        })
    }

    fn verify_staged(&self, staged: &Path, policy: SignaturePolicy) -> PlatformResult<()> {
        self.bundle_call(
            "BundleInstaller::verify_staged",
            format!("{} {policy:?}", staged.display()),
        )
    }

    fn install(
        &self,
        staged: &Path,
        bundle: &Path,
        version: &str,
        policy: SignaturePolicy,
    ) -> PlatformResult<()> {
        self.bundle_call(
            "BundleInstaller::install",
            format!(
                "{} -> {} {version} {policy:?}",
                staged.display(),
                bundle.display()
            ),
        )
    }

    fn relaunch(&self, bundle: &Path) -> PlatformResult<()> {
        self.bundle_call("BundleInstaller::relaunch", bundle.display())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_each_call_with_its_paths() {
        let fake = Fake::new();
        fake.state().bundle_path = Some(PathBuf::from("/Applications/Torchsnap.app"));
        let bundle = fake.platform().bundle;

        let located = bundle.locate().expect("the fake has a bundle");
        let root = bundle.staging_root(&located).expect("the fake has a root");
        let staged = root.join("stage/Torchsnap.app");
        bundle
            .verify_staged(&staged, SignaturePolicy::MatchRunningApp)
            .expect("the fake verifies");
        bundle
            .install(&staged, &located, "0.17.0", SignaturePolicy::AnyValid)
            .expect("the fake installs");
        bundle.relaunch(&located).expect("the fake relaunches");

        assert_eq!(root, Path::new("/Applications"));
        assert_eq!(
            fake.calls(),
            [
                "BundleInstaller::locate",
                "BundleInstaller::staging_root /Applications/Torchsnap.app",
                "BundleInstaller::verify_staged /Applications/stage/Torchsnap.app MatchRunningApp",
                "BundleInstaller::install /Applications/stage/Torchsnap.app -> /Applications/Torchsnap.app 0.17.0 AnyValid",
                "BundleInstaller::relaunch /Applications/Torchsnap.app",
            ]
        );
    }

    #[test]
    fn locate_fails_without_a_bundle() {
        let fake = Fake::new();
        let error = fake.platform().bundle.locate().expect_err("no bundle set");
        assert!(matches!(
            error,
            PlatformError::Failed {
                operation: "BundleInstaller::locate",
                ..
            }
        ));
    }

    #[test]
    fn returns_the_error_a_test_chose_and_still_records_the_call() {
        let fake = Fake::new();
        let kept = PlatformError::NotReplaced {
            operation: "BundleInstaller::install",
            message: "Operation not permitted".into(),
            kept_backup: Some(PathBuf::from(
                "/Applications/Torchsnap (previous version).app",
            )),
        };
        fake.state()
            .bundle_errors
            .insert("BundleInstaller::install", kept.clone());
        fake.state().bundle_errors.insert(
            "BundleInstaller::verify_staged",
            PlatformError::Cancelled {
                operation: "BundleInstaller::verify_staged",
            },
        );
        let bundle = fake.platform().bundle;

        let installed = bundle.install(
            Path::new("/s/T.app"),
            Path::new("/a/T.app"),
            "0.17.0",
            SignaturePolicy::MatchRunningApp,
        );
        let verified =
            bundle.verify_staged(Path::new("/s/T.app"), SignaturePolicy::MatchRunningApp);
        let relaunched = bundle.relaunch(Path::new("/a/T.app"));

        assert_eq!(installed, Err(kept));
        assert!(matches!(verified, Err(PlatformError::Cancelled { .. })));
        assert_eq!(relaunched, Ok(()));
        assert_eq!(fake.calls().len(), 3);
    }

    #[test]
    fn install_errors_read_as_log_lines() {
        let cancelled = PlatformError::Cancelled {
            operation: "BundleInstaller::install",
        };
        let not_replaced = |kept_backup| PlatformError::NotReplaced {
            operation: "BundleInstaller::install",
            message: "Permission denied".into(),
            kept_backup,
        };
        assert_eq!(
            cancelled.to_string(),
            "BundleInstaller::install was cancelled"
        );
        assert_eq!(
            not_replaced(None).to_string(),
            "BundleInstaller::install failed: Permission denied"
        );
        assert_eq!(
            not_replaced(Some(PathBuf::from(
                "/Applications/T (previous version).app"
            )))
            .to_string(),
            "BundleInstaller::install failed: Permission denied; \
             the previous version is kept at /Applications/T (previous version).app"
        );
    }

    #[test]
    fn the_generic_failure_switch_applies_too() {
        let fake = Fake::new();
        fake.fail("BundleInstaller::relaunch");
        let result = fake.platform().bundle.relaunch(Path::new("/a/T.app"));
        assert!(matches!(
            result,
            Err(PlatformError::Failed {
                operation: "BundleInstaller::relaunch",
                ..
            })
        ));
    }

    #[test]
    fn staging_root_fails_for_a_bundle_without_a_parent() {
        let fake = Fake::new();
        let result = fake.platform().bundle.staging_root(Path::new("/"));
        assert!(matches!(
            result,
            Err(PlatformError::Failed {
                operation: "BundleInstaller::staging_root",
                ..
            })
        ));
    }
}
