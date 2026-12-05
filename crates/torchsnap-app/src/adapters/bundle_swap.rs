// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Core's `BundleSwap` over the platform's `BundleInstaller`.
//!
//! The two traits have the same five operations. What differs is the
//! error: the platform reports what the operating system did, the engine
//! needs to know which step of the install failed. The mapping here keeps
//! `kept_backup` intact, because the engine decides from it whether its
//! staging directory may be deleted. A refused swap hands on the
//! platform error's own cause, so the window's detail names the cause and
//! not the operation; any other platform failure is handed on whole, so
//! its operation stays in the detail.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use torchsnap_core::error::Chain;
use torchsnap_core::updates::backend::{BundleSwap, SignaturePolicy as CorePolicy, SwapError};
use torchsnap_platform::{BundleInstaller, PlatformError, SignaturePolicy};

/// The running executable, which `SwapError::NotInBundle` names. An
/// empty path stands in when the OS cannot say, and the reason is logged.
fn running_executable() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|error| {
        log::warn!("the running executable is unknown: {error}");
        PathBuf::new()
    })
}

pub struct PlatformBundleSwap {
    installer: Arc<dyn BundleInstaller>,
    /// The running executable, named in [`SwapError::NotInBundle`].
    executable: Box<dyn Fn() -> PathBuf + Send + Sync>,
}

impl PlatformBundleSwap {
    pub fn new(installer: Arc<dyn BundleInstaller>) -> Self {
        Self::with_executable(installer, running_executable)
    }

    /// A swap that names `executable` instead of the running one, for
    /// tests.
    pub fn with_executable(
        installer: Arc<dyn BundleInstaller>,
        executable: impl Fn() -> PathBuf + Send + Sync + 'static,
    ) -> Self {
        Self {
            installer,
            executable: Box::new(executable),
        }
    }
}

/// The two crates define the policy once each, as neither may import the
/// other's.
fn platform_policy(policy: CorePolicy) -> SignaturePolicy {
    match policy {
        CorePolicy::MatchRunningApp => SignaturePolicy::MatchRunningApp,
        CorePolicy::AnyValid => SignaturePolicy::AnyValid,
    }
}

impl BundleSwap for PlatformBundleSwap {
    fn locate(&self) -> Result<PathBuf, SwapError> {
        // The platform's reason (a path that is no bundle, an unreadable
        // executable) is for the log; the window only needs to know the
        // copy is not an installed app.
        self.installer.locate().map_err(|error| {
            log::debug!("the running copy is not in a bundle: {}", Chain(&error));
            SwapError::NotInBundle((self.executable)())
        })
    }

    fn staging_root(&self, bundle: &Path) -> Result<PathBuf, SwapError> {
        self.installer
            .staging_root(bundle)
            .map_err(|error| SwapError::NoStagingRoot(Box::new(error)))
    }

    fn volume_is_read_only(&self, bundle: &Path) -> Result<bool, SwapError> {
        self.installer
            .volume_is_read_only(bundle)
            .map_err(|error| SwapError::Volume(Box::new(error)))
    }

    fn volume_is_disk_image(&self, bundle: &Path) -> Result<bool, SwapError> {
        self.installer
            .volume_is_disk_image(bundle)
            .map_err(|error| SwapError::Volume(Box::new(error)))
    }

    fn verify_staged(&self, staged: &Path, policy: CorePolicy) -> Result<(), SwapError> {
        self.installer
            .verify_staged(staged, platform_policy(policy))
            .map_err(|error| SwapError::InvalidCodeSignature(Box::new(error)))
    }

    fn install(
        &self,
        staged: &Path,
        bundle: &Path,
        version: &str,
        policy: CorePolicy,
    ) -> Result<(), SwapError> {
        self.installer
            .install(staged, bundle, version, platform_policy(policy))
            .map_err(|error| match error {
                PlatformError::Cancelled { .. } => SwapError::AuthorizationCancelled,
                PlatformError::NotReplaced {
                    source,
                    kept_backup,
                    ..
                } => SwapError::Replace {
                    source,
                    kept_backup,
                },
                other => SwapError::Replace {
                    source: Box::new(other),
                    kept_backup: None,
                },
            })
    }

    fn relaunch(&self, bundle: &Path) -> Result<(), SwapError> {
        self.installer
            .relaunch(bundle)
            .map_err(|error| SwapError::Relaunch(Box::new(error)))
    }
}

#[cfg(test)]
mod tests {
    use torchsnap_core::error::{Chain, find_source};
    use torchsnap_platform::fake::Fake;

    use super::*;

    const BUNDLE: &str = "/Applications/Torchsnap.app";
    const STRICT: CorePolicy = CorePolicy::MatchRunningApp;
    const VERSION: &str = "0.17.0";
    const EXECUTABLE: &str = "/work/target/debug/torchsnap";

    fn swap_over(fake: &Fake) -> PlatformBundleSwap {
        fake.state().bundle_path = Some(PathBuf::from(BUNDLE));
        PlatformBundleSwap::with_executable(fake.platform().bundle, || PathBuf::from(EXECUTABLE))
    }

    fn fail(
        fake: &Fake,
        operation: &'static str,
        make: impl Fn() -> PlatformError + Send + 'static,
    ) {
        fake.fail_bundle(operation, make);
    }

    fn not_replaced(kept_backup: Option<&str>) -> PlatformError {
        PlatformError::NotReplaced {
            operation: "BundleInstaller::install",
            source: "Operation not permitted".into(),
            kept_backup: kept_backup.map(PathBuf::from),
        }
    }

    #[test]
    fn locate_returns_the_bundle_of_the_platform() {
        let fake = Fake::new();
        assert_eq!(
            swap_over(&fake)
                .locate()
                .expect("the platform's answer passes through"),
            PathBuf::from(BUNDLE)
        );
    }

    #[test]
    fn a_failed_locate_logs_why_the_copy_is_not_in_a_bundle() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        fail(&fake, "BundleInstaller::locate", || {
            PlatformError::failed("BundleInstaller::locate", "not inside an app bundle")
        });

        let records = crate::test_support::log_capture::logged_during(|| {
            swap.locate().expect_err("fails");
        });

        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(
            records[0].message,
            "the running copy is not in a bundle: \
             BundleInstaller::locate failed: not inside an app bundle"
        );
    }

    #[test]
    fn a_failed_locate_names_the_running_executable() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        fail(&fake, "BundleInstaller::locate", || {
            PlatformError::failed("BundleInstaller::locate", "not inside an app bundle")
        });
        let error = swap.locate().expect_err("fails");
        assert!(
            matches!(&error, SwapError::NotInBundle(path) if path == Path::new(EXECUTABLE)),
            "{error:?}"
        );
    }

    #[test]
    fn a_failed_staging_root_is_no_staging_root() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        assert_eq!(
            swap.staging_root(Path::new(BUNDLE)).expect("succeeds"),
            PathBuf::from("/Applications")
        );

        fail(&fake, "BundleInstaller::staging_root", || {
            PlatformError::failed("BundleInstaller::staging_root", "no volume match")
        });
        let error = swap.staging_root(Path::new(BUNDLE)).expect_err("fails");
        assert!(matches!(error, SwapError::NoStagingRoot(_)), "{error:?}");
        assert_eq!(
            Chain(&error).to_string(),
            "no directory on the app's volume can hold the update: \
             BundleInstaller::staging_root failed: no volume match"
        );
        assert!(
            find_source::<PlatformError>(&error).is_some(),
            "the platform error stays typed in the chain"
        );
    }

    #[test]
    fn the_volume_question_reaches_the_platform_with_the_bundle_path() {
        let fake = Fake::new();
        fake.state().read_only_volumes = vec![PathBuf::from("/Volumes/Torchsnap")];
        let swap = swap_over(&fake);

        let image = swap.volume_is_read_only(Path::new("/Volumes/Torchsnap/Torchsnap.app"));
        let drive = swap.volume_is_read_only(Path::new("/Volumes/SSD/Torchsnap.app"));

        assert!(image.expect("answers"));
        assert!(!drive.expect("answers"));
        assert_eq!(
            fake.calls(),
            [
                "BundleInstaller::volume_is_read_only /Volumes/Torchsnap/Torchsnap.app",
                "BundleInstaller::volume_is_read_only /Volumes/SSD/Torchsnap.app",
            ]
        );
    }

    #[test]
    fn the_disk_image_question_reaches_the_platform_with_the_bundle_path() {
        let fake = Fake::new();
        fake.state().disk_image_volumes = vec![PathBuf::from("/Volumes/Torchsnap")];
        let swap = swap_over(&fake);

        let image = swap.volume_is_disk_image(Path::new("/Volumes/Torchsnap/Torchsnap.app"));
        let share = swap.volume_is_disk_image(Path::new("/Volumes/media/Torchsnap.app"));

        assert!(image.expect("answers"));
        assert!(!share.expect("answers"));
    }

    #[test]
    fn a_disk_image_probe_that_fails_is_a_volume_error_with_the_platform_cause() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        fail(&fake, "BundleInstaller::volume_is_disk_image", || {
            PlatformError::failed("BundleInstaller::volume_is_disk_image", "diskutil: no disk")
        });
        let error = swap
            .volume_is_disk_image(Path::new("/Volumes/media/Torchsnap.app"))
            .expect_err("fails");
        assert!(matches!(error, SwapError::Volume(_)), "{error:?}");
        assert_eq!(
            Chain(&error).to_string(),
            "the volume of the app cannot be read: \
             BundleInstaller::volume_is_disk_image failed: diskutil: no disk"
        );
    }

    #[test]
    fn a_volume_that_cannot_be_read_is_a_volume_error_with_the_platform_cause() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        fail(&fake, "BundleInstaller::volume_is_read_only", || {
            PlatformError::failed("BundleInstaller::volume_is_read_only", "/x: No such file")
        });
        let error = swap
            .volume_is_read_only(Path::new("/Volumes/SSD/Torchsnap.app"))
            .expect_err("fails");
        assert!(matches!(error, SwapError::Volume(_)), "{error:?}");
        assert_eq!(
            Chain(&error).to_string(),
            "the volume of the app cannot be read: \
             BundleInstaller::volume_is_read_only failed: /x: No such file"
        );
        assert!(
            find_source::<PlatformError>(&error).is_some(),
            "the platform error stays typed in the chain"
        );
    }

    #[test]
    fn a_failed_code_signature_check_is_an_invalid_signature() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        swap.verify_staged(Path::new("/tmp/s/Torchsnap.app"), STRICT)
            .expect("succeeds");

        fail(&fake, "BundleInstaller::verify_staged", || {
            PlatformError::failed(
                "BundleInstaller::verify_staged",
                "a sealed resource is missing",
            )
        });
        let error = swap
            .verify_staged(Path::new("/tmp/s/Torchsnap.app"), STRICT)
            .expect_err("fails");
        assert!(
            matches!(error, SwapError::InvalidCodeSignature(_)),
            "{error:?}"
        );
        assert!(
            Chain(&error)
                .to_string()
                .ends_with("a sealed resource is missing"),
            "{}",
            Chain(&error)
        );
    }

    #[test]
    fn a_cancelled_prompt_is_an_authorization_cancel() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        fail(&fake, "BundleInstaller::install", || {
            PlatformError::Cancelled {
                operation: "BundleInstaller::install",
            }
        });
        let error = swap
            .install(
                Path::new("/tmp/s/Torchsnap.app"),
                Path::new(BUNDLE),
                VERSION,
                STRICT,
            )
            .expect_err("the prompt was cancelled");
        assert!(
            matches!(error, SwapError::AuthorizationCancelled),
            "{error:?}"
        );
    }

    #[test]
    fn a_failed_swap_without_a_backup_is_a_replace_without_one() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        fail(&fake, "BundleInstaller::install", || not_replaced(None));
        let error = swap
            .install(
                Path::new("/tmp/s/Torchsnap.app"),
                Path::new(BUNDLE),
                VERSION,
                STRICT,
            )
            .expect_err("the swap failed");
        let SwapError::Replace {
            source,
            kept_backup,
        } = &error
        else {
            panic!("expected a replace error, got {error:?}");
        };
        assert_eq!(
            Chain(source.as_ref()).to_string(),
            "Operation not permitted"
        );
        assert_eq!(*kept_backup, None);
    }

    /// The window's copied detail names the operation for a failure that
    /// is not a refused swap, and only the cause for a refused one.
    #[test]
    fn a_failed_install_that_did_not_start_a_swap_keeps_the_operation_in_its_detail() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        fail(&fake, "BundleInstaller::install", || {
            PlatformError::failed("BundleInstaller::install", "disk is read-only")
        });
        let error = swap
            .install(
                Path::new("/tmp/s/Torchsnap.app"),
                Path::new(BUNDLE),
                VERSION,
                STRICT,
            )
            .expect_err("the swap failed");
        let SwapError::Replace {
            source,
            kept_backup,
        } = &error
        else {
            panic!("expected a replace error, got {error:?}");
        };
        assert_eq!(
            Chain(source.as_ref()).to_string(),
            "BundleInstaller::install failed: disk is read-only"
        );
        assert_eq!(*kept_backup, None);
    }

    #[test]
    fn a_failed_swap_carries_the_kept_backup_unchanged() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        let backup = "/Applications/Torchsnap (previous version).app";
        fail(&fake, "BundleInstaller::install", || {
            not_replaced(Some(backup))
        });
        let error = swap
            .install(
                Path::new("/tmp/s/Torchsnap.app"),
                Path::new(BUNDLE),
                VERSION,
                STRICT,
            )
            .expect_err("the swap failed");
        let SwapError::Replace {
            source,
            kept_backup,
        } = &error
        else {
            panic!("expected a replace error, got {error:?}");
        };
        assert_eq!(
            Chain(source.as_ref()).to_string(),
            "Operation not permitted"
        );
        assert_eq!(kept_backup.as_deref(), Some(Path::new(backup)));
    }

    /// Finding 7 of the security review: the engine deletes its staging
    /// directory after a failed install unless the error names a backup
    /// inside it (`kept_backup.starts_with(staging)`). The installer
    /// leaves the previous app at `<staged>.previous` when neither the
    /// move back nor the move to a kept place worked; the mapping must
    /// hand that path on, or the previous app is deleted with the
    /// directory.
    #[test]
    fn a_backup_stranded_in_the_staging_directory_is_named_for_the_engine() {
        let staging = Path::new("/private/var/folders/xy/T/torchsnap-update-AbC123");
        let staged = staging.join("Torchsnap.app");
        let stranded = staging.join("Torchsnap.app.previous");
        let fake = Fake::new();
        let swap = swap_over(&fake);
        let stranded = stranded.to_str().expect("the path is UTF-8").to_owned();
        fail(&fake, "BundleInstaller::install", move || {
            not_replaced(Some(&stranded))
        });

        let error = swap
            .install(&staged, Path::new(BUNDLE), VERSION, STRICT)
            .expect_err("the swap failed");

        let SwapError::Replace { kept_backup, .. } = error else {
            panic!("expected a replace error, got {error:?}");
        };
        assert!(
            kept_backup
                .as_deref()
                .is_some_and(|backup| backup.starts_with(staging)),
            "the engine keeps the staging directory only when the backup lies inside it: {kept_backup:?}"
        );
    }

    #[test]
    fn a_failed_relaunch_is_a_relaunch_error() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        swap.relaunch(Path::new(BUNDLE)).expect("succeeds");

        fail(&fake, "BundleInstaller::relaunch", || {
            PlatformError::failed("BundleInstaller::relaunch", "no /bin/sh")
        });
        let error = swap.relaunch(Path::new(BUNDLE)).expect_err("fails");
        assert!(matches!(error, SwapError::Relaunch(_)), "{error:?}");
        assert!(
            Chain(&error).to_string().ends_with("no /bin/sh"),
            "{}",
            Chain(&error)
        );
    }

    #[test]
    fn every_call_reaches_the_platform_with_its_paths() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        let staged = Path::new("/Applications/stage/Torchsnap.app");
        swap.locate().expect("locates");
        swap.verify_staged(staged, STRICT).expect("verifies");
        swap.install(staged, Path::new(BUNDLE), VERSION, STRICT)
            .expect("installs");
        swap.relaunch(Path::new(BUNDLE)).expect("relaunches");
        assert_eq!(
            fake.calls(),
            [
                "BundleInstaller::locate",
                "BundleInstaller::verify_staged /Applications/stage/Torchsnap.app MatchRunningApp",
                "BundleInstaller::install /Applications/stage/Torchsnap.app -> /Applications/Torchsnap.app 0.17.0 MatchRunningApp",
                "BundleInstaller::relaunch /Applications/Torchsnap.app",
            ]
        );
    }

    #[test]
    fn each_signature_policy_reaches_the_platform_as_itself() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        let staged = Path::new("/Applications/stage/Torchsnap.app");
        swap.verify_staged(staged, CorePolicy::AnyValid)
            .expect("verifies");
        swap.install(staged, Path::new(BUNDLE), VERSION, CorePolicy::AnyValid)
            .expect("installs");
        assert_eq!(
            fake.calls(),
            [
                "BundleInstaller::verify_staged /Applications/stage/Torchsnap.app AnyValid",
                "BundleInstaller::install /Applications/stage/Torchsnap.app -> /Applications/Torchsnap.app 0.17.0 AnyValid",
            ]
        );
    }
}
