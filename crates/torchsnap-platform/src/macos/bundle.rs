// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Replacing the running `.app` with an update and starting it again.
//!
//! A port of the macOS install of `tauri-plugin-updater` 2.14.1
//! (`updater.rs`, `install_inner` and its helpers), which installed
//! Torchsnap 0.15 and 0.16. The engine in core stages the new bundle on the
//! app's volume and checks it; this file swaps it in with
//! `renamex_np(RENAME_SWAP)`, which exchanges the two bundles in one step,
//! so the install path is never empty.
//!
//! The swap is the only way in. Where the user may not change the app's
//! folder or the bundle, or the volume has no swap, the install fails with
//! [`PlatformError::NotWritable`] or [`PlatformError::CannotSwap`], and
//! core answers with the offer to download the new version. Core asks the
//! same two questions before the download starts, through
//! `bundle_is_writable` and `volume_can_swap`.
//!
//! The signature check takes a [`SignaturePolicy`]: a release accepts only
//! a bundle that satisfies the running app's designated requirement.

use std::ffi::{CString, OsString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use anyhow::Context as _;

use crate::swap_probe::{may_swap_in_place, swap_failure, type_can_swap};
use crate::{
    BundleInstaller, PlatformError, PlatformResult, SignaturePolicy, macos::is_main_thread,
};

const LOCATE: &str = "BundleInstaller::locate";
const STAGING_ROOT: &str = "BundleInstaller::staging_root";
const VOLUME_IS_READ_ONLY: &str = "BundleInstaller::volume_is_read_only";
const VOLUME_IS_DISK_IMAGE: &str = "BundleInstaller::volume_is_disk_image";
const BUNDLE_IS_WRITABLE: &str = "BundleInstaller::bundle_is_writable";
const VOLUME_CAN_SWAP: &str = "BundleInstaller::volume_can_swap";
const VERIFY_STAGED: &str = "BundleInstaller::verify_staged";
const INSTALL: &str = "BundleInstaller::install";
const RELAUNCH: &str = "BundleInstaller::relaunch";

pub struct MacBundleInstaller {
    /// The device id of a path, not following a final symlink. Injected so
    /// tests can put two directories on different volumes.
    device: fn(&Path) -> io::Result<u64>,
    /// The running app's designated requirement as text. Injected so tests
    /// can name the requirement of a bundle they signed.
    designated_requirement: fn() -> anyhow::Result<String>,
}

impl MacBundleInstaller {
    pub fn new() -> Self {
        Self {
            device: lstat_device,
            designated_requirement: running_app_requirement,
        }
    }

    /// The requirement `codesign` tests the staged bundle against, if
    /// `policy` asks for one.
    fn requirement(&self, policy: SignaturePolicy) -> anyhow::Result<Option<String>> {
        match policy {
            SignaturePolicy::MatchRunningApp => (self.designated_requirement)().map(Some),
            SignaturePolicy::AnyValid => Ok(None),
        }
    }
}

impl Default for MacBundleInstaller {
    fn default() -> Self {
        Self::new()
    }
}

fn lstat_device(path: &Path) -> io::Result<u64> {
    Ok(std::fs::symlink_metadata(path)?.dev())
}

// =========================================================
// Locating the running bundle
// =========================================================

/// The `.app` that holds `executable` at `Contents/MacOS/<name>`.
fn bundle_of_executable(executable: &Path) -> Option<PathBuf> {
    let macos = executable.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let is_app = bundle
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("app"));
    (macos.file_name()? == "MacOS" && contents.file_name()? == "Contents" && is_app)
        .then(|| bundle.to_path_buf())
}

/// The bundle of `executable`, also when it was started through a symlink
/// from outside the bundle. A path that is inside a bundle is kept as the
/// system gave it, so core's location rules and the swap see the same path
/// (a translocated or `/Volumes` path must not resolve to something else).
fn locate_from(executable: &Path) -> PlatformResult<PathBuf> {
    if let Some(bundle) = bundle_of_executable(executable) {
        return Ok(bundle);
    }
    std::fs::canonicalize(executable)
        .ok()
        .and_then(|resolved| bundle_of_executable(&resolved))
        .ok_or_else(|| {
            PlatformError::failed(
                LOCATE,
                format!("{} is not inside an app bundle", executable.display()),
            )
        })
}

// =========================================================
// Staging on the app's volume
// =========================================================

/// The first of `candidates` on the same device as `bundle`.
fn staging_root_among(
    bundle: &Path,
    candidates: &[PathBuf],
    device: fn(&Path) -> io::Result<u64>,
) -> PlatformResult<PathBuf> {
    find_staging_root(bundle, candidates, device)
        .map_err(|source| PlatformError::failed(STAGING_ROOT, source))
}

fn find_staging_root(
    bundle: &Path,
    candidates: &[PathBuf],
    device: fn(&Path) -> io::Result<u64>,
) -> anyhow::Result<PathBuf> {
    // The context is the path alone: the update window shows this chain
    // as `<path>: <OS error>`.
    let bundle_device = device(bundle).with_context(|| bundle.display().to_string())?;
    candidates
        .iter()
        .find(|candidate| device(candidate).is_ok_and(|id| id == bundle_device))
        .cloned()
        .with_context(|| {
            format!(
                "neither the temp folder nor the app's folder is on the volume of {}",
                bundle.display()
            )
        })
}

// =========================================================
// The volume of the bundle
// =========================================================

/// `MNT_RDONLY` of `sys/mount.h`, as the unsigned type of `statfs`'s
/// `f_flags`.
const MNT_RDONLY: u32 = libc::MNT_RDONLY as u32;

/// What `statfs` says about the volume that holds a path.
struct Volume {
    /// The mount flags.
    flags: u32,
    /// What the volume is mounted from: a device node such as
    /// `/dev/disk8s1`, or the address of a network share.
    source: String,
    /// The file system type, such as `apfs` or `hfs`.
    fs_type: String,
}

/// The volume that holds `path`. `statfs` follows symlinks and firmlinks:
/// `/Volumes/Macintosh HD` is a symlink to `/`, the sealed, read-only
/// system volume, while the Applications folder below it leads through a
/// firmlink to the writable data volume. The caller passes the bundle path
/// itself, never one of its parents, so the answer is the volume the bundle
/// sits on.
fn volume_of(path: &Path) -> anyhow::Result<Volume> {
    let c_path = CString::new(path.as_os_str().as_bytes())
        .with_context(|| format!("{} has a NUL byte", path.display()))?;
    // SAFETY: an all-zero `statfs` is a valid value for `statfs` to
    // overwrite.
    let mut stat: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c_path` is NUL-terminated and `stat` is a valid `statfs`
    // to write to.
    if unsafe { libc::statfs(c_path.as_ptr(), &mut stat) } != 0 {
        return Err(io::Error::last_os_error()).with_context(|| path.display().to_string());
    }
    Ok(Volume {
        flags: stat.f_flags,
        source: c_chars_to_string(&stat.f_mntfromname).context("the volume's source has no end")?,
        fs_type: c_chars_to_string(&stat.f_fstypename)
            .context("the volume's file system type has no end")?,
    })
}

/// The text of a NUL-terminated `c_char` array of `statfs`.
fn c_chars_to_string(chars: &[libc::c_char]) -> anyhow::Result<String> {
    let bytes: Vec<u8> = chars.iter().map(|&c| c as u8).collect();
    let text = std::ffi::CStr::from_bytes_until_nul(&bytes)?;
    Ok(text.to_string_lossy().into_owned())
}

fn flags_are_read_only(flags: u32) -> bool {
    flags & MNT_RDONLY != 0
}

/// Only a volume mounted from a device node can be a disk image. Asking
/// `diskutil` about a network share, whose source is an address, could
/// wait for a server that does not answer.
fn is_device_node(source: &str) -> bool {
    source.starts_with("/dev/")
}

/// Whether `diskutil info -plist` describes a disk image: the system
/// reports the bus of a mounted image as `Disk Image`.
fn is_disk_image_plist(plist: &[u8]) -> anyhow::Result<bool> {
    let value = plist::Value::from_reader(io::Cursor::new(plist))
        .context("diskutil printed no property list")?;
    let bus = value
        .as_dictionary()
        .and_then(|info| info.get("BusProtocol"))
        .and_then(plist::Value::as_string);
    Ok(bus == Some("Disk Image"))
}

fn volume_is_disk_image(path: &Path) -> anyhow::Result<bool> {
    let source = volume_of(path)?.source;
    if !is_device_node(&source) {
        return Ok(false);
    }
    is_disk_image_plist(&describe_volume(&source)?)
}

/// What `diskutil info -plist` prints about the volume mounted from
/// `source`.
fn describe_volume(source: &str) -> anyhow::Result<Vec<u8>> {
    let output = run_tool(
        Command::new("/usr/sbin/diskutil")
            .args(["info", "-plist"])
            .arg(source)
            .stdin(Stdio::null()),
        "diskutil",
    )?;
    if !output.status.success() {
        anyhow::bail!(
            "diskutil could not describe {source}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output.stdout)
}

// =========================================================
// Code signature of the staged bundle
// =========================================================

/// Runs `command` to its end and returns what it printed, whatever its
/// exit status. A failure to start it reads `could not start <tool>:
/// <OS error>` in the update window and the log, so that wording is kept
/// here and not made a step like the other contexts.
#[expect(
    clippy::disallowed_methods,
    reason = "codesign reports a bad signature only through its exit status and stderr; the install runs off the main thread"
)]
fn run_tool(command: &mut Command, tool: &str) -> anyhow::Result<Output> {
    command
        .output()
        .with_context(|| format!("could not start {tool}"))
}

/// Checks the signature of `staged`, and with a `requirement`, that it
/// satisfies it. `codesign -R` reads a requirement given as text when it
/// starts with `=`.
fn run_codesign(staged: &Path, requirement: Option<&str>) -> anyhow::Result<()> {
    debug_assert!(
        !is_main_thread(),
        "codesign blocks; verify off the main thread"
    );
    let mut command = Command::new("/usr/bin/codesign");
    command.args(["--verify", "--deep", "--strict"]);
    if let Some(requirement) = requirement {
        command.arg("-R").arg(format!("={requirement}"));
    }
    let output = run_tool(command.arg(staged).stdin(Stdio::null()), "codesign")?;
    anyhow::ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

/// The designated requirement of this process, read by `codesign`, which
/// takes a pid for running code. For an app signed with a Developer ID it
/// names the bundle identifier and the team, so it holds for every
/// release; for an ad-hoc signature it names this build's code hash.
fn running_app_requirement() -> anyhow::Result<String> {
    let output = run_tool(
        Command::new("/usr/bin/codesign")
            .args(["--display", "--requirements", "-"])
            .arg(std::process::id().to_string())
            .stdin(Stdio::null()),
        "codesign",
    )?;
    anyhow::ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    designated_requirement_of(&String::from_utf8_lossy(&output.stdout))
}

/// The requirement text in `codesign --display --requirements -` output,
/// whose line `designated => <requirement>` holds it.
fn designated_requirement_of(output: &str) -> anyhow::Result<String> {
    output
        .lines()
        .find_map(|line| line.strip_prefix("designated => "))
        .map(|requirement| requirement.trim().to_owned())
        .filter(|requirement| !requirement.is_empty())
        .ok_or_else(|| anyhow::anyhow!("the running app has no designated requirement"))
}

// =========================================================
// The swap
// =========================================================

/// Exchanges `bundle` and `staged` atomically. APFS supports the swap;
/// other file systems answer `ENOTSUP`.
fn swap_bundle(bundle: &Path, staged: &Path) -> io::Result<()> {
    let from = CString::new(staged.as_os_str().as_bytes())?;
    let to = CString::new(bundle.as_os_str().as_bytes())?;
    // SAFETY: both pointers are valid NUL-terminated strings that outlive
    // the call, and `renamex_np` only reads them.
    let result = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_SWAP) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Sets the bundle's access and modification time to now, as the
/// plugin's install did with `touch(1)`.
fn touch(path: &Path) -> io::Result<()> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: `path` is a valid NUL-terminated string that outlives the
    // call; a null `times` means "now" for both timestamps.
    let result = unsafe { libc::utimensat(libc::AT_FDCWD, path.as_ptr(), std::ptr::null(), 0) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

// =========================================================
// Relaunch
// =========================================================

/// Waits up to 30 s for the process `$1` to exit, then runs `$2 "$3"`
/// with every further argument appended. The paths arrive as arguments
/// and are never part of the script text.
const RELAUNCH_SCRIPT: &str = r#"pid=$1; open=$2; bundle=$3; shift 3; n=0; while kill -0 "$pid" 2>/dev/null && [ "$n" -lt 150 ]; do sleep 0.2; n=$((n+1)); done; exec "$open" "$bundle" "$@""#;

/// The arguments of `/bin/sh` for the relaunch helper. `open_args` follow
/// the bundle on the opener's command line.
fn relaunch_args(pid: u32, open: &Path, bundle: &Path, open_args: &[OsString]) -> Vec<OsString> {
    let mut args = vec![
        "-c".into(),
        RELAUNCH_SCRIPT.into(),
        // `$0` of the script.
        "sh".into(),
        pid.to_string().into(),
        open.as_os_str().to_owned(),
        bundle.as_os_str().to_owned(),
    ];
    args.extend_from_slice(open_args);
    args
}

/// The variables a rehearsal needs in the relaunched app. `open` starts
/// the new process from Launch Services, which gives it none of this
/// process's environment, so without them the new version would run on
/// the real profile.
#[cfg(feature = "test-update-trust")]
const REHEARSAL_VARIABLES: [&str; 4] = [
    "TORCHSNAP_PROFILE_DIR",
    "TORCHSNAP_TEST_INSTANCE",
    "TORCHSNAP_UPDATE_FEED",
    "TORCHSNAP_UPDATE_PUBKEY",
];

/// `--env NAME=VALUE` for each rehearsal variable in `environment`, in
/// the order of `REHEARSAL_VARIABLES`.
#[cfg(feature = "test-update-trust")]
fn rehearsal_env_args(environment: &[(OsString, OsString)]) -> Vec<OsString> {
    let mut args = Vec::new();
    for name in REHEARSAL_VARIABLES {
        if let Some((_, value)) = environment.iter().find(|(key, _)| key == name) {
            let mut pair = OsString::from(format!("{name}="));
            pair.push(value);
            args.push(OsString::from("--env"));
            args.push(pair);
        }
    }
    args
}

/// What the relaunch hands to `open` besides the bundle: the rehearsal
/// variables in a build with `test-update-trust`, nothing in a release.
fn relaunch_environment_args() -> Vec<OsString> {
    #[cfg(feature = "test-update-trust")]
    {
        let environment: Vec<_> = std::env::vars_os().collect();
        rehearsal_env_args(&environment)
    }
    #[cfg(not(feature = "test-update-trust"))]
    {
        Vec::new()
    }
}

/// Starts `/bin/sh` with `args` in a session of its own, so it outlives
/// this process's quit.
#[expect(
    clippy::disallowed_methods,
    reason = "the relaunch helper must outlive this process, so it is a detached child; the install runs off the main thread"
)]
fn spawn_detached(args: &[OsString]) -> io::Result<()> {
    debug_assert!(
        !is_main_thread(),
        "relaunch starts a process; call it off the main thread"
    );
    let mut command = Command::new("/bin/sh");
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: `setsid` is async-signal-safe and touches no memory of the
    // parent, as the code between `fork` and `exec` must.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    // Reaps the helper should it exit while this process still runs, such
    // as when `open` fails at once.
    std::thread::spawn(move || child.wait());
    Ok(())
}

// =========================================================
// The trait
// =========================================================

impl MacBundleInstaller {
    /// Checks that leave everything untouched when they fail. A rename
    /// across volumes would fail too, but with an error that says nothing
    /// about the cause.
    fn check_install(&self, staged: &Path, bundle: &Path) -> anyhow::Result<()> {
        for path in [staged, bundle] {
            anyhow::ensure!(
                path.is_absolute(),
                "{} is not an absolute path",
                path.display()
            );
        }
        // The context is the path alone: the update window shows this
        // chain as `<path>: <OS error>`.
        let staged_device = (self.device)(staged).with_context(|| staged.display().to_string())?;
        let bundle_device = (self.device)(bundle).with_context(|| bundle.display().to_string())?;
        anyhow::ensure!(
            staged_device == bundle_device,
            "{} is on another volume than {}",
            staged.display(),
            bundle.display()
        );
        Ok(())
    }

    fn verify_signature(&self, staged: &Path, policy: SignaturePolicy) -> anyhow::Result<()> {
        anyhow::ensure!(
            staged.is_absolute(),
            "{} is not an absolute path",
            staged.display()
        );
        let requirement = self.requirement(policy)?;
        run_codesign(staged, requirement.as_deref())
    }

    fn start_relaunch_helper(&self, bundle: &Path) -> anyhow::Result<()> {
        // `open` would read a relative path starting with `-` as an option.
        anyhow::ensure!(
            bundle.is_absolute(),
            "{} is not an absolute path",
            bundle.display()
        );
        let args = relaunch_args(
            std::process::id(),
            Path::new("/usr/bin/open"),
            bundle,
            &relaunch_environment_args(),
        );
        spawn_detached(&args).context("start the relaunch helper")
    }
}

impl BundleInstaller for MacBundleInstaller {
    fn locate(&self) -> PlatformResult<PathBuf> {
        debug_assert!(!is_main_thread(), "{LOCATE} belongs off the main thread");
        let executable =
            std::env::current_exe().map_err(|source| PlatformError::failed(LOCATE, source))?;
        locate_from(&executable)
    }

    fn staging_root(&self, bundle: &Path) -> PlatformResult<PathBuf> {
        debug_assert!(
            !is_main_thread(),
            "{STAGING_ROOT} belongs off the main thread"
        );
        // The system temp folder first, which macOS empties on its own,
        // then the app's folder, which is on the app's volume by
        // definition but may not be writable.
        let candidates: Vec<PathBuf> = [
            Some(std::env::temp_dir()),
            bundle.parent().map(Path::to_path_buf),
        ]
        .into_iter()
        .flatten()
        .collect();
        staging_root_among(bundle, &candidates, self.device)
    }

    fn volume_is_read_only(&self, bundle: &Path) -> PlatformResult<bool> {
        debug_assert!(
            !is_main_thread(),
            "{VOLUME_IS_READ_ONLY} belongs off the main thread"
        );
        volume_of(bundle)
            .map(|volume| flags_are_read_only(volume.flags))
            .map_err(|source| PlatformError::failed(VOLUME_IS_READ_ONLY, source))
    }

    fn volume_is_disk_image(&self, bundle: &Path) -> PlatformResult<bool> {
        debug_assert!(
            !is_main_thread(),
            "{VOLUME_IS_DISK_IMAGE} belongs off the main thread"
        );
        volume_is_disk_image(bundle)
            .map_err(|source| PlatformError::failed(VOLUME_IS_DISK_IMAGE, source))
    }

    fn verify_staged(&self, staged: &Path, policy: SignaturePolicy) -> PlatformResult<()> {
        debug_assert!(
            !is_main_thread(),
            "{VERIFY_STAGED} belongs off the main thread"
        );
        self.verify_signature(staged, policy)
            .map_err(|source| PlatformError::failed(VERIFY_STAGED, source))
    }

    fn bundle_is_writable(&self, bundle: &Path) -> PlatformResult<bool> {
        debug_assert!(
            !is_main_thread(),
            "{BUNDLE_IS_WRITABLE} belongs off the main thread"
        );
        may_swap_in_place(bundle).map_err(|source| {
            PlatformError::failed(
                BUNDLE_IS_WRITABLE,
                anyhow::Error::new(source).context(bundle.display().to_string()),
            )
        })
    }

    fn volume_can_swap(&self, bundle: &Path) -> PlatformResult<bool> {
        debug_assert!(
            !is_main_thread(),
            "{VOLUME_CAN_SWAP} belongs off the main thread"
        );
        volume_of(bundle)
            .map(|volume| type_can_swap(&volume.fs_type))
            .map_err(|source| PlatformError::failed(VOLUME_CAN_SWAP, source))
    }

    fn install(&self, staged: &Path, bundle: &Path, thread: &str) -> PlatformResult<()> {
        debug_assert!(!is_main_thread(), "{INSTALL} belongs off the main thread");
        self.check_install(staged, bundle)
            .map_err(|source| PlatformError::failed(INSTALL, source))?;
        swap_bundle(bundle, staged).map_err(|error| {
            log::error!(thread = thread, reason:% = error; "Could not swap the app bundle: {error}");
            swap_failure(INSTALL, error)
        })?;

        // The update is in place, and a failed touch does not change that.
        if let Err(error) = touch(bundle) {
            log::warn!(thread = thread, path:% = bundle.display(), reason:% = error; "Could not touch {}: {error}", bundle.display());
        }
        Ok(())
    }

    fn relaunch(&self, bundle: &Path) -> PlatformResult<()> {
        debug_assert!(!is_main_thread(), "{RELAUNCH} belongs off the main thread");
        self.start_relaunch_helper(bundle)
            .map_err(|source| PlatformError::failed(RELAUNCH, source))
    }
}

#[cfg(test)]
#[path = "bundle_tests.rs"]
mod tests;
