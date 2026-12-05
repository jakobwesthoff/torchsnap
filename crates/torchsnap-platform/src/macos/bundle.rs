// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Replacing the running `.app` with an update and starting it again.
//!
//! A port of the macOS install of `tauri-plugin-updater` 2.14.1
//! (`updater.rs`, `install_inner` and its helpers), which installed
//! Torchsnap 0.15 and 0.16. The engine in core stages the new bundle on the
//! app's volume and checks it; this file swaps it in:
//!
//! 1. `renamex_np(RENAME_SWAP)` exchanges the two bundles in one step, so
//!    the install path is never empty.
//! 2. Where the file system cannot swap (`ENOTSUP` off APFS), two renames
//!    move the current app to a backup and the new one into place, undoing
//!    the first if the second fails.
//! 3. Where the user may not write the app's folder, the same swap or moves
//!    run as root through `osascript` and its administrator prompt.
//! 4. If a failure leaves the previous app outside its place, it is moved
//!    to `<Name> (previous version).app` and the error names it.
//!
//! The privileged step builds a shell command from paths, so a path that
//! escapes its quotes runs code as root. Every path is single-quoted for
//! `sh`, the command is escaped as an AppleScript string literal, and paths
//! must be absolute UTF-8; the tests run the command with hostile paths.

use std::ffi::{CString, OsString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{BundleInstaller, PlatformError, PlatformResult, is_main_thread};

const LOCATE: &str = "BundleInstaller::locate";
const STAGING_ROOT: &str = "BundleInstaller::staging_root";
const VERIFY_STAGED: &str = "BundleInstaller::verify_staged";
const INSTALL: &str = "BundleInstaller::install";
const RELAUNCH: &str = "BundleInstaller::relaunch";

/// How the administrator step ended when it did not install.
#[derive(Debug, Clone, PartialEq, Eq)]
enum EscalationFailure {
    /// The user dismissed the password prompt; nothing ran.
    Cancelled,
    /// The prompt or the command failed; the text is for the log.
    Failed(String),
}

/// Runs an AppleScript source with the administrator prompt. Injected so
/// tests reach the privileged branch without a prompt.
type Escalate = dyn Fn(&str) -> Result<(), EscalationFailure> + Send + Sync;

pub struct MacBundleInstaller {
    escalate: Box<Escalate>,
    /// The device id of a path, not following a final symlink. Injected so
    /// tests can put two directories on different volumes.
    device: fn(&Path) -> io::Result<u64>,
    /// Where a stranded backup goes when it cannot go next to the app:
    /// the home folder.
    fallback_dir: Option<PathBuf>,
}

impl MacBundleInstaller {
    pub fn new() -> Self {
        Self {
            escalate: Box::new(run_admin_script),
            device: lstat_device,
            fallback_dir: std::env::var_os("HOME").map(PathBuf::from),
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
    let bundle_device = device(bundle).map_err(|error| {
        PlatformError::failed(STAGING_ROOT, format!("{}: {error}", bundle.display()))
    })?;
    candidates
        .iter()
        .find(|candidate| device(candidate).is_ok_and(|id| id == bundle_device))
        .cloned()
        .ok_or_else(|| {
            PlatformError::failed(
                STAGING_ROOT,
                format!(
                    "neither the temp folder nor the app's folder is on the volume of {}",
                    bundle.display()
                ),
            )
        })
}

// =========================================================
// Code signature of the staged bundle
// =========================================================

#[expect(
    clippy::disallowed_methods,
    reason = "codesign reports a bad signature only through its exit status and stderr; the install runs off the main thread"
)]
fn run_codesign(staged: &Path) -> PlatformResult<()> {
    debug_assert!(
        !is_main_thread(),
        "codesign blocks; verify off the main thread"
    );
    let output = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(staged)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            PlatformError::failed(VERIFY_STAGED, format!("could not start codesign: {error}"))
        })?;
    if output.status.success() {
        Ok(())
    } else {
        Err(PlatformError::failed(
            VERIFY_STAGED,
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ))
    }
}

// =========================================================
// The unprivileged swap
// =========================================================

/// Exchanges `bundle` and `staged` atomically. APFS supports the swap;
/// other file systems return an error and the caller falls back to
/// [`replace_bundle`].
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

/// Moves `staged` to `bundle`, keeping what was at `bundle` in `backup`
/// until the move has succeeded. If the second rename fails, the first is
/// undone so `bundle` is left as it was.
fn replace_bundle(bundle: &Path, staged: &Path, backup: &Path) -> io::Result<()> {
    std::fs::rename(bundle, backup)?;
    if let Err(error) = std::fs::rename(staged, bundle) {
        // Best effort: the error worth reporting is the failed move. If the
        // undo fails too, the install reports where the backup is.
        let _ = std::fs::rename(backup, bundle);
        return Err(error);
    }
    Ok(())
}

/// Where the fallback moves keep the current app: next to the staged
/// bundle, inside the engine's staging directory, under a name that never
/// equals the staged bundle's.
fn backup_path(staged: &Path) -> PathBuf {
    let mut name = staged.file_name().unwrap_or_default().to_os_string();
    name.push(".previous");
    staged.with_file_name(name)
}

/// After a failed install, returns where the previous app is if it never
/// made it back to `bundle`. The backup sits in the staging directory,
/// which the engine deletes, so it is moved next to `bundle`, or to
/// `fallback_dir` when that fails, as `<Name> (previous version).app`. If
/// neither works it stays where it is, and the engine keeps the staging
/// directory because the error names a path inside it.
fn keep_backup_if_not_restored(
    bundle: &Path,
    backup: &Path,
    fallback_dir: Option<&Path>,
) -> Option<PathBuf> {
    if std::fs::symlink_metadata(bundle).is_ok() || std::fs::symlink_metadata(backup).is_err() {
        return None;
    }

    let mut name = bundle.file_stem().unwrap_or_default().to_os_string();
    name.push(" (previous version)");
    if let Some(extension) = bundle.extension() {
        name.push(".");
        name.push(extension);
    }
    let kept = [bundle.parent(), fallback_dir]
        .into_iter()
        .flatten()
        .map(|dir| dir.join(&name))
        // `rename` replaces an empty directory, so never move onto anything
        // already there.
        .filter(|kept| std::fs::symlink_metadata(kept).is_err())
        .find(|kept| std::fs::rename(backup, kept).is_ok());

    Some(kept.unwrap_or_else(|| backup.to_path_buf()))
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
// The privileged install
// =========================================================

/// Exchanges the two paths it is given like [`swap_bundle`]. The shell has
/// no command for the swap, but `osascript` running this JavaScript for
/// Automation can call `renamex_np` (`2` is `RENAME_SWAP`). It prints
/// `swapped` or `failed`, so the command can tell a swap that did not
/// happen from an `osascript` failure that leaves unknown whether it did.
const SWAP_BUNDLE_JXA: &str = r#"function run(argv) {
  ObjC.import("stdio");
  return $.renamex_np(argv[0], argv[1], 2) === 0 ? "swapped" : "failed";
}"#;

/// The shell command the privileged install runs: the swap of
/// [`swap_bundle`], and where the file system cannot swap, the moves of
/// [`replace_bundle`], deleting the previous app only once the new one is
/// in place. The moves run only once the swap is known not to have
/// happened, since after a swap they would put the previous app back.
///
/// Refuses paths that are relative (a leading `-` would read as an option
/// of `mv` or `rm`) or not UTF-8 (a lossy conversion would name another
/// path).
fn privileged_install_command(
    bundle: &Path,
    staged: &Path,
    backup: &Path,
) -> Result<String, String> {
    let quoted = |path: &Path| {
        if !path.is_absolute() {
            return Err(format!("{} is not an absolute path", path.display()));
        }
        path.to_str()
            .map(sh_quote)
            .ok_or_else(|| format!("{} is not valid UTF-8", path.display()))
    };
    let bundle = quoted(bundle)?;
    let staged = quoted(staged)?;
    let backup = quoted(backup)?;
    let swap = sh_quote(SWAP_BUNDLE_JXA);
    Ok(format!(
        "case \"$(/usr/bin/osascript -l JavaScript -e {swap} {staged} {bundle} 2>/dev/null)\" in \
         swapped) /bin/rm -rf {staged};; \
         failed) /bin/mv -f {bundle} {backup} && {{ /bin/mv -f {staged} {bundle} || {{ /bin/mv -f {backup} {bundle}; exit 1; }}; }} && /bin/rm -rf {backup};; \
         *) exit 1;; \
         esac"
    ))
}

/// Quotes `word` as a single `sh` word, whatever characters it holds.
/// Inside single quotes `sh` treats every character literally; a single
/// quote ends the quoting, so it becomes `'\''`.
fn sh_quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// Quotes `text` as an AppleScript string literal. Backslashes go first,
/// so the backslashes added before quotes are not doubled.
fn applescript_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\""))
}

/// The AppleScript source that runs `command` as root after the
/// administrator prompt. The prompt names `osascript`.
fn admin_script(command: &str) -> String {
    format!(
        "do shell script {} with administrator privileges",
        applescript_string(command)
    )
}

/// AppleScript's "User canceled." error number, which `osascript` prints
/// when the password prompt is dismissed.
const USER_CANCELED: &str = "(-128)";

#[expect(
    clippy::disallowed_methods,
    reason = "osascript shows the administrator prompt and reports its outcome only on exit; the install runs off the main thread"
)]
fn run_admin_script(script: &str) -> Result<(), EscalationFailure> {
    debug_assert!(
        !is_main_thread(),
        "osascript waits for the password prompt; install off the main thread"
    );
    let output = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(script)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            EscalationFailure::Failed(format!("could not start osascript: {error}"))
        })?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.contains(USER_CANCELED) {
        Err(EscalationFailure::Cancelled)
    } else {
        Err(EscalationFailure::Failed(stderr.trim().to_owned()))
    }
}

// =========================================================
// Relaunch
// =========================================================

/// Waits up to 30 s for the process `$1` to exit, then runs `$2 "$3"`.
/// The paths arrive as arguments and are never part of the script text.
const RELAUNCH_SCRIPT: &str = r#"pid=$1; open=$2; bundle=$3; n=0; while kill -0 "$pid" 2>/dev/null && [ "$n" -lt 150 ]; do sleep 0.2; n=$((n+1)); done; exec "$open" "$bundle""#;

/// The arguments of `/bin/sh` for the relaunch helper.
fn relaunch_args(pid: u32, open: &Path, bundle: &Path) -> Vec<OsString> {
    vec![
        "-c".into(),
        RELAUNCH_SCRIPT.into(),
        // `$0` of the script.
        "sh".into(),
        pid.to_string().into(),
        open.as_os_str().to_owned(),
        bundle.as_os_str().to_owned(),
    ]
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
    /// Runs the swap or the moves as root. The current app is deleted only
    /// once the new one is in place, so a failure part way leaves it at
    /// `bundle` or at `backup`.
    fn install_as_admin(&self, staged: &Path, bundle: &Path, backup: &Path) -> PlatformResult<()> {
        log::debug!("the app's folder is not writable, asking for administrator rights");
        let command = privileged_install_command(bundle, staged, backup)
            .map_err(|message| self.not_replaced(bundle, backup, message))?;
        match (self.escalate)(&admin_script(&command)) {
            Ok(()) => Ok(()),
            // Nothing runs before the prompt is answered, so a cancelled
            // prompt leaves the app in place. Should the app still be
            // missing, the backup's place matters more than the cancel.
            Err(EscalationFailure::Cancelled) => {
                match keep_backup_if_not_restored(bundle, backup, self.fallback_dir.as_deref()) {
                    None => Err(PlatformError::Cancelled { operation: INSTALL }),
                    kept_backup => Err(PlatformError::NotReplaced {
                        operation: INSTALL,
                        message: "the administrator prompt was cancelled".into(),
                        kept_backup,
                    }),
                }
            }
            Err(EscalationFailure::Failed(message)) => {
                log::error!("the privileged install failed: {message}");
                Err(self.not_replaced(bundle, backup, message))
            }
        }
    }

    /// The error of a failed install, after moving a stranded backup to
    /// where the user can find it.
    fn not_replaced(&self, bundle: &Path, backup: &Path, message: String) -> PlatformError {
        PlatformError::NotReplaced {
            operation: INSTALL,
            message,
            kept_backup: keep_backup_if_not_restored(bundle, backup, self.fallback_dir.as_deref()),
        }
    }
}

impl BundleInstaller for MacBundleInstaller {
    fn locate(&self) -> PlatformResult<PathBuf> {
        debug_assert!(!is_main_thread(), "{LOCATE} belongs off the main thread");
        let executable = std::env::current_exe()
            .map_err(|error| PlatformError::failed(LOCATE, error.to_string()))?;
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

    fn verify_staged(&self, staged: &Path) -> PlatformResult<()> {
        debug_assert!(
            !is_main_thread(),
            "{VERIFY_STAGED} belongs off the main thread"
        );
        if !staged.is_absolute() {
            return Err(PlatformError::failed(
                VERIFY_STAGED,
                format!("{} is not an absolute path", staged.display()),
            ));
        }
        run_codesign(staged)
    }

    fn install(&self, staged: &Path, bundle: &Path) -> PlatformResult<()> {
        debug_assert!(!is_main_thread(), "{INSTALL} belongs off the main thread");
        let refuse = |message: String| PlatformError::NotReplaced {
            operation: INSTALL,
            message,
            kept_backup: None,
        };

        // Checks that leave everything untouched when they fail. A rename
        // across volumes would fail too, but only after the fallback had
        // started moving.
        for path in [staged, bundle] {
            if !path.is_absolute() {
                return Err(refuse(format!(
                    "{} is not an absolute path",
                    path.display()
                )));
            }
        }
        let staged_device = (self.device)(staged)
            .map_err(|error| refuse(format!("{}: {error}", staged.display())))?;
        let bundle_device = (self.device)(bundle)
            .map_err(|error| refuse(format!("{}: {error}", bundle.display())))?;
        if staged_device != bundle_device {
            return Err(refuse(format!(
                "{} is on another volume than {}",
                staged.display(),
                bundle.display()
            )));
        }
        let backup = backup_path(staged);
        if std::fs::symlink_metadata(&backup).is_ok() {
            return Err(refuse(format!("{} exists already", backup.display())));
        }

        // Swap where the file system can. Anything but a permission error
        // means it cannot (`ENOTSUP` on HFS+, other errors elsewhere), and
        // the two renames follow; a permission error needs the privileged
        // install instead.
        let moved = match swap_bundle(bundle, staged) {
            Err(error) if error.kind() != io::ErrorKind::PermissionDenied => {
                log::debug!("cannot swap the app bundles ({error}), moving them instead");
                replace_bundle(bundle, staged, &backup)
            }
            other => other,
        };
        match moved {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                self.install_as_admin(staged, bundle, &backup)?;
            }
            Err(error) => {
                log::error!("failed to install the update: {error}");
                return Err(self.not_replaced(bundle, &backup, error.to_string()));
            }
        }

        // The update is in place, and a failed touch does not change that.
        if let Err(error) = touch(bundle) {
            log::warn!("could not touch {}: {error}", bundle.display());
        }
        Ok(())
    }

    fn relaunch(&self, bundle: &Path) -> PlatformResult<()> {
        debug_assert!(!is_main_thread(), "{RELAUNCH} belongs off the main thread");
        // `open` would read a relative path starting with `-` as an option.
        if !bundle.is_absolute() {
            return Err(PlatformError::failed(
                RELAUNCH,
                format!("{} is not an absolute path", bundle.display()),
            ));
        }
        let args = relaunch_args(std::process::id(), Path::new("/usr/bin/open"), bundle);
        spawn_detached(&args).map_err(|error| {
            PlatformError::failed(
                RELAUNCH,
                format!("could not start the relaunch helper: {error}"),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Output;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, SystemTime};

    use super::*;

    // ---------------------------------------------------------
    // Helpers
    // ---------------------------------------------------------

    /// Runs a command the tests use to check what this file builds.
    #[expect(
        clippy::disallowed_methods,
        reason = "the tests run sh, osascript and codesign to prove the commands this file builds"
    )]
    fn run(command: &mut Command) -> Output {
        command.output().expect("the test command starts")
    }

    fn make_bundle(path: &Path, version: &str) {
        fs::create_dir_all(path).expect("the test bundle is created");
        fs::write(path.join("version"), version).expect("the version file is written");
    }

    fn version_of(path: &Path) -> String {
        fs::read_to_string(path.join("version")).expect("the bundle has a version file")
    }

    fn is_apfs(path: &Path) -> bool {
        let path = CString::new(path.as_os_str().as_bytes()).expect("a temp path has no NUL");
        // SAFETY: an all-zero `statfs` is a valid value for `statfs` to
        // overwrite.
        let mut stat: libc::statfs = unsafe { std::mem::zeroed() };
        // SAFETY: `path` is NUL-terminated and `stat` is a valid `statfs`
        // to write to.
        assert_eq!(unsafe { libc::statfs(path.as_ptr(), &mut stat) }, 0);
        // SAFETY: `f_fstypename` is a NUL-terminated string `statfs` filled.
        let name = unsafe { std::ffi::CStr::from_ptr(stat.f_fstypename.as_ptr()) };
        name.to_bytes() == b"apfs"
    }

    /// A directory whose name `sh` and AppleScript would both misread
    /// unquoted.
    fn hostile_dir() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("it's \"a\" \\ $(touch pwned) `touch pwned2`\n\t\r;touch pwned3 #")
            .tempdir()
            .expect("the hostile temp dir is created")
    }

    const HOSTILE_BUNDLE: &str = "Bob's \"App\" $(touch pwned4) \\\".app";

    /// Nothing named `pwned*` appeared in `dir`, the working directory of
    /// the commands under test.
    fn assert_not_pwned(dir: &Path) {
        let pwned: Vec<_> = fs::read_dir(dir)
            .expect("the test dir is readable")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("pwned"))
            .map(|entry| entry.file_name())
            .collect();
        assert!(pwned.is_empty(), "a path ran as code: {pwned:?}");
    }

    /// Makes a directory read-only for the test and writable again on drop,
    /// so the temp dir can be removed.
    struct ReadOnly<'a>(&'a Path);

    impl<'a> ReadOnly<'a> {
        fn new(dir: &'a Path) -> Self {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o555))
                .expect("the dir is made read-only");
            Self(dir)
        }
    }

    impl Drop for ReadOnly<'_> {
        fn drop(&mut self) {
            let _ = fs::set_permissions(self.0, fs::Permissions::from_mode(0o755));
        }
    }

    /// An installer whose administrator step is `escalate` and which keeps
    /// stranded backups in `fallback_dir`.
    fn installer_with(
        escalate: impl Fn(&str) -> Result<(), EscalationFailure> + Send + Sync + 'static,
        fallback_dir: Option<PathBuf>,
    ) -> MacBundleInstaller {
        MacBundleInstaller {
            escalate: Box::new(escalate),
            device: lstat_device,
            fallback_dir,
        }
    }

    fn never_escalates(_: &str) -> Result<(), EscalationFailure> {
        panic!("the install must not ask for administrator rights here")
    }

    /// An app folder with the installed bundle and a staging directory
    /// beside it holding the update, laid out as the engine leaves them.
    struct Layout {
        _dir: tempfile::TempDir,
        apps: PathBuf,
        bundle: PathBuf,
        stage: PathBuf,
        staged: PathBuf,
    }

    fn layout(dir: tempfile::TempDir, bundle_name: &str) -> Layout {
        let apps = dir.path().join("Applications");
        let bundle = apps.join(bundle_name);
        let stage = dir.path().join("stage");
        let staged = stage.join(bundle_name);
        make_bundle(&bundle, "old");
        make_bundle(&staged, "new");
        Layout {
            _dir: dir,
            apps,
            bundle,
            stage,
            staged,
        }
    }

    // ---------------------------------------------------------
    // Ported from tauri-plugin-updater 2.14.1
    // ---------------------------------------------------------

    #[test]
    fn replace_bundle_moves_the_staged_bundle_into_place() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bundle = dir.path().join("App.app");
        let staged = dir.path().join("staged");
        let backup = dir.path().join("backup");
        make_bundle(&bundle, "old");
        make_bundle(&staged, "new");

        replace_bundle(&bundle, &staged, &backup).expect("the moves succeed");

        assert_eq!(version_of(&bundle), "new");
        assert_eq!(version_of(&backup), "old");
        assert!(!staged.exists());
    }

    #[test]
    fn replace_bundle_restores_the_current_bundle_when_the_move_fails() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bundle = dir.path().join("App.app");
        let backup = dir.path().join("backup");
        make_bundle(&bundle, "old");
        let missing = dir.path().join("missing");

        let error = replace_bundle(&bundle, &missing, &backup).expect_err("nothing is staged");

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert_eq!(version_of(&bundle), "old");
        assert!(!backup.exists());
    }

    #[test]
    fn swap_bundle_exchanges_the_two_bundles_in_place() {
        let dir = tempfile::tempdir().expect("temp dir");
        // Off APFS the swap is not supported and the test proves nothing;
        // on APFS it has to work, or every install falls back.
        if !is_apfs(dir.path()) {
            return;
        }
        let bundle = dir.path().join("App.app");
        let staged = dir.path().join("staged");
        make_bundle(&bundle, "old");
        make_bundle(&staged, "new");

        swap_bundle(&bundle, &staged).expect("APFS swaps");

        assert_eq!(version_of(&bundle), "new");
        assert_eq!(version_of(&staged), "old");
    }

    /// Lays out the privileged install with hostile names inside `dir` and
    /// returns its command.
    fn stage_privileged_install(dir: &Path) -> String {
        let bundle = dir.join(HOSTILE_BUNDLE);
        let staged = dir.join("staged");
        make_bundle(&bundle, "old");
        make_bundle(&staged, "new");
        privileged_install_command(&bundle, &staged, &dir.join("backup"))
            .expect("absolute UTF-8 paths are accepted")
    }

    fn assert_privileged_install_moved(dir: &Path) {
        assert_eq!(version_of(&dir.join(HOSTILE_BUNDLE)), "new");
        assert!(!dir.join("staged").exists());
        assert!(!dir.join("backup").exists());
        assert_not_pwned(dir);
    }

    #[test]
    fn privileged_install_command_quotes_every_path() {
        let dir = hostile_dir();
        let command = stage_privileged_install(dir.path());

        let output = run(Command::new("/bin/sh")
            .arg("-c")
            .arg(&command)
            .current_dir(dir.path()));

        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_privileged_install_moved(dir.path());
    }

    /// The command wrapped as the install hands it to AppleScript, only
    /// without `with administrator privileges`, so it runs without a
    /// prompt.
    #[test]
    fn privileged_install_script_quotes_every_path() {
        let dir = hostile_dir();
        let command = stage_privileged_install(dir.path());
        let script = admin_script(&command);
        let script = script
            .strip_suffix(" with administrator privileges")
            .expect("the script asks for administrator rights");

        let output = run(Command::new("/usr/bin/osascript")
            .arg("-e")
            .arg(script)
            .current_dir(dir.path()));

        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_privileged_install_moved(dir.path());

        // `do shell script` runs in osascript's working directory, so a
        // path that escaped its quotes would have left its file in `dir`.
        run(Command::new("/usr/bin/osascript")
            .arg("-e")
            .arg("do shell script \"touch canary\"")
            .current_dir(dir.path()));
        assert!(dir.path().join("canary").exists());
    }

    /// The privileged install swaps where the file system can, so on APFS it
    /// never touches the backup: one in a missing directory must not matter.
    #[test]
    fn privileged_install_command_swaps_the_bundles() {
        let dir = tempfile::tempdir().expect("temp dir");
        if !is_apfs(dir.path()) {
            return;
        }
        let bundle = dir.path().join("App.app");
        let staged = dir.path().join("staged");
        make_bundle(&bundle, "old");
        make_bundle(&staged, "new");
        let backup = dir.path().join("missing").join("backup");
        let command =
            privileged_install_command(&bundle, &staged, &backup).expect("paths are accepted");

        let output = run(Command::new("/bin/sh").arg("-c").arg(command));

        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(version_of(&bundle), "new");
        assert!(!staged.exists());
    }

    /// The privileged command with its swap answering `failed`, as it does
    /// off APFS: `sh -c 'echo failed'` takes the swap's arguments as its
    /// own `$0`, `$1` and `$2` and ignores them.
    fn command_whose_swap_fails(command: &str) -> String {
        let swap = "/usr/bin/osascript -l JavaScript -e";
        assert!(
            command.contains(swap),
            "the command swaps through osascript"
        );
        command.replacen(swap, "/bin/sh -c 'echo failed'", 1)
    }

    #[test]
    fn privileged_install_command_moves_the_bundles_where_the_swap_fails() {
        let dir = hostile_dir();
        let command = command_whose_swap_fails(&stage_privileged_install(dir.path()));

        let output = run(Command::new("/bin/sh")
            .arg("-c")
            .arg(&command)
            .current_dir(dir.path()));

        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_privileged_install_moved(dir.path());
    }

    #[test]
    fn privileged_install_command_puts_the_app_back_when_the_move_fails() {
        let dir = hostile_dir();
        let command = command_whose_swap_fails(&stage_privileged_install(dir.path()));
        fs::remove_dir_all(dir.path().join("staged")).expect("staged removed");

        let output = run(Command::new("/bin/sh")
            .arg("-c")
            .arg(&command)
            .current_dir(dir.path()));

        assert!(!output.status.success());
        assert_eq!(version_of(&dir.path().join(HOSTILE_BUNDLE)), "old");
        assert!(!dir.path().join("backup").exists());
        assert_not_pwned(dir.path());
    }

    #[test]
    fn privileged_install_command_fails_when_the_swap_gives_no_answer() {
        let dir = hostile_dir();
        let command = stage_privileged_install(dir.path()).replacen(
            "/usr/bin/osascript -l JavaScript -e",
            "/usr/bin/false",
            1,
        );

        let output = run(Command::new("/bin/sh")
            .arg("-c")
            .arg(&command)
            .current_dir(dir.path()));

        assert!(!output.status.success());
        assert_eq!(version_of(&dir.path().join(HOSTILE_BUNDLE)), "old");
        assert_eq!(version_of(&dir.path().join("staged")), "new");
    }

    #[test]
    fn keeps_the_backup_when_the_previous_app_was_not_restored() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bundle = dir.path().join("App.app");
        let backup = dir.path().join("stage").join("App.app.previous");
        make_bundle(&backup, "old");

        let kept = keep_backup_if_not_restored(&bundle, &backup, None);

        let expected = dir.path().join("App (previous version).app");
        assert_eq!(kept.as_deref(), Some(expected.as_path()));
        assert_eq!(version_of(&expected), "old");
        assert!(!backup.exists());
    }

    #[test]
    fn moves_the_backup_to_the_fallback_dir_when_it_cannot_go_next_to_the_app() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bundle = dir.path().join("App.app");
        fs::write(dir.path().join("App (previous version).app"), "other").expect("blocker");
        let backup = dir.path().join("stage").join("App.app.previous");
        make_bundle(&backup, "old");
        let fallback = tempfile::tempdir_in(dir.path()).expect("fallback dir");

        let kept = keep_backup_if_not_restored(&bundle, &backup, Some(fallback.path()));

        let expected = fallback.path().join("App (previous version).app");
        assert_eq!(kept.as_deref(), Some(expected.as_path()));
        assert_eq!(version_of(&expected), "old");
    }

    #[test]
    fn keeps_the_backup_in_place_when_it_cannot_be_moved() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bundle = dir.path().join("App.app");
        // A file where the backup would go next to the app, which must not
        // be replaced.
        fs::write(dir.path().join("App (previous version).app"), "other").expect("blocker");
        let backup = dir.path().join("stage").join("App.app.previous");
        make_bundle(&backup, "old");
        let missing = dir.path().join("missing");

        let kept = keep_backup_if_not_restored(&bundle, &backup, Some(&missing));

        assert_eq!(kept.as_deref(), Some(backup.as_path()));
        assert_eq!(version_of(&backup), "old");
        assert_eq!(
            fs::read_to_string(dir.path().join("App (previous version).app")).expect("blocker"),
            "other"
        );
    }

    #[test]
    fn reports_no_backup_when_the_previous_app_is_in_place() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bundle = dir.path().join("App.app");
        make_bundle(&bundle, "old");
        let backup = dir.path().join("stage").join("App.app.previous");
        make_bundle(&backup, "stale");

        assert_eq!(keep_backup_if_not_restored(&bundle, &backup, None), None);
        assert!(
            backup.exists(),
            "the engine deletes the staging dir, not this"
        );
    }

    #[test]
    fn reports_no_backup_when_there_is_none() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bundle = dir.path().join("App.app");
        let backup = dir.path().join("stage").join("App.app.previous");

        assert_eq!(keep_backup_if_not_restored(&bundle, &backup, None), None);
    }

    // ---------------------------------------------------------
    // Quoting
    // ---------------------------------------------------------

    #[test]
    fn sh_quote_wraps_in_single_quotes_and_escapes_single_quotes() {
        assert_eq!(sh_quote("/Applications/T.app"), "'/Applications/T.app'");
        assert_eq!(sh_quote("Bob's"), r"'Bob'\''s'");
        assert_eq!(sh_quote("$(x) `y` \"z\" \\"), "'$(x) `y` \"z\" \\'");
        assert_eq!(sh_quote(""), "''");
    }

    #[test]
    fn applescript_string_escapes_backslashes_and_double_quotes() {
        assert_eq!(applescript_string("plain"), "\"plain\"");
        assert_eq!(applescript_string(r#"a "b" \c"#), r#""a \"b\" \\c""#);
        // A backslash before a quote must not end up escaping the closing
        // quote of the escaped quote.
        assert_eq!(applescript_string("\\\""), r#""\\\"""#);
    }

    #[test]
    fn admin_script_asks_for_administrator_rights_around_the_quoted_command() {
        assert_eq!(
            admin_script("mv 'a' \"b\""),
            r#"do shell script "mv 'a' \"b\"" with administrator privileges"#
        );
    }

    #[test]
    fn privileged_install_command_refuses_relative_paths() {
        let absolute = Path::new("/Applications/T.app");
        let relative = Path::new("-rf");
        assert!(privileged_install_command(relative, absolute, absolute).is_err());
        assert!(privileged_install_command(absolute, relative, absolute).is_err());
        assert!(privileged_install_command(absolute, absolute, relative).is_err());
    }

    #[test]
    fn privileged_install_command_refuses_paths_that_are_not_utf8() {
        let absolute = Path::new("/Applications/T.app");
        let not_utf8 = PathBuf::from(std::ffi::OsStr::from_bytes(b"/Applications/T\xff.app"));
        assert!(privileged_install_command(&not_utf8, absolute, absolute).is_err());
        assert!(privileged_install_command(absolute, &not_utf8, absolute).is_err());
        assert!(privileged_install_command(absolute, absolute, &not_utf8).is_err());
    }

    // ---------------------------------------------------------
    // Locate and staging root
    // ---------------------------------------------------------

    #[test]
    fn bundle_of_an_executable_inside_an_app() {
        assert_eq!(
            bundle_of_executable(Path::new(
                "/Applications/Torchsnap.app/Contents/MacOS/torchsnap"
            )),
            Some(PathBuf::from("/Applications/Torchsnap.app"))
        );
    }

    #[test]
    fn no_bundle_for_a_cargo_run_executable() {
        assert_eq!(
            bundle_of_executable(Path::new("/Users/me/torchsnap/target/debug/torchsnap")),
            None
        );
    }

    #[test]
    fn no_bundle_without_the_app_extension_or_the_contents_layout() {
        assert_eq!(
            bundle_of_executable(Path::new("/opt/Torchsnap/Contents/MacOS/torchsnap")),
            None
        );
        assert_eq!(
            bundle_of_executable(Path::new("/Applications/Torchsnap.app/MacOS/torchsnap")),
            None
        );
        assert_eq!(
            bundle_of_executable(Path::new(
                "/Applications/Torchsnap.app/Contents/Resources/torchsnap"
            )),
            None
        );
        assert_eq!(bundle_of_executable(Path::new("/")), None);
    }

    #[test]
    fn locate_follows_a_symlinked_executable_into_its_bundle() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bundle = dir.path().join("Torchsnap.app");
        let executable = bundle.join("Contents/MacOS/torchsnap");
        fs::create_dir_all(executable.parent().expect("has a parent")).expect("bundle dirs");
        fs::write(&executable, "").expect("executable");
        let link = dir.path().join("torchsnap");
        std::os::unix::fs::symlink(&executable, &link).expect("symlink");

        let located = locate_from(&link).expect("the link leads into a bundle");

        assert_eq!(located, fs::canonicalize(&bundle).expect("bundle exists"));
    }

    #[test]
    fn locate_keeps_the_path_of_an_executable_inside_a_bundle() {
        // No canonicalization when the path is inside a bundle: core's
        // location rules and the swap act on the path the system used.
        let located = locate_from(Path::new(
            "/Applications/Torchsnap.app/Contents/MacOS/torchsnap",
        ))
        .expect("inside a bundle");
        assert_eq!(located, Path::new("/Applications/Torchsnap.app"));
    }

    #[test]
    fn locate_refuses_an_executable_outside_a_bundle() {
        let error = locate_from(Path::new("/Users/me/torchsnap/target/debug/torchsnap"))
            .expect_err("not in a bundle");
        assert!(matches!(
            error,
            PlatformError::Failed {
                operation: LOCATE,
                ..
            }
        ));
    }

    /// Device ids by path for the staging root tests: `/app` and `/tmp`
    /// share device 1, `/other` is device 2.
    fn fake_device(path: &Path) -> io::Result<u64> {
        if path.starts_with("/other") {
            Ok(2)
        } else if path.starts_with("/app") || path.starts_with("/tmp") {
            Ok(1)
        } else {
            Err(io::Error::from(io::ErrorKind::NotFound))
        }
    }

    #[test]
    fn staging_root_takes_the_first_candidate_on_the_apps_device() {
        let root = staging_root_among(
            Path::new("/app/Torchsnap.app"),
            &[PathBuf::from("/tmp"), PathBuf::from("/app")],
            fake_device,
        );
        assert_eq!(root, Ok(PathBuf::from("/tmp")));
    }

    #[test]
    fn staging_root_skips_a_temp_dir_on_another_volume() {
        let root = staging_root_among(
            Path::new("/app/Torchsnap.app"),
            &[
                PathBuf::from("/other/tmp"),
                PathBuf::from("/missing"),
                PathBuf::from("/app"),
            ],
            fake_device,
        );
        assert_eq!(root, Ok(PathBuf::from("/app")));
    }

    #[test]
    fn staging_root_fails_when_no_candidate_is_on_the_apps_device() {
        let root = staging_root_among(
            Path::new("/app/Torchsnap.app"),
            &[PathBuf::from("/other/tmp")],
            fake_device,
        );
        assert!(matches!(
            root,
            Err(PlatformError::Failed {
                operation: STAGING_ROOT,
                ..
            })
        ));
    }

    #[test]
    fn staging_root_fails_for_a_missing_bundle() {
        let root = staging_root_among(
            Path::new("/missing/T.app"),
            &[PathBuf::from("/tmp")],
            fake_device,
        );
        assert!(matches!(
            root,
            Err(PlatformError::Failed {
                operation: STAGING_ROOT,
                ..
            })
        ));
    }

    #[test]
    fn staging_root_of_a_real_bundle_is_on_its_volume() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bundle = dir.path().join("T.app");
        make_bundle(&bundle, "old");
        let root = MacBundleInstaller::new()
            .staging_root(&bundle)
            .expect("a root exists");
        assert_eq!(
            lstat_device(&root).expect("root exists"),
            lstat_device(&bundle).expect("bundle exists")
        );
    }

    // ---------------------------------------------------------
    // Install
    // ---------------------------------------------------------

    #[test]
    fn install_puts_the_staged_bundle_in_place_and_touches_it() {
        let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
        let past = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        fs::File::open(&paths.staged)
            .and_then(|dir| dir.set_modified(past))
            .expect("mtime set");
        let installer = installer_with(never_escalates, None);

        installer
            .install(&paths.staged, &paths.bundle)
            .expect("the install succeeds");

        assert_eq!(version_of(&paths.bundle), "new");
        let modified = fs::metadata(&paths.bundle)
            .and_then(|meta| meta.modified())
            .expect("mtime readable");
        assert!(modified > past, "the bundle was touched");
        // The previous app is in the staging directory, which the engine
        // deletes: swapped into the staged path on APFS, moved to the
        // backup elsewhere.
        let previous = if paths.staged.exists() {
            paths.staged.clone()
        } else {
            backup_path(&paths.staged)
        };
        assert_eq!(version_of(&previous), "old");
        assert!(previous.starts_with(&paths.stage));
    }

    #[test]
    fn install_with_hostile_names_puts_the_staged_bundle_in_place() {
        let dir = hostile_dir();
        let paths = layout(dir, HOSTILE_BUNDLE);
        installer_with(never_escalates, None)
            .install(&paths.staged, &paths.bundle)
            .expect("the install succeeds");
        assert_eq!(version_of(&paths.bundle), "new");
    }

    #[test]
    fn install_refuses_relative_paths_before_touching_anything() {
        let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
        let installer = installer_with(never_escalates, None);

        let error = installer
            .install(Path::new("stage/Torchsnap.app"), &paths.bundle)
            .expect_err("relative staged path");

        assert!(matches!(
            error,
            PlatformError::NotReplaced {
                kept_backup: None,
                ..
            }
        ));
        assert_eq!(version_of(&paths.bundle), "old");
        assert_eq!(version_of(&paths.staged), "new");
    }

    #[test]
    fn install_rejects_a_staged_bundle_on_another_volume_before_any_rename() {
        let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
        let installer = MacBundleInstaller {
            escalate: Box::new(never_escalates),
            device: |path| {
                if path.ends_with("stage/Torchsnap.app") {
                    Ok(2)
                } else {
                    lstat_device(path)
                }
            },
            fallback_dir: None,
        };

        let error = installer
            .install(&paths.staged, &paths.bundle)
            .expect_err("different volumes");

        assert!(matches!(
            error,
            PlatformError::NotReplaced {
                kept_backup: None,
                ..
            }
        ));
        assert_eq!(version_of(&paths.bundle), "old");
        assert_eq!(version_of(&paths.staged), "new");
        assert!(!backup_path(&paths.staged).exists());
    }

    #[test]
    fn install_refuses_when_a_backup_is_in_the_way() {
        let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
        make_bundle(&backup_path(&paths.staged), "stale");
        let installer = installer_with(never_escalates, None);

        let error = installer
            .install(&paths.staged, &paths.bundle)
            .expect_err("backup in the way");

        assert!(matches!(
            error,
            PlatformError::NotReplaced {
                kept_backup: None,
                ..
            }
        ));
        assert_eq!(version_of(&paths.bundle), "old");
        assert_eq!(version_of(&paths.staged), "new");
        assert_eq!(version_of(&backup_path(&paths.staged)), "stale");
    }

    #[test]
    fn install_fails_cleanly_when_nothing_is_staged() {
        let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
        fs::remove_dir_all(&paths.staged).expect("staged removed");
        let installer = installer_with(never_escalates, None);

        let error = installer
            .install(&paths.staged, &paths.bundle)
            .expect_err("nothing staged");

        assert!(matches!(
            error,
            PlatformError::NotReplaced {
                kept_backup: None,
                ..
            }
        ));
        assert_eq!(version_of(&paths.bundle), "old");
    }

    /// The scripts an administrator step was given, in order.
    type Scripts = Arc<Mutex<Vec<String>>>;

    /// Records each script the administrator step was given and answers
    /// with `answer`.
    fn recording_escalation(
        answer: Result<(), EscalationFailure>,
    ) -> (
        Scripts,
        impl Fn(&str) -> Result<(), EscalationFailure> + Send + Sync,
    ) {
        let scripts = Arc::new(Mutex::new(Vec::new()));
        let recorded = scripts.clone();
        let escalate = move |script: &str| {
            recorded
                .lock()
                .expect("not poisoned")
                .push(script.to_owned());
            answer.clone()
        };
        (scripts, escalate)
    }

    #[test]
    fn install_asks_for_administrator_rights_when_the_app_folder_is_read_only() {
        let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
        let (scripts, escalate) = recording_escalation(Err(EscalationFailure::Cancelled));
        let installer = installer_with(escalate, None);

        let result = {
            let _read_only = ReadOnly::new(&paths.apps);
            installer.install(&paths.staged, &paths.bundle)
        };

        assert_eq!(result, Err(PlatformError::Cancelled { operation: INSTALL }));
        let scripts = scripts.lock().expect("not poisoned");
        let expected =
            privileged_install_command(&paths.bundle, &paths.staged, &backup_path(&paths.staged))
                .expect("paths are accepted");
        assert_eq!(*scripts, [admin_script(&expected)]);
        assert_eq!(version_of(&paths.bundle), "old");
        assert_eq!(version_of(&paths.staged), "new");
    }

    #[test]
    fn install_reports_a_failed_administrator_step_without_a_backup_when_nothing_moved() {
        let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
        let (_, escalate) = recording_escalation(Err(EscalationFailure::Failed("exit 1".into())));
        let installer = installer_with(escalate, None);

        let result = {
            let _read_only = ReadOnly::new(&paths.apps);
            installer.install(&paths.staged, &paths.bundle)
        };

        assert_eq!(
            result,
            Err(PlatformError::NotReplaced {
                operation: INSTALL,
                message: "exit 1".into(),
                kept_backup: None,
            })
        );
        assert_eq!(version_of(&paths.bundle), "old");
    }

    /// The administrator step as a successful prompt leaves it: the
    /// command runs with write access to the app folder, through
    /// AppleScript without the prompt clause.
    #[test]
    fn install_completes_through_the_administrator_step() {
        let paths = layout(hostile_dir(), HOSTILE_BUNDLE);
        let apps = paths.apps.clone();
        let installer = installer_with(
            move |script: &str| {
                fs::set_permissions(&apps, fs::Permissions::from_mode(0o755))
                    .expect("the dir is made writable");
                let script = script
                    .strip_suffix(" with administrator privileges")
                    .expect("the script asks for administrator rights");
                let output = run(Command::new("/usr/bin/osascript")
                    .arg("-e")
                    .arg(script)
                    .current_dir(&apps));
                if output.status.success() {
                    Ok(())
                } else {
                    Err(EscalationFailure::Failed(
                        String::from_utf8_lossy(&output.stderr).into_owned(),
                    ))
                }
            },
            None,
        );

        let result = {
            let _read_only = ReadOnly::new(&paths.apps);
            installer.install(&paths.staged, &paths.bundle)
        };

        assert_eq!(result, Ok(()));
        assert_eq!(version_of(&paths.bundle), "new");
        assert!(!paths.staged.exists());
        assert!(!backup_path(&paths.staged).exists());
        assert_not_pwned(&paths.apps);
    }

    #[test]
    fn install_moves_a_stranded_backup_next_to_the_app() {
        // The administrator step moved the current app to the backup and
        // then failed, as `mv` of the new app can.
        let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
        let bundle = paths.bundle.clone();
        let backup = backup_path(&paths.staged);
        let apps = paths.apps.clone();
        let installer = installer_with(
            move |_: &str| {
                fs::set_permissions(&apps, fs::Permissions::from_mode(0o755))
                    .expect("the dir is made writable");
                fs::rename(&bundle, &backup).expect("the app moves to the backup");
                Err(EscalationFailure::Failed("mv failed".into()))
            },
            None,
        );

        let result = {
            let _read_only = ReadOnly::new(&paths.apps);
            installer.install(&paths.staged, &paths.bundle)
        };

        let kept = paths.apps.join("Torchsnap (previous version).app");
        assert_eq!(
            result,
            Err(PlatformError::NotReplaced {
                operation: INSTALL,
                message: "mv failed".into(),
                kept_backup: Some(kept.clone()),
            })
        );
        assert_eq!(version_of(&kept), "old");
    }

    #[test]
    fn touch_sets_the_modification_time_to_now() {
        let dir = tempfile::tempdir().expect("temp dir");
        let past = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        fs::File::open(dir.path())
            .and_then(|file| file.set_modified(past))
            .expect("mtime set");

        touch(dir.path()).expect("touch succeeds");

        let modified = fs::metadata(dir.path())
            .and_then(|meta| meta.modified())
            .expect("mtime readable");
        assert!(modified > past);
    }

    #[test]
    fn touch_reports_a_missing_path() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert!(touch(&dir.path().join("missing")).is_err());
    }

    // ---------------------------------------------------------
    // Code signature
    // ---------------------------------------------------------

    /// A minimal bundle around a copy of `/usr/bin/true`, signed ad hoc.
    fn signed_bundle(dir: &Path) -> PathBuf {
        let bundle = dir.join("Signed.app");
        let macos = bundle.join("Contents/MacOS");
        fs::create_dir_all(&macos).expect("bundle dirs");
        fs::copy("/usr/bin/true", macos.join("signed")).expect("executable copied");
        fs::write(
            bundle.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>signed</string>
<key>CFBundleIdentifier</key><string>app.torchsnap.test-signed</string>
</dict></plist>
"#,
        )
        .expect("Info.plist written");
        let output = run(Command::new("/usr/bin/codesign")
            .args(["--force", "--deep", "--sign", "-"])
            .arg(&bundle));
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        bundle
    }

    #[test]
    fn verify_staged_accepts_a_signed_bundle() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bundle = signed_bundle(dir.path());
        assert_eq!(MacBundleInstaller::new().verify_staged(&bundle), Ok(()));
    }

    #[test]
    fn verify_staged_rejects_a_modified_bundle() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bundle = signed_bundle(dir.path());
        fs::write(bundle.join("Contents/MacOS/extra"), "added after signing").expect("tampered");
        let result = MacBundleInstaller::new().verify_staged(&bundle);
        assert!(matches!(
            result,
            Err(PlatformError::Failed {
                operation: VERIFY_STAGED,
                ..
            })
        ));
    }

    #[test]
    fn verify_staged_rejects_an_unsigned_bundle() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bundle = dir.path().join("Unsigned.app");
        make_bundle(&bundle, "new");
        let result = MacBundleInstaller::new().verify_staged(&bundle);
        assert!(matches!(
            result,
            Err(PlatformError::Failed {
                operation: VERIFY_STAGED,
                ..
            })
        ));
    }

    #[test]
    fn verify_staged_refuses_a_relative_path() {
        let result = MacBundleInstaller::new().verify_staged(Path::new("Torchsnap.app"));
        assert!(matches!(
            result,
            Err(PlatformError::Failed {
                operation: VERIFY_STAGED,
                ..
            })
        ));
    }

    // ---------------------------------------------------------
    // Relaunch
    // ---------------------------------------------------------

    #[test]
    fn relaunch_passes_the_bundle_as_an_argument_never_in_the_script() {
        let bundle = Path::new("/Applications/Bob's \"App\" $(touch pwned).app");
        let args = relaunch_args(4242, Path::new("/usr/bin/open"), bundle);
        assert_eq!(
            args,
            [
                OsString::from("-c"),
                OsString::from(RELAUNCH_SCRIPT),
                OsString::from("sh"),
                OsString::from("4242"),
                OsString::from("/usr/bin/open"),
                bundle.as_os_str().to_owned(),
            ]
        );
        assert!(!RELAUNCH_SCRIPT.contains("Applications"));
    }

    /// Runs the helper in the foreground for a process that has exited,
    /// with `/bin/sh` as the opener and a script with a hostile name as the
    /// bundle, which leaves a marker when it runs.
    #[test]
    fn relaunch_helper_opens_the_bundle_once_the_process_has_exited() {
        let dir = hostile_dir();
        let bundle = dir.path().join(HOSTILE_BUNDLE);
        fs::write(&bundle, "touch opened\n").expect("stand-in bundle written");
        // Above macOS's highest pid, so no such process exists and the
        // helper does not wait.
        let gone = 999_999;

        let output = run(Command::new("/bin/sh")
            .args(relaunch_args(gone, Path::new("/bin/sh"), &bundle))
            .current_dir(dir.path()));

        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(dir.path().join("opened").exists());
        assert_not_pwned(dir.path());
    }

    #[test]
    fn relaunch_refuses_a_relative_path() {
        let result = MacBundleInstaller::new().relaunch(Path::new("-a Calculator"));
        assert!(matches!(
            result,
            Err(PlatformError::Failed {
                operation: RELAUNCH,
                ..
            })
        ));
    }
}
