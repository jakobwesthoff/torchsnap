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
            Some(make) => Err((make.0)()),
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

    fn volume_is_read_only(&self, bundle: &Path) -> PlatformResult<bool> {
        self.bundle_call("BundleInstaller::volume_is_read_only", bundle.display())?;
        Ok(self
            .state()
            .read_only_volumes
            .iter()
            .any(|mount| bundle.starts_with(mount)))
    }

    fn volume_is_disk_image(&self, bundle: &Path) -> PlatformResult<bool> {
        self.bundle_call("BundleInstaller::volume_is_disk_image", bundle.display())?;
        Ok(self
            .state()
            .disk_image_volumes
            .iter()
            .any(|mount| bundle.starts_with(mount)))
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
    fn a_bundle_below_a_read_only_mount_is_on_a_read_only_volume() {
        let fake = Fake::new();
        fake.state().read_only_volumes = vec![PathBuf::from("/Volumes/Torchsnap")];
        let bundle = fake.platform().bundle;

        let image = bundle.volume_is_read_only(Path::new("/Volumes/Torchsnap/Torchsnap.app"));
        let drive =
            bundle.volume_is_read_only(Path::new("/Volumes/SSD/Applications/Torchsnap.app"));

        assert!(image.expect("the fake answers"));
        assert!(!drive.expect("the fake answers"));
        assert_eq!(
            fake.calls(),
            [
                "BundleInstaller::volume_is_read_only /Volumes/Torchsnap/Torchsnap.app",
                "BundleInstaller::volume_is_read_only /Volumes/SSD/Applications/Torchsnap.app",
            ]
        );
    }

    #[test]
    fn a_bundle_below_a_disk_image_mount_is_on_a_disk_image() {
        let fake = Fake::new();
        fake.state().disk_image_volumes = vec![PathBuf::from("/Volumes/Torchsnap")];
        let bundle = fake.platform().bundle;

        let image = bundle.volume_is_disk_image(Path::new("/Volumes/Torchsnap/Torchsnap.app"));
        let share = bundle.volume_is_disk_image(Path::new("/Volumes/media/Torchsnap.app"));

        assert!(image.expect("the fake answers"));
        assert!(!share.expect("the fake answers"));
        assert_eq!(
            fake.calls(),
            [
                "BundleInstaller::volume_is_disk_image /Volumes/Torchsnap/Torchsnap.app",
                "BundleInstaller::volume_is_disk_image /Volumes/media/Torchsnap.app",
            ]
        );
    }

    #[test]
    fn the_disk_image_probe_fails_when_a_test_chose_it() {
        let fake = Fake::new();
        fake.fail("BundleInstaller::volume_is_disk_image");
        let result = fake
            .platform()
            .bundle
            .volume_is_disk_image(Path::new("/Volumes/Torchsnap/Torchsnap.app"));
        assert!(matches!(
            result,
            Err(PlatformError::Failed {
                operation: "BundleInstaller::volume_is_disk_image",
                ..
            })
        ));
    }

    #[test]
    fn a_mount_point_is_matched_by_whole_path_components() {
        let fake = Fake::new();
        fake.state().read_only_volumes = vec![PathBuf::from("/Volumes/Torch")];
        let read_only = fake
            .platform()
            .bundle
            .volume_is_read_only(Path::new("/Volumes/Torchsnap/Torchsnap.app"))
            .expect("the fake answers");
        assert!(!read_only, "/Volumes/Torchsnap is another volume");
    }

    #[test]
    fn the_volume_probe_fails_when_a_test_chose_it() {
        let fake = Fake::new();
        fake.fail("BundleInstaller::volume_is_read_only");
        let result = fake
            .platform()
            .bundle
            .volume_is_read_only(Path::new("/Applications/Torchsnap.app"));
        assert!(matches!(
            result,
            Err(PlatformError::Failed {
                operation: "BundleInstaller::volume_is_read_only",
                ..
            })
        ));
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

    fn kept_by_a_refused_swap() -> PlatformError {
        PlatformError::NotReplaced {
            operation: "BundleInstaller::install",
            source: "Operation not permitted".into(),
            kept_backup: Some(PathBuf::from(
                "/Applications/Torchsnap (previous version).app",
            )),
        }
    }

    #[test]
    fn returns_the_error_a_test_chose_and_still_records_the_call() {
        let fake = Fake::new();
        fake.fail_bundle("BundleInstaller::install", kept_by_a_refused_swap);
        fake.fail_bundle("BundleInstaller::verify_staged", || {
            PlatformError::Cancelled {
                operation: "BundleInstaller::verify_staged",
            }
        });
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

        assert!(matches!(
            installed,
            Err(PlatformError::NotReplaced {
                kept_backup: Some(_),
                ..
            })
        ));
        assert!(matches!(verified, Err(PlatformError::Cancelled { .. })));
        assert!(relaunched.is_ok());
        assert_eq!(fake.calls().len(), 3);
    }

    #[test]
    fn a_failing_operation_builds_a_new_error_for_each_call() {
        let fake = Fake::new();
        fake.fail_bundle("BundleInstaller::install", kept_by_a_refused_swap);
        let bundle = fake.platform().bundle;
        let call = || {
            bundle
                .install(
                    Path::new("/s/T.app"),
                    Path::new("/a/T.app"),
                    "0.17.0",
                    SignaturePolicy::MatchRunningApp,
                )
                .expect_err("the test chose to fail it")
        };

        let (first, second) = (call(), call());

        assert_eq!(first.to_string(), second.to_string());
        assert!(matches!(first, PlatformError::NotReplaced { .. }));
        assert!(matches!(second, PlatformError::NotReplaced { .. }));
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
