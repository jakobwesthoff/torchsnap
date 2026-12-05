// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Core's `BundleSwap` over the platform's `BundleInstaller`.
//!
//! The two traits have the same five operations. What differs is the
//! error: the platform reports what the operating system did, the engine
//! needs to know which step of the install failed. The mapping here keeps
//! `kept_backup` intact, because the engine decides from it whether its
//! staging directory may be deleted.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use torchsnap_core::error::Chain;

use torchsnap_core::updates::backend::{BundleSwap, SignaturePolicy as CorePolicy, SwapError};
use torchsnap_platform::{BundleInstaller, PlatformError, SignaturePolicy};

pub struct PlatformBundleSwap {
    installer: Arc<dyn BundleInstaller>,
    /// The running executable, named in [`SwapError::NotInBundle`].
    executable: Box<dyn Fn() -> PathBuf + Send + Sync>,
}

impl PlatformBundleSwap {
    pub fn new(installer: Arc<dyn BundleInstaller>) -> Self {
        Self::with_executable(installer, || std::env::current_exe().unwrap_or_default())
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
            log::debug!("the running copy is not in a bundle: {error}");
            SwapError::NotInBundle((self.executable)())
        })
    }

    fn staging_root(&self, bundle: &Path) -> Result<PathBuf, SwapError> {
        self.installer
            .staging_root(bundle)
            .map_err(|error| SwapError::NoStagingRoot(Chain(&error).to_string()))
    }

    fn verify_staged(&self, staged: &Path, policy: CorePolicy) -> Result<(), SwapError> {
        self.installer
            .verify_staged(staged, platform_policy(policy))
            .map_err(|error| SwapError::InvalidCodeSignature(Chain(&error).to_string()))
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
                    detail: Chain(source.as_ref()).to_string(),
                    kept_backup,
                },
                other => SwapError::Replace {
                    detail: Chain(&other).to_string(),
                    kept_backup: None,
                },
            })
    }

    fn relaunch(&self, bundle: &Path) -> Result<(), SwapError> {
        self.installer
            .relaunch(bundle)
            .map_err(|error| SwapError::Relaunch(Chain(&error).to_string()))
    }
}

#[cfg(test)]
mod tests {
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
            swap_over(&fake).locate(),
            Ok(PathBuf::from(BUNDLE)),
            "the platform's answer passes through"
        );
    }

    #[test]
    fn a_failed_locate_names_the_running_executable() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        fail(&fake, "BundleInstaller::locate", || {
            PlatformError::failed("BundleInstaller::locate", "not inside an app bundle")
        });
        assert_eq!(
            swap.locate(),
            Err(SwapError::NotInBundle(PathBuf::from(EXECUTABLE)))
        );
    }

    #[test]
    fn a_failed_staging_root_is_no_staging_root() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        assert_eq!(
            swap.staging_root(Path::new(BUNDLE)),
            Ok(PathBuf::from("/Applications"))
        );

        fail(&fake, "BundleInstaller::staging_root", || {
            PlatformError::failed("BundleInstaller::staging_root", "no volume match")
        });
        let error = swap.staging_root(Path::new(BUNDLE)).expect_err("fails");
        assert!(
            matches!(&error, SwapError::NoStagingRoot(detail) if detail.contains("no volume match")),
            "{error:?}"
        );
    }

    #[test]
    fn a_failed_code_signature_check_is_an_invalid_signature() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        assert_eq!(
            swap.verify_staged(Path::new("/tmp/s/Torchsnap.app"), STRICT),
            Ok(())
        );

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
            matches!(&error, SwapError::InvalidCodeSignature(detail) if detail.contains("sealed resource")),
            "{error:?}"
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
        assert_eq!(
            swap.install(
                Path::new("/tmp/s/Torchsnap.app"),
                Path::new(BUNDLE),
                VERSION,
                STRICT
            ),
            Err(SwapError::AuthorizationCancelled)
        );
    }

    #[test]
    fn a_failed_swap_without_a_backup_is_a_replace_without_one() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        fail(&fake, "BundleInstaller::install", || not_replaced(None));
        assert_eq!(
            swap.install(
                Path::new("/tmp/s/Torchsnap.app"),
                Path::new(BUNDLE),
                VERSION,
                STRICT
            ),
            Err(SwapError::Replace {
                detail: "Operation not permitted".into(),
                kept_backup: None,
            })
        );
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
        assert_eq!(
            swap.install(
                Path::new("/tmp/s/Torchsnap.app"),
                Path::new(BUNDLE),
                VERSION,
                STRICT
            ),
            Err(SwapError::Replace {
                detail: "BundleInstaller::install failed: disk is read-only".into(),
                kept_backup: None,
            })
        );
    }

    #[test]
    fn a_failed_swap_carries_the_kept_backup_unchanged() {
        let fake = Fake::new();
        let swap = swap_over(&fake);
        let backup = "/Applications/Torchsnap (previous version).app";
        fail(&fake, "BundleInstaller::install", || {
            not_replaced(Some(backup))
        });
        assert_eq!(
            swap.install(
                Path::new("/tmp/s/Torchsnap.app"),
                Path::new(BUNDLE),
                VERSION,
                STRICT
            ),
            Err(SwapError::Replace {
                detail: "Operation not permitted".into(),
                kept_backup: Some(PathBuf::from(backup)),
            })
        );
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
        assert_eq!(swap.relaunch(Path::new(BUNDLE)), Ok(()));

        fail(&fake, "BundleInstaller::relaunch", || {
            PlatformError::failed("BundleInstaller::relaunch", "no /bin/sh")
        });
        let error = swap.relaunch(Path::new(BUNDLE)).expect_err("fails");
        assert!(
            matches!(&error, SwapError::Relaunch(detail) if detail.contains("no /bin/sh")),
            "{error:?}"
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
