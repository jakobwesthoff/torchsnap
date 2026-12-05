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
//! 3. Where the user may not write the app's folder, a command run as root
//!    through `osascript` and its administrator prompt copies the staged
//!    bundle into a root-owned directory next to the app, checks the copy's
//!    signature and swaps or moves the copy in. The staged bundle itself
//!    stays where any process of the user could change it.
//! 4. If a failure leaves the previous app outside its place, it is moved
//!    to `<Name> (previous version).app` and the error names it.
//!
//! The signature check takes a [`SignaturePolicy`]: a release accepts only
//! a bundle that satisfies the running app's designated requirement.
//!
//! The privileged step builds a shell command from paths and the
//! requirement, so text that escapes its quotes runs code as root. Every
//! value is single-quoted for `sh`, the command is escaped as an
//! AppleScript string literal, and paths must be absolute UTF-8; the tests
//! run the command with hostile paths and requirements.

use std::ffi::{CString, OsString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use anyhow::Context as _;

use crate::{
    BundleInstaller, Cause, PlatformError, PlatformResult, SignaturePolicy, macos::is_main_thread,
};

const LOCATE: &str = "BundleInstaller::locate";
const STAGING_ROOT: &str = "BundleInstaller::staging_root";
const VOLUME_IS_READ_ONLY: &str = "BundleInstaller::volume_is_read_only";
const VOLUME_IS_DISK_IMAGE: &str = "BundleInstaller::volume_is_disk_image";
const VERIFY_STAGED: &str = "BundleInstaller::verify_staged";
const INSTALL: &str = "BundleInstaller::install";
const RELAUNCH: &str = "BundleInstaller::relaunch";

/// How the administrator step ended when it did not install.
#[derive(Debug, thiserror::Error)]
enum EscalationFailure {
    /// The user dismissed the password prompt; nothing ran.
    #[error("the administrator prompt was cancelled")]
    Cancelled,
    /// The prompt or the command failed; the cause is for the log.
    #[error("the administrator step failed")]
    Failed(#[source] anyhow::Error),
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
    /// The running app's designated requirement as text. Injected so tests
    /// can name the requirement of a bundle they signed.
    designated_requirement: fn() -> anyhow::Result<String>,
}

impl MacBundleInstaller {
    pub fn new() -> Self {
        Self {
            escalate: Box::new(run_admin_script),
            device: lstat_device,
            fallback_dir: std::env::var_os("HOME").map(PathBuf::from),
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
    let name: Vec<u8> = stat.f_mntfromname.iter().map(|&c| c as u8).collect();
    let source = std::ffi::CStr::from_bytes_until_nul(&name)
        .context("the volume's source has no end")?
        .to_string_lossy()
        .into_owned();
    Ok(Volume {
        flags: stat.f_flags,
        source,
    })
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
    reason = "codesign reports a bad signature only through its exit status and stderr, and osascript reports the administrator prompt only on exit; the install runs off the main thread"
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
        restore_backup(backup, bundle);
        return Err(error);
    }
    Ok(())
}

/// Puts `backup` back to `bundle` after a failed move. Best effort: the
/// error worth returning is the failed move. If the undo fails too, the
/// install reports where the backup is, and the log has the reason it did
/// not go back.
fn restore_backup(backup: &Path, bundle: &Path) {
    if let Err(error) = std::fs::rename(backup, bundle) {
        log::warn!(
            "could not put {} back to {}: {error}",
            backup.display(),
            bundle.display()
        );
    }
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

/// Where the privileged install leaves the previous app when it can
/// neither finish nor undo the moves: `<Name> (previous version).app`
/// next to `bundle`.
fn privileged_kept_path(bundle: &Path) -> PathBuf {
    let mut name = bundle.file_stem().unwrap_or_default().to_os_string();
    name.push(" (previous version)");
    if let Some(extension) = bundle.extension() {
        name.push(".");
        name.push(extension);
    }
    bundle.with_file_name(name)
}

/// The shell command the privileged install runs as root. The staged
/// bundle lives in the user's temp folder, where any process of the user
/// can change it while the password prompt is open, so root never moves
/// or deletes anything there and installs only a copy it checked itself:
///
/// 1. Work directories that killed runs left next to `bundle` are
///    removed, if they are root's (`0700`) and no symlinks.
/// 2. `mktemp` makes a work directory next to `bundle`, on its volume,
///    owned by root and closed to everyone else (`0700`). Everything
///    after runs inside it by relative paths, so renaming the directory
///    from outside changes nothing.
/// 3. `ditto` copies the staged bundle, which must be a directory and no
///    symlink, into it as new files, without ACLs, extended attributes
///    and resource forks.
/// 4. The copy loses its BSD file flags, gets the owner and group of the
///    installed `bundle` and loses group and world write and the setuid
///    and setgid bits, which a code signature does not cover.
/// 5. `codesign` checks the copy, against `requirement` if one is given,
///    and its `CFBundleShortVersionString` must be `version`, so another
///    genuine release cannot take the update's place.
/// 6. The copy is swapped in like [`swap_bundle`], or where the file
///    system cannot swap, moved in like [`replace_bundle`]. A move that
///    can be neither finished nor undone leaves the previous app at
///    `kept`, if nothing is there, else in the work directory, which the
///    error output names.
/// 7. The work directory is removed with the previous app in it. This
///    step cannot fail the install: the update is in place by then.
///
/// Refuses paths that are relative (a leading `-` would read as an option)
/// or not UTF-8 (a lossy conversion would name another path), and an empty
/// `version`.
fn privileged_install_command(
    bundle: &Path,
    staged: &Path,
    kept: &Path,
    version: &str,
    requirement: Option<&str>,
) -> anyhow::Result<String> {
    let quoted = |path: &Path| {
        anyhow::ensure!(
            path.is_absolute(),
            "{} is not an absolute path",
            path.display()
        );
        path.to_str()
            .map(sh_quote)
            .ok_or_else(|| anyhow::anyhow!("{} is not valid UTF-8", path.display()))
    };
    anyhow::ensure!(!version.is_empty(), "the signed version is empty");
    let Some(parent) = bundle.parent() else {
        anyhow::bail!("{} has no parent folder", bundle.display());
    };
    let template = quoted(&parent.join(".torchsnap-update.XXXXXX"))?;
    // The pattern stays outside the quotes so the shell expands it.
    let stale = format!("{}/.torchsnap-update.*", quoted(parent)?);
    let version = sh_quote(version);
    let bundle = quoted(bundle)?;
    let staged = quoted(staged)?;
    let kept = quoted(kept)?;
    let swap = sh_quote(SWAP_BUNDLE_JXA);
    let requirement = requirement
        .map(|requirement| format!(" -R {}", sh_quote(&format!("={requirement}"))))
        .unwrap_or_default();

    Ok([
        "umask 077".to_owned(),
        // Work directories of runs that were killed: root's own, at depth
        // one. A symlink or someone else's directory stays.
        format!(
            "for d in {stale}; do [ -d \"$d\" ] && [ ! -L \"$d\" ] && \
             [ \"$(/usr/bin/stat -f %u:%Lp \"$d\")\" = 0:700 ] && /bin/rm -rf \"$d\"; done"
        ),
        format!("t=$(/usr/bin/mktemp -d {template}) || exit 1"),
        "cd \"$t\" || exit 1".to_owned(),
        // Another directory put in the work directory's place before the
        // `cd` is not root's to fill or remove.
        "[ \"$(/usr/bin/stat -f %u:%Lp .)\" = 0:700 ] || exit 1".to_owned(),
        // `rmdir` removes neither a symlink nor a directory with content.
        "cleanup() { /bin/rm -rf ./new.app ./previous.app; cd / && /bin/rmdir \"$t\"; }".to_owned(),
        "fail() { cleanup; exit 1; }".to_owned(),
        format!("owner=$(/usr/bin/stat -f %u:%g {bundle}) || fail"),
        // `ditto` copies what a symlink points to. The version check below
        // catches a swap after this test.
        format!("[ -d {staged} ] && [ ! -L {staged} ] || fail"),
        format!("/usr/bin/ditto --norsrc --noextattr --noacl {staged} ./new.app || fail"),
        "[ -d ./new.app ] && [ ! -L ./new.app ] || fail".to_owned(),
        // `ditto` keeps BSD flags; an immutable file would stop `chown` and
        // the cleanup.
        "/usr/bin/chflags -R -P 0 ./new.app || fail".to_owned(),
        "/usr/sbin/chown -R -P \"$owner\" ./new.app || fail".to_owned(),
        "/bin/chmod -R -P go-w,ug-s ./new.app || fail".to_owned(),
        format!("/usr/bin/codesign --verify --deep --strict{requirement} ./new.app || fail"),
        // A genuine release of another version passes the signature check;
        // only the signed version may be installed.
        format!(
            "[ \"$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' \
             ./new.app/Contents/Info.plist)\" = {version} ] || fail"
        ),
        format!(
            "case \"$(/usr/bin/osascript -l JavaScript -e {swap} ./new.app {bundle} 2>/dev/null)\" in"
        ),
        "swapped) ;;".to_owned(),
        "failed)".to_owned(),
        format!("/bin/mv -f {bundle} ./previous.app || fail"),
        // With `-h`, a symlink at the target is never followed into the
        // directory it points to.
        format!("if ! /bin/mv -f -h ./new.app {bundle}; then"),
        format!("/bin/mv -f -h ./previous.app {bundle} && fail"),
        format!(
            "if [ ! -e {kept} ] && [ ! -L {kept} ] && /bin/mv -h ./previous.app {kept}; then cleanup; \
             else echo \"the previous version is in $t\" >&2; fi"
        ),
        "exit 1".to_owned(),
        "fi;;".to_owned(),
        "*) fail;;".to_owned(),
        "esac".to_owned(),
        "cleanup".to_owned(),
        "exit 0".to_owned(),
    ]
    .join("\n"))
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

fn run_admin_script(script: &str) -> Result<(), EscalationFailure> {
    debug_assert!(
        !is_main_thread(),
        "osascript waits for the password prompt; install off the main thread"
    );
    let output = run_tool(
        Command::new("/usr/bin/osascript")
            .arg("-e")
            .arg(script)
            .stdin(Stdio::null()),
        "osascript",
    )
    .map_err(EscalationFailure::Failed)?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.contains(USER_CANCELED) {
        Err(EscalationFailure::Cancelled)
    } else {
        Err(EscalationFailure::Failed(anyhow::anyhow!(
            "{}",
            stderr.trim()
        )))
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
    /// Runs [`privileged_install_command`] as root. The current app is
    /// deleted only once the new one is in place, so a failure part way
    /// leaves it at `bundle`, at the kept path or in the work directory.
    /// `backup` is where the unprivileged attempt before kept the current
    /// app, should it have failed to put it back.
    fn install_as_admin(
        &self,
        staged: &Path,
        bundle: &Path,
        backup: &Path,
        version: &str,
        policy: SignaturePolicy,
    ) -> PlatformResult<()> {
        log::debug!("the app's folder is not writable, asking for administrator rights");
        let requirement = self
            .requirement(policy)
            .map_err(|source| self.not_replaced(bundle, backup, source))?;
        let kept = privileged_kept_path(bundle);
        // A path that is taken already holds something else, which the
        // command leaves alone and the error must not name.
        let kept_was_free = std::fs::symlink_metadata(&kept).is_err();
        let command =
            privileged_install_command(bundle, staged, &kept, version, requirement.as_deref())
                .map_err(|source| self.not_replaced(bundle, backup, source))?;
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
                        source: "the administrator prompt was cancelled".into(),
                        kept_backup,
                    }),
                }
            }
            Err(EscalationFailure::Failed(source)) => {
                log::error!("the privileged install failed: {source:#}");
                let error = self.not_replaced(bundle, backup, source);
                let kept_by_root = kept_was_free
                    && std::fs::symlink_metadata(bundle).is_err()
                    && std::fs::symlink_metadata(&kept).is_ok();
                Err(match error {
                    PlatformError::NotReplaced {
                        operation,
                        source,
                        kept_backup: None,
                    } if kept_by_root => PlatformError::NotReplaced {
                        operation,
                        source,
                        kept_backup: Some(kept),
                    },
                    other => other,
                })
            }
        }
    }

    /// Checks that leave everything untouched when they fail, and the path
    /// the unprivileged moves keep the current app at. A rename across
    /// volumes would fail too, but only after the fallback had started
    /// moving.
    fn check_install(&self, staged: &Path, bundle: &Path) -> anyhow::Result<PathBuf> {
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
        let backup = backup_path(staged);
        anyhow::ensure!(
            std::fs::symlink_metadata(&backup).is_err(),
            "{} exists already",
            backup.display()
        );
        Ok(backup)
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

    /// The error of a failed install, after moving a stranded backup to
    /// where the user can find it.
    fn not_replaced(
        &self,
        bundle: &Path,
        backup: &Path,
        source: impl Into<Cause>,
    ) -> PlatformError {
        PlatformError::NotReplaced {
            operation: INSTALL,
            source: source.into(),
            kept_backup: keep_backup_if_not_restored(bundle, backup, self.fallback_dir.as_deref()),
        }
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

    fn install(
        &self,
        staged: &Path,
        bundle: &Path,
        version: &str,
        policy: SignaturePolicy,
    ) -> PlatformResult<()> {
        debug_assert!(!is_main_thread(), "{INSTALL} belongs off the main thread");
        let backup =
            self.check_install(staged, bundle)
                .map_err(|source| PlatformError::NotReplaced {
                    operation: INSTALL,
                    source: source.into(),
                    kept_backup: None,
                })?;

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
                self.install_as_admin(staged, bundle, &backup, version, policy)?;
            }
            Err(error) => {
                log::error!("failed to install the update: {error}");
                return Err(self.not_replaced(bundle, &backup, error));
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
        self.start_relaunch_helper(bundle)
            .map_err(|source| PlatformError::failed(RELAUNCH, source))
    }
}

#[cfg(test)]
#[path = "bundle_tests.rs"]
mod tests;
