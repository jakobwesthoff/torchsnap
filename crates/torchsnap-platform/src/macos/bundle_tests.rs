// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Output;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use super::*;
use crate::error_summary::{ErrorSummary, chain, find_source, summary};
use crate::log_capture::logged_during;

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
    let resources = path.join("Contents/Resources");
    fs::create_dir_all(&resources).expect("the test bundle is created");
    fs::write(resources.join("version"), version).expect("the version file is written");
}

fn version_of(path: &Path) -> String {
    fs::read_to_string(path.join("Contents/Resources/version"))
        .expect("the bundle has a version file")
}

/// The identifier [`make_signed_bundle`] signs with.
const TEST_REQUIREMENT: &str = r#"identifier "app.torchsnap.test-signed""#;

fn test_requirement() -> anyhow::Result<String> {
    Ok(TEST_REQUIREMENT.to_owned())
}

/// A bundle around a copy of `/usr/bin/true`, signed ad hoc as
/// `app.torchsnap.test-signed`, with `version` sealed in its resources.
fn make_signed_bundle(path: &Path, version: &str) {
    make_bundle(path, version);
    let macos = path.join("Contents/MacOS");
    fs::create_dir_all(&macos).expect("bundle dirs");
    fs::copy("/usr/bin/true", macos.join("signed")).expect("executable copied");
    let plist_version = version
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    fs::write(
        path.join("Contents/Info.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>signed</string>
<key>CFBundleIdentifier</key><string>app.torchsnap.test-signed</string>
<key>CFBundleShortVersionString</key><string>{plist_version}</string>
</dict></plist>
"#
        ),
    )
    .expect("Info.plist written");
    let output = run(Command::new("/usr/bin/codesign")
        .args(["--force", "--deep", "--sign", "-"])
        .arg(path));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// The privileged command as the current user can run it: its check
/// that root owns the work directory expects this user instead.
fn as_user(command: &str) -> String {
    // SAFETY: `getuid` has no preconditions.
    let uid = unsafe { libc::getuid() };
    assert!(
        command.contains("= 0:700 ]"),
        "the command checks its work dir"
    );
    command.replace("= 0:700 ]", &format!("= {uid}:700 ]"))
}

/// The version [`Privileged`] stages, as its `Info.plist` names it.
const TEST_VERSION: &str = "new";

/// Clears the file flags below `path` on drop, so the temp dir can be
/// removed after a test set `uchg`.
struct ClearFlags(PathBuf);

impl Drop for ClearFlags {
    fn drop(&mut self) {
        run(Command::new("/usr/bin/chflags")
            .args(["-R", "0"])
            .arg(&self.0));
    }
}

fn flags_of(path: &Path) -> u32 {
    use std::os::darwin::fs::MetadataExt as _;
    fs::symlink_metadata(path).expect("exists").st_flags()
}

/// The entries of `dir` whose names start with the work directory's
/// prefix.
fn work_dirs(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .expect("the dir is readable")
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".torchsnap-update.")
        })
        .map(|entry| entry.path())
        .collect()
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
        #[expect(
            clippy::let_underscore_must_use,
            reason = "a failed restore in a test guard leaves a temp dir the OS cleans up"
        )]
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
        designated_requirement: test_requirement,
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
fn a_backup_that_cannot_be_put_back_is_logged_with_its_cause() {
    let dir = tempfile::tempdir().expect("temp dir");
    let bundle = dir.path().join("App.app");
    let backup = dir.path().join("missing-backup");

    let records = logged_during(|| restore_backup(&backup, &bundle));

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].level, log::Level::Warn);
    assert!(
        records[0].message.contains("missing-backup")
            && records[0].message.contains("No such file"),
        "{}",
        records[0].message
    );
}

#[test]
fn a_backup_that_goes_back_leaves_no_trace_in_the_log() {
    let dir = tempfile::tempdir().expect("temp dir");
    let bundle = dir.path().join("App.app");
    let backup = dir.path().join("backup");
    make_bundle(&backup, "old");

    let records = logged_during(|| restore_backup(&backup, &bundle));

    assert!(records.is_empty(), "{records:?}");
    assert_eq!(version_of(&bundle), "old");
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

// ---------------------------------------------------------
// The privileged command
// ---------------------------------------------------------

/// The privileged install laid out with hostile names: the app folder
/// with the installed bundle, and the staged bundle in a staging
/// directory elsewhere, both signed.
struct Privileged {
    dir: tempfile::TempDir,
    apps: PathBuf,
    bundle: PathBuf,
    staged: PathBuf,
    kept: PathBuf,
}

impl Privileged {
    fn new() -> Self {
        let dir = hostile_dir();
        let apps = dir.path().join("Applications");
        let bundle = apps.join(HOSTILE_BUNDLE);
        let staged = dir.path().join("stage").join(HOSTILE_BUNDLE);
        make_signed_bundle(&bundle, "old");
        make_signed_bundle(&staged, "new");
        let kept = privileged_kept_path(&bundle);
        Self {
            dir,
            apps,
            bundle,
            staged,
            kept,
        }
    }

    fn command(&self, requirement: Option<&str>) -> String {
        as_user(
            &privileged_install_command(
                &self.bundle,
                &self.staged,
                &self.kept,
                TEST_VERSION,
                requirement,
            )
            .expect("absolute UTF-8 paths are accepted"),
        )
    }

    /// Runs `command` with `sh` in the temp dir, where a path that ran
    /// as code would leave its `pwned` file.
    fn run(&self, command: &str) -> Output {
        run(Command::new("/bin/sh")
            .arg("-c")
            .arg(command)
            .current_dir(self.dir.path()))
    }

    fn assert_installed(&self, output: &Output) {
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(version_of(&self.bundle), "new");
        self.assert_root_left_no_trace();
    }

    fn assert_not_installed(&self, output: &Output) {
        assert!(!output.status.success(), "the command must fail");
        assert_eq!(version_of(&self.bundle), "old");
        self.assert_root_left_no_trace();
    }

    /// The staged tree is as the engine left it, the work directory
    /// is gone and no path ran as code.
    fn assert_root_left_no_trace(&self) {
        assert_eq!(version_of(&self.staged), "new", "root left the staged tree");
        assert_eq!(work_dirs(&self.apps), Vec::<PathBuf>::new());
        assert_not_pwned(self.dir.path());
        assert_not_pwned(&self.apps);
    }
}

/// The command with its swap answering `failed`, as it does off APFS:
/// `sh -c 'echo failed'` takes the swap's arguments as its own `$0`,
/// `$1` and `$2` and ignores them.
fn command_whose_swap_fails(command: &str) -> String {
    let swap = "/usr/bin/osascript -l JavaScript -e";
    assert!(
        command.contains(swap),
        "the command swaps through osascript"
    );
    command.replacen(swap, "/bin/sh -c 'echo failed'", 1)
}

/// `command` with the first `from` replaced by `to`, which must exist.
fn stubbed(command: &str, from: &str, to: &str) -> String {
    assert!(command.contains(from), "the command contains {from:?}");
    command.replacen(from, to, 1)
}

#[test]
fn privileged_install_command_installs_a_checked_copy_and_quotes_every_path() {
    let layout = Privileged::new();
    let output = layout.run(&layout.command(Some(TEST_REQUIREMENT)));
    layout.assert_installed(&output);
}

/// The command wrapped as the install hands it to AppleScript, only
/// without `with administrator privileges`, so it runs without a
/// prompt.
#[test]
fn privileged_install_script_quotes_every_path() {
    let layout = Privileged::new();
    let script = admin_script(&layout.command(Some(TEST_REQUIREMENT)));
    let script = script
        .strip_suffix(" with administrator privileges")
        .expect("the script asks for administrator rights");

    let output = run(Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(script)
        .current_dir(layout.dir.path()));

    layout.assert_installed(&output);
    // `do shell script` runs in osascript's working directory, so a
    // path that escaped its quotes would have left its file in `dir`.
    run(Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg("do shell script \"touch canary\"")
        .current_dir(layout.dir.path()));
    assert!(layout.dir.path().join("canary").exists());
}

#[test]
fn privileged_install_command_quotes_a_hostile_requirement() {
    let layout = Privileged::new();
    let requirement =
        format!(r#"{TEST_REQUIREMENT} or identifier "it's $(touch pwned5) `touch pwned6`""#);
    let output = layout.run(&layout.command(Some(&requirement)));
    layout.assert_installed(&output);
}

#[test]
fn privileged_install_command_refuses_a_copy_that_misses_the_requirement() {
    let layout = Privileged::new();
    let output = layout.run(&layout.command(Some(r#"identifier "app.torchsnap""#)));
    layout.assert_not_installed(&output);
}

#[test]
fn privileged_install_command_refuses_a_tampered_copy() {
    let layout = Privileged::new();
    fs::write(layout.staged.join("Contents/MacOS/extra"), "added").expect("tampered");
    let output = layout.run(&layout.command(None));
    assert!(!output.status.success(), "the command must fail");
    assert_eq!(version_of(&layout.bundle), "old");
    assert_eq!(work_dirs(&layout.apps), Vec::<PathBuf>::new());
}

#[test]
fn privileged_install_command_accepts_any_valid_signature_without_a_requirement() {
    let layout = Privileged::new();
    let command = layout.command(None);
    assert!(!command.contains("--strict -R"));
    layout.assert_installed(&layout.run(&command));
}

#[test]
fn privileged_install_command_drops_group_and_world_write_and_setid_bits() {
    let layout = Privileged::new();
    let executable = layout.staged.join("Contents/MacOS/signed");
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o6777)).expect("chmod");
    fs::set_permissions(
        layout.staged.join("Contents/Resources"),
        fs::Permissions::from_mode(0o777),
    )
    .expect("chmod");

    let output = layout.run(&layout.command(Some(TEST_REQUIREMENT)));

    layout.assert_installed(&output);
    let mode = |path: &Path| {
        fs::symlink_metadata(path)
            .expect("installed")
            .permissions()
            .mode()
            & 0o7777
    };
    assert_eq!(mode(&layout.bundle.join("Contents/MacOS/signed")), 0o755);
    assert_eq!(mode(&layout.bundle.join("Contents/Resources")), 0o755);
}

/// `chown` replaced by a script that logs its arguments and runs the
/// real one, which as this user can only give the user's own ids.
#[test]
fn privileged_install_command_gives_the_copy_the_installed_apps_owner() {
    let layout = Privileged::new();
    let log = layout.dir.path().join("chown.log");
    let stub = layout.dir.path().join("chown-stub");
    fs::write(
        &stub,
        "#!/bin/sh\nprintf '%s ' \"$@\" >> \"$CHOWN_LOG\"\nexec /usr/sbin/chown \"$@\"\n",
    )
    .expect("stub written");
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).expect("stub executable");
    let command = stubbed(
        &layout.command(Some(TEST_REQUIREMENT)),
        "/usr/sbin/chown",
        &sh_quote(stub.to_str().expect("UTF-8")),
    );

    let output = run(Command::new("/bin/sh")
        .arg("-c")
        .arg(&command)
        .env("CHOWN_LOG", &log)
        .current_dir(layout.dir.path()));

    layout.assert_installed(&output);
    let installed = fs::symlink_metadata(&layout.bundle).expect("installed");
    assert_eq!(
        fs::read_to_string(&log).expect("chown ran"),
        format!("-R -P {}:{} ./new.app ", installed.uid(), installed.gid())
    );
}

#[test]
fn privileged_install_command_moves_the_bundles_where_the_swap_fails() {
    let layout = Privileged::new();
    let command = command_whose_swap_fails(&layout.command(Some(TEST_REQUIREMENT)));
    layout.assert_installed(&layout.run(&command));
}

#[test]
fn privileged_install_command_puts_the_app_back_when_the_move_fails() {
    let layout = Privileged::new();
    let command = stubbed(
        &command_whose_swap_fails(&layout.command(None)),
        "if ! /bin/mv -f -h ./new.app",
        "if ! /usr/bin/false",
    );
    layout.assert_not_installed(&layout.run(&command));
}

/// Neither the move of the new app nor the undo works: the previous
/// app goes to the kept path next to the bundle.
#[test]
fn privileged_install_command_keeps_the_previous_app_when_the_undo_fails() {
    let layout = Privileged::new();
    let command = stubbed(
        &stubbed(
            &command_whose_swap_fails(&layout.command(None)),
            "if ! /bin/mv -f -h ./new.app",
            "if ! /usr/bin/false",
        ),
        "/bin/mv -f -h ./previous.app",
        "/usr/bin/false",
    );

    let output = layout.run(&command);

    assert!(!output.status.success());
    assert!(!layout.bundle.exists());
    assert_eq!(version_of(&layout.kept), "old");
    assert_eq!(work_dirs(&layout.apps), Vec::<PathBuf>::new());
    assert_not_pwned(&layout.apps);
}

#[test]
fn privileged_install_command_names_the_work_dir_when_the_kept_path_is_taken() {
    let layout = Privileged::new();
    fs::write(&layout.kept, "other").expect("blocker");
    let command = stubbed(
        &stubbed(
            &command_whose_swap_fails(&layout.command(None)),
            "if ! /bin/mv -f -h ./new.app",
            "if ! /usr/bin/false",
        ),
        "/bin/mv -f -h ./previous.app",
        "/usr/bin/false",
    );

    let output = layout.run(&command);

    assert!(!output.status.success());
    assert_eq!(fs::read_to_string(&layout.kept).expect("blocker"), "other");
    let work = work_dirs(&layout.apps);
    assert_eq!(work.len(), 1);
    assert_eq!(version_of(&work[0].join("previous.app")), "old");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!("the previous version is in {}", work[0].display())),
        "{stderr}"
    );
}

#[test]
fn privileged_install_command_fails_when_the_swap_gives_no_answer() {
    let layout = Privileged::new();
    let command = stubbed(
        &layout.command(None),
        "/usr/bin/osascript -l JavaScript -e",
        "/usr/bin/false",
    );
    layout.assert_not_installed(&layout.run(&command));
}

/// Once the new app is in place, a failed cleanup must not report a
/// failed install, or the app would not restart into the update.
/// A genuine but other release put in the staged bundle's place while
/// the prompt is open passes the signature check, not the version.
#[test]
fn privileged_install_command_refuses_a_copy_of_another_version() {
    let layout = Privileged::new();
    fs::remove_dir_all(&layout.staged).expect("staged removed");
    make_signed_bundle(&layout.staged, "older");

    let output = layout.run(&layout.command(Some(TEST_REQUIREMENT)));

    assert!(!output.status.success(), "the command must fail");
    assert_eq!(version_of(&layout.bundle), "old");
    assert_eq!(work_dirs(&layout.apps), Vec::<PathBuf>::new());
}

#[test]
fn privileged_install_command_quotes_a_hostile_version() {
    let layout = Privileged::new();
    let version = "it's \"$(touch pwned7)\" `touch pwned8` \\";
    fs::remove_dir_all(&layout.staged).expect("staged removed");
    make_signed_bundle(&layout.staged, version);
    let command = as_user(
        &privileged_install_command(
            &layout.bundle,
            &layout.staged,
            &layout.kept,
            version,
            Some(TEST_REQUIREMENT),
        )
        .expect("paths are accepted"),
    );

    let output = layout.run(&command);

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(version_of(&layout.bundle), version);
    assert_not_pwned(layout.dir.path());
    assert_not_pwned(&layout.apps);
}

/// `ditto` copies what a symlink in the staged bundle's place points
/// to, so the command must not copy through one.
#[test]
fn privileged_install_command_refuses_a_staged_symlink() {
    let layout = Privileged::new();
    let elsewhere = layout.dir.path().join("elsewhere.app");
    fs::rename(&layout.staged, &elsewhere).expect("staged moved");
    std::os::unix::fs::symlink(&elsewhere, &layout.staged).expect("symlink");

    let output = layout.run(&layout.command(Some(TEST_REQUIREMENT)));

    assert!(!output.status.success(), "the command must fail");
    assert_eq!(version_of(&layout.bundle), "old");
    assert_eq!(work_dirs(&layout.apps), Vec::<PathBuf>::new());
}

/// `ditto` copies BSD file flags; an immutable file would stop `chown`
/// and the cleanup.
#[test]
fn privileged_install_command_clears_file_flags_of_the_copy() {
    let layout = Privileged::new();
    let _clear = ClearFlags(layout.staged.clone());
    let flagged = layout.staged.join("Contents/Resources/version");
    let output = run(Command::new("/usr/bin/chflags").arg("uchg").arg(&flagged));
    assert!(output.status.success(), "uchg set");

    let output = layout.run(&layout.command(Some(TEST_REQUIREMENT)));

    layout.assert_installed(&output);
    assert_eq!(
        flags_of(&layout.bundle.join("Contents/Resources/version")),
        0
    );
}

/// Off APFS the copy is moved onto the bundle's path. A symlink to a
/// directory that appears there must be no way into that directory.
#[test]
fn privileged_install_command_never_moves_through_a_symlink_at_the_bundle() {
    let layout = Privileged::new();
    let decoy = layout.dir.path().join("decoy");
    fs::create_dir(&decoy).expect("decoy dir");
    let plant = format!(
        "\n/bin/ln -s {} {}\nif ! /bin/mv",
        sh_quote(decoy.to_str().expect("UTF-8")),
        sh_quote(layout.bundle.to_str().expect("UTF-8")),
    );
    let command = stubbed(
        &command_whose_swap_fails(&layout.command(None)),
        "\nif ! /bin/mv",
        &plant,
    );

    let output = layout.run(&command);

    assert!(!output.status.success(), "the command must fail");
    assert_eq!(
        fs::read_dir(&decoy).expect("readable").count(),
        0,
        "nothing moved into the symlink's target"
    );
    assert_eq!(version_of(&layout.kept), "old");
}

/// A killed run leaves its work directory behind; the next run removes
/// such directories of root's, and nothing else.
#[test]
fn privileged_install_command_removes_stale_work_dirs() {
    let layout = Privileged::new();
    let stale = layout.apps.join(".torchsnap-update.stale1");
    make_bundle(&stale.join("new.app"), "stale");
    fs::set_permissions(&stale, fs::Permissions::from_mode(0o700)).expect("chmod");
    let open = layout.apps.join(".torchsnap-update.open");
    make_bundle(&open.join("new.app"), "open");
    fs::set_permissions(&open, fs::Permissions::from_mode(0o755)).expect("chmod");
    let target = layout.dir.path().join("target");
    make_bundle(&target.join("new.app"), "target");
    fs::set_permissions(&target, fs::Permissions::from_mode(0o700)).expect("chmod");
    let link = layout.apps.join(".torchsnap-update.link");
    std::os::unix::fs::symlink(&target, &link).expect("symlink");

    let output = layout.run(&layout.command(Some(TEST_REQUIREMENT)));

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(version_of(&layout.bundle), "new");
    assert!(!stale.exists(), "the stale work dir is removed");
    assert_eq!(version_of(&open.join("new.app")), "open");
    assert!(fs::symlink_metadata(&link).expect("link kept").is_symlink());
    assert_eq!(version_of(&target.join("new.app")), "target");
}

#[test]
fn privileged_install_command_succeeds_when_the_cleanup_fails() {
    let layout = Privileged::new();
    let command = layout
        .command(None)
        .replace("/bin/rm -rf", "/usr/bin/false");

    let output = layout.run(&command);

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(version_of(&layout.bundle), "new");
    assert_eq!(
        version_of(&layout.staged),
        "new",
        "root left the staged tree"
    );
}

#[test]
fn privileged_install_command_stops_in_a_work_dir_root_does_not_own() {
    let layout = Privileged::new();
    let command = privileged_install_command(
        &layout.bundle,
        &layout.staged,
        &layout.kept,
        TEST_VERSION,
        None,
    )
    .expect("paths are accepted");

    let output = layout.run(&command);

    assert!(!output.status.success());
    assert_eq!(version_of(&layout.bundle), "old");
    assert_eq!(version_of(&layout.staged), "new");
    let work = work_dirs(&layout.apps);
    assert_eq!(work.len(), 1);
    assert_eq!(
        fs::read_dir(&work[0]).expect("readable").count(),
        0,
        "nothing was copied"
    );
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
    assert!(privileged_install_command(relative, absolute, absolute, "1", None).is_err());
    assert!(privileged_install_command(absolute, relative, absolute, "1", None).is_err());
    assert!(privileged_install_command(absolute, absolute, relative, "1", None).is_err());
    assert!(privileged_install_command(Path::new("/"), absolute, absolute, "1", None).is_err());
    assert!(privileged_install_command(absolute, absolute, absolute, "", None).is_err());
}

#[test]
fn a_refused_privileged_command_says_only_what_is_wrong_with_the_path() {
    let absolute = Path::new("/Applications/T.app");
    let relative = Path::new("-rf");
    let not_utf8 = PathBuf::from(std::ffi::OsStr::from_bytes(b"/Applications/T\xff.app"));

    let relative_staged = privileged_install_command(absolute, relative, absolute, "1", None)
        .expect_err("a relative path");
    let not_utf8_kept = privileged_install_command(absolute, absolute, &not_utf8, "1", None)
        .expect_err("a path that is not UTF-8");

    assert_eq!(
        format!("{relative_staged:#}"),
        "-rf is not an absolute path"
    );
    assert_eq!(
        format!("{not_utf8_kept:#}"),
        format!("{} is not valid UTF-8", not_utf8.display())
    );
}

#[test]
fn privileged_install_command_refuses_paths_that_are_not_utf8() {
    let absolute = Path::new("/Applications/T.app");
    let not_utf8 = PathBuf::from(std::ffi::OsStr::from_bytes(b"/Applications/T\xff.app"));
    assert!(privileged_install_command(&not_utf8, absolute, absolute, "1", None).is_err());
    assert!(privileged_install_command(absolute, &not_utf8, absolute, "1", None).is_err());
    assert!(privileged_install_command(absolute, absolute, &not_utf8, "1", None).is_err());
}

#[test]
fn privileged_kept_path_is_next_to_the_bundle() {
    assert_eq!(
        privileged_kept_path(Path::new("/Applications/Torchsnap.app")),
        Path::new("/Applications/Torchsnap (previous version).app")
    );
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

/// The update window and the log show a tool that cannot start as
/// `could not start <tool>: <OS error>`.
#[test]
fn a_tool_that_cannot_start_reads_could_not_start_with_the_os_error() {
    let error = run_tool(&mut Command::new("/nonexistent/codesign"), "codesign")
        .expect_err("the program does not exist");

    let text = format!("{error:#}");
    assert!(text.starts_with("could not start codesign: "), "{text}");
    assert!(text.contains("No such file or directory"), "{text}");
    assert_eq!(
        error.downcast_ref::<io::Error>().map(io::Error::kind),
        Some(io::ErrorKind::NotFound)
    );
}

#[test]
fn a_tool_that_starts_returns_its_output_whatever_its_status() {
    let output = run_tool(&mut Command::new("/usr/bin/false"), "false").expect("false starts");
    assert!(!output.status.success());
}

#[test]
fn the_read_only_flag_is_the_mount_flag_of_the_system() {
    assert!(flags_are_read_only(MNT_RDONLY));
    assert!(flags_are_read_only(MNT_RDONLY | 0x0000_4000));
    assert!(!flags_are_read_only(0));
    assert!(!flags_are_read_only(0x0000_4000));
}

#[test]
fn a_folder_in_the_temp_dir_is_on_a_writable_volume() {
    let dir = tempfile::tempdir().expect("temp dir");
    let flags = volume_of(dir.path())
        .expect("the temp dir has a volume")
        .flags;
    assert!(!flags_are_read_only(flags));
}

#[test]
fn the_volume_of_a_missing_path_cannot_be_read_and_the_error_names_the_path() {
    let missing = Path::new("/no/such/torchsnap/Torchsnap.app");
    let error = format!("{:#}", volume_of(missing).err().expect("nothing there"));
    assert!(
        error.starts_with("/no/such/torchsnap/Torchsnap.app: "),
        "{error}"
    );
}

/// The root of a current macOS is the sealed system volume, which is
/// mounted read-only; a symlink to it answers the same way.
#[test]
fn a_symlink_to_the_root_answers_for_the_read_only_system_volume() {
    let dir = tempfile::tempdir().expect("temp dir");
    let link = dir.path().join("root");
    std::os::unix::fs::symlink("/", &link).expect("a symlink in the temp dir");
    let flags = volume_of(&link).expect("the root has a volume").flags;
    assert!(flags_are_read_only(flags));
}

#[test]
fn a_path_with_a_nul_byte_has_no_volume() {
    let hostile = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/a\0b"));
    assert!(volume_of(hostile).is_err());
}

#[test]
fn the_installer_reports_a_writable_volume_for_a_real_folder() {
    let dir = tempfile::tempdir().expect("temp dir");
    let installer = MacBundleInstaller::new();
    assert!(!installer.volume_is_read_only(dir.path()).expect("answers"));
}

/// `diskutil info -plist` of a volume, cut down to the keys that matter.
fn info_plist(bus: Option<&str>) -> Vec<u8> {
    let bus = bus
        .map(|bus| format!("<key>BusProtocol</key><string>{bus}</string>"))
        .unwrap_or_default();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>{bus}<key>WritableVolume</key><false/></dict></plist>"#
    )
    .into_bytes()
}

#[test]
fn a_volume_on_the_disk_image_bus_is_a_disk_image() {
    assert!(is_disk_image_plist(&info_plist(Some("Disk Image"))).expect("parses"));
}

#[test]
fn a_volume_on_another_bus_or_without_one_is_no_disk_image() {
    assert!(!is_disk_image_plist(&info_plist(Some("Apple Fabric"))).expect("parses"));
    assert!(!is_disk_image_plist(&info_plist(Some("USB"))).expect("parses"));
    assert!(!is_disk_image_plist(&info_plist(None)).expect("parses"));
}

#[test]
fn output_that_is_no_property_list_is_an_error() {
    let error = is_disk_image_plist(b"Could not find disk").expect_err("not a plist");
    assert_eq!(error.to_string(), "diskutil printed no property list");
}

#[test]
fn a_folder_on_the_local_disk_is_mounted_from_a_device_node() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source = volume_of(dir.path())
        .expect("the temp dir has a volume")
        .source;
    assert!(is_device_node(&source), "{source}");
}

#[test]
fn a_device_diskutil_does_not_know_is_an_error_with_its_complaint() {
    let error = describe_volume("/dev/disk999").expect_err("no such disk");
    assert!(
        error
            .to_string()
            .starts_with("diskutil could not describe /dev/disk999: "),
        "{error}"
    );
}

#[test]
fn only_a_device_node_is_asked_about() {
    assert!(is_device_node("/dev/disk8s1"));
    assert!(!is_device_node("//user@nas._smb._tcp.local/media"));
    assert!(!is_device_node("map auto_home"));
}

#[test]
fn a_real_folder_is_on_no_disk_image() {
    let dir = tempfile::tempdir().expect("temp dir");
    assert!(
        !MacBundleInstaller::new()
            .volume_is_disk_image(dir.path())
            .expect("answers")
    );
}

#[test]
fn the_installer_names_the_operation_when_the_disk_image_cannot_be_told() {
    let error = MacBundleInstaller::new()
        .volume_is_disk_image(Path::new("/no/such/torchsnap/Torchsnap.app"))
        .expect_err("nothing there");
    assert!(matches!(
        error,
        PlatformError::Failed {
            operation: "BundleInstaller::volume_is_disk_image",
            ..
        }
    ));
}

#[test]
fn the_installer_names_the_operation_when_the_volume_cannot_be_read() {
    let error = MacBundleInstaller::new()
        .volume_is_read_only(Path::new("/no/such/torchsnap/Torchsnap.app"))
        .expect_err("nothing there");
    assert!(matches!(
        error,
        PlatformError::Failed {
            operation: "BundleInstaller::volume_is_read_only",
            ..
        }
    ));
}

#[test]
fn staging_root_takes_the_first_candidate_on_the_apps_device() {
    let root = staging_root_among(
        Path::new("/app/Torchsnap.app"),
        &[PathBuf::from("/tmp"), PathBuf::from("/app")],
        fake_device,
    );
    assert_eq!(summary(root), Ok(PathBuf::from("/tmp")));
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
    assert_eq!(summary(root), Ok(PathBuf::from("/app")));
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
fn a_device_the_system_cannot_read_stays_the_source_of_the_staging_error() {
    let root = staging_root_among(
        Path::new("/missing/T.app"),
        &[PathBuf::from("/tmp")],
        fake_device,
    );
    let error = root.expect_err("the bundle has no device");
    assert!(
        find_source::<io::Error>(&error).is_some(),
        "the OS error is a source: {}",
        chain(&error)
    );
    assert_eq!(
        chain(&error),
        "BundleInstaller::staging_root failed: /missing/T.app: entity not found"
    );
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
        .install(
            &paths.staged,
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::MatchRunningApp,
        )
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
        .install(
            &paths.staged,
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::MatchRunningApp,
        )
        .expect("the install succeeds");
    assert_eq!(version_of(&paths.bundle), "new");
}

#[test]
fn install_refuses_relative_paths_before_touching_anything() {
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    let installer = installer_with(never_escalates, None);

    let error = installer
        .install(
            Path::new("stage/Torchsnap.app"),
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::MatchRunningApp,
        )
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
        designated_requirement: test_requirement,
    };

    let error = installer
        .install(
            &paths.staged,
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::MatchRunningApp,
        )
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
fn install_names_the_path_whose_volume_it_cannot_read() {
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    let installer = MacBundleInstaller {
        escalate: Box::new(never_escalates),
        device: |path| {
            if path.ends_with("stage/Torchsnap.app") {
                Err(io::Error::from(io::ErrorKind::NotFound))
            } else {
                lstat_device(path)
            }
        },
        fallback_dir: None,
        designated_requirement: test_requirement,
    };

    let error = installer
        .install(
            &paths.staged,
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::MatchRunningApp,
        )
        .expect_err("the staged bundle has no volume");

    assert_eq!(
        chain(&error),
        format!(
            "BundleInstaller::install failed: {}: entity not found",
            paths.staged.display()
        )
    );
}

#[test]
fn install_refuses_when_a_backup_is_in_the_way() {
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    make_bundle(&backup_path(&paths.staged), "stale");
    let installer = installer_with(never_escalates, None);

    let error = installer
        .install(
            &paths.staged,
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::MatchRunningApp,
        )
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
        .install(
            &paths.staged,
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::MatchRunningApp,
        )
        .expect_err("nothing staged");

    assert!(matches!(
        error,
        PlatformError::NotReplaced {
            kept_backup: None,
            ..
        }
    ));
    assert!(
        find_source::<io::Error>(&error).is_some(),
        "the OS error is a source: {}",
        chain(&error)
    );
    assert_eq!(version_of(&paths.bundle), "old");
}

/// The scripts an administrator step was given, in order.
type Scripts = Arc<Mutex<Vec<String>>>;

/// Records each script the administrator step was given and answers
/// with `answer`.
fn recording_escalation(
    answer: fn() -> Result<(), EscalationFailure>,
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
        answer()
    };
    (scripts, escalate)
}

#[test]
fn install_asks_for_administrator_rights_when_the_app_folder_is_read_only() {
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    let (scripts, escalate) = recording_escalation(|| Err(EscalationFailure::Cancelled));
    let installer = installer_with(escalate, None);

    let result = {
        let _read_only = ReadOnly::new(&paths.apps);
        installer.install(
            &paths.staged,
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::MatchRunningApp,
        )
    };

    assert!(
        matches!(result, Err(PlatformError::Cancelled { operation: INSTALL })),
        "{result:?}"
    );
    let scripts = scripts.lock().expect("not poisoned");
    let expected = privileged_install_command(
        &paths.bundle,
        &paths.staged,
        &privileged_kept_path(&paths.bundle),
        TEST_VERSION,
        Some(TEST_REQUIREMENT),
    )
    .expect("paths are accepted");
    assert_eq!(*scripts, [admin_script(&expected)]);
    assert_eq!(version_of(&paths.bundle), "old");
    assert_eq!(version_of(&paths.staged), "new");
}

#[test]
fn install_reports_a_failed_administrator_step_without_a_backup_when_nothing_moved() {
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    let (_, escalate) =
        recording_escalation(|| Err(EscalationFailure::Failed(anyhow::anyhow!("exit 1"))));
    let installer = installer_with(escalate, None);

    let result = {
        let _read_only = ReadOnly::new(&paths.apps);
        installer.install(
            &paths.staged,
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::MatchRunningApp,
        )
    };

    assert_eq!(
        summary(result),
        Err(ErrorSummary::not_replaced(INSTALL, "exit 1", None))
    );
    assert_eq!(version_of(&paths.bundle), "old");
}

#[test]
fn install_with_any_valid_signature_asks_for_no_requirement() {
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    let (scripts, escalate) = recording_escalation(|| Err(EscalationFailure::Cancelled));
    let installer = MacBundleInstaller {
        designated_requirement: || panic!("no requirement is read for any valid signature"),
        ..installer_with(escalate, None)
    };

    let result = {
        let _read_only = ReadOnly::new(&paths.apps);
        installer.install(
            &paths.staged,
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::AnyValid,
        )
    };

    assert!(
        matches!(result, Err(PlatformError::Cancelled { operation: INSTALL })),
        "{result:?}"
    );
    let expected = privileged_install_command(
        &paths.bundle,
        &paths.staged,
        &privileged_kept_path(&paths.bundle),
        TEST_VERSION,
        None,
    )
    .expect("paths are accepted");
    assert_eq!(
        *scripts.lock().expect("not poisoned"),
        [admin_script(&expected)]
    );
}

#[test]
fn install_asks_for_no_password_without_the_running_apps_requirement() {
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    let installer = MacBundleInstaller {
        designated_requirement: || Err(anyhow::anyhow!("not signed")),
        ..installer_with(never_escalates, None)
    };

    let result = {
        let _read_only = ReadOnly::new(&paths.apps);
        installer.install(
            &paths.staged,
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::MatchRunningApp,
        )
    };

    assert_eq!(
        summary(result),
        Err(ErrorSummary::not_replaced(INSTALL, "not signed", None))
    );
    assert_eq!(version_of(&paths.bundle), "old");
}

/// The administrator step as a successful prompt leaves it: the
/// command runs with write access to the app folder, through
/// AppleScript without the prompt clause.
#[test]
fn install_completes_through_the_administrator_step() {
    let paths = layout(hostile_dir(), HOSTILE_BUNDLE);
    make_signed_bundle(&paths.bundle, "old");
    make_signed_bundle(&paths.staged, "new");
    let apps = paths.apps.clone();
    let installer = installer_with(
        move |script: &str| {
            fs::set_permissions(&apps, fs::Permissions::from_mode(0o755))
                .expect("the dir is made writable");
            let script = as_user(script);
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
                Err(EscalationFailure::Failed(anyhow::anyhow!(
                    String::from_utf8_lossy(&output.stderr).into_owned()
                )))
            }
        },
        None,
    );

    let result = {
        let _read_only = ReadOnly::new(&paths.apps);
        installer.install(
            &paths.staged,
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::MatchRunningApp,
        )
    };

    assert_eq!(summary(result), Ok(()));
    assert_eq!(version_of(&paths.bundle), "new");
    assert_eq!(
        version_of(&paths.staged),
        "new",
        "root left the staged tree"
    );
    assert!(!backup_path(&paths.staged).exists());
    assert_eq!(work_dirs(&paths.apps), Vec::<PathBuf>::new());
    assert_not_pwned(&paths.apps);
}

/// The administrator step could neither finish nor undo its moves and
/// left the previous app at the kept path, as its command does.
#[test]
fn install_names_the_previous_version_the_administrator_step_kept() {
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    let bundle = paths.bundle.clone();
    let apps = paths.apps.clone();
    let installer = installer_with(
        move |_: &str| {
            fs::set_permissions(&apps, fs::Permissions::from_mode(0o755))
                .expect("the dir is made writable");
            fs::rename(&bundle, privileged_kept_path(&bundle)).expect("the app is kept");
            Err(EscalationFailure::Failed(anyhow::anyhow!("mv failed")))
        },
        None,
    );

    let result = {
        let _read_only = ReadOnly::new(&paths.apps);
        installer.install(
            &paths.staged,
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::MatchRunningApp,
        )
    };

    let kept = privileged_kept_path(&paths.bundle);
    assert_eq!(
        summary(result),
        Err(ErrorSummary::not_replaced(
            INSTALL,
            "mv failed",
            Some(kept.clone())
        ))
    );
    assert_eq!(version_of(&kept), "old");
}

/// Something was at the kept path before the install, so it is not
/// the previous app, whatever happened to the bundle.
#[test]
fn install_does_not_name_a_kept_path_that_was_taken_before() {
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    make_bundle(&privileged_kept_path(&paths.bundle), "older");
    let bundle = paths.bundle.clone();
    let apps = paths.apps.clone();
    let elsewhere = paths.stage.join("elsewhere");
    let installer = installer_with(
        move |_: &str| {
            fs::set_permissions(&apps, fs::Permissions::from_mode(0o755))
                .expect("the dir is made writable");
            fs::rename(&bundle, &elsewhere).expect("the app is moved away");
            Err(EscalationFailure::Failed(anyhow::anyhow!("mv failed")))
        },
        None,
    );

    let result = {
        let _read_only = ReadOnly::new(&paths.apps);
        installer.install(
            &paths.staged,
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::MatchRunningApp,
        )
    };

    assert_eq!(
        summary(result),
        Err(ErrorSummary::not_replaced(INSTALL, "mv failed", None))
    );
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
            Err(EscalationFailure::Failed(anyhow::anyhow!("mv failed")))
        },
        None,
    );

    let result = {
        let _read_only = ReadOnly::new(&paths.apps);
        installer.install(
            &paths.staged,
            &paths.bundle,
            TEST_VERSION,
            SignaturePolicy::MatchRunningApp,
        )
    };

    let kept = paths.apps.join("Torchsnap (previous version).app");
    assert_eq!(
        summary(result),
        Err(ErrorSummary::not_replaced(
            INSTALL,
            "mv failed",
            Some(kept.clone())
        ))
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

fn signed_bundle(dir: &Path) -> PathBuf {
    let bundle = dir.join("Signed.app");
    make_signed_bundle(&bundle, "new");
    bundle
}

fn installer_requiring(requirement: fn() -> anyhow::Result<String>) -> MacBundleInstaller {
    MacBundleInstaller {
        designated_requirement: requirement,
        ..installer_with(never_escalates, None)
    }
}

#[test]
fn verify_staged_accepts_a_bundle_that_meets_the_running_apps_requirement() {
    let dir = tempfile::tempdir().expect("temp dir");
    let bundle = signed_bundle(dir.path());
    assert_eq!(
        summary(
            installer_requiring(test_requirement)
                .verify_staged(&bundle, SignaturePolicy::MatchRunningApp)
        ),
        Ok(())
    );
}

/// An ad-hoc signed running app has a requirement naming its own code
/// hash, which no update meets.
#[test]
fn verify_staged_rejects_a_bundle_that_misses_the_running_apps_requirement() {
    let dir = tempfile::tempdir().expect("temp dir");
    let bundle = signed_bundle(dir.path());
    let installer = installer_requiring(|| {
        Ok(r#"cdhash H"0123456789abcdef0123456789abcdef01234567""#.to_owned())
    });
    let result = installer.verify_staged(&bundle, SignaturePolicy::MatchRunningApp);
    assert!(
        matches!(
            result,
            Err(PlatformError::Failed {
                operation: VERIFY_STAGED,
                ..
            })
        ),
        "{result:?}"
    );
}

#[test]
fn verify_staged_fails_without_the_running_apps_requirement() {
    let dir = tempfile::tempdir().expect("temp dir");
    let bundle = signed_bundle(dir.path());
    let result = installer_requiring(|| Err(anyhow::anyhow!("not signed")))
        .verify_staged(&bundle, SignaturePolicy::MatchRunningApp);
    assert_eq!(
        summary(result),
        Err(ErrorSummary::failed(VERIFY_STAGED, "not signed"))
    );
}

#[test]
fn verify_staged_accepts_an_ad_hoc_bundle_under_any_valid_signature() {
    let dir = tempfile::tempdir().expect("temp dir");
    let bundle = signed_bundle(dir.path());
    let installer =
        installer_requiring(|| panic!("no requirement is read for any valid signature"));
    assert_eq!(
        summary(installer.verify_staged(&bundle, SignaturePolicy::AnyValid)),
        Ok(())
    );
}

#[test]
fn verify_staged_rejects_a_modified_bundle() {
    let dir = tempfile::tempdir().expect("temp dir");
    let bundle = signed_bundle(dir.path());
    fs::write(bundle.join("Contents/MacOS/extra"), "added after signing").expect("tampered");
    let result = MacBundleInstaller::new().verify_staged(&bundle, SignaturePolicy::AnyValid);
    assert!(matches!(
        result,
        Err(PlatformError::Failed {
            operation: VERIFY_STAGED,
            ..
        })
    ));
}

#[test]
fn a_missing_designated_requirement_says_so() {
    let error = designated_requirement_of("Executable=/x\n").expect_err("no designated line");
    assert_eq!(
        error.to_string(),
        "the running app has no designated requirement"
    );
}

#[test]
fn designated_requirement_is_read_from_the_codesign_output() {
    let requirement = designated_requirement_of(
        "# designated => anchor apple\ndesignated => identifier \"app.torchsnap\" and anchor apple generic\n",
    )
    .expect("the designated line is read");
    assert_eq!(
        requirement,
        r#"identifier "app.torchsnap" and anchor apple generic"#
    );
    assert!(designated_requirement_of("").is_err());
    assert!(designated_requirement_of("designated => \n").is_err());
}

#[test]
fn verify_staged_rejects_an_unsigned_bundle() {
    let dir = tempfile::tempdir().expect("temp dir");
    let bundle = dir.path().join("Unsigned.app");
    make_bundle(&bundle, "new");
    let result = MacBundleInstaller::new().verify_staged(&bundle, SignaturePolicy::AnyValid);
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
    let result = MacBundleInstaller::new()
        .verify_staged(Path::new("Torchsnap.app"), SignaturePolicy::AnyValid);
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
    let args = relaunch_args(4242, Path::new("/usr/bin/open"), bundle, &[]);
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

#[test]
fn relaunch_appends_the_environment_arguments_after_the_bundle() {
    let bundle = Path::new("/Applications/Torchsnap.app");
    let env = [OsString::from("--env"), OsString::from("A=b c")];
    let args = relaunch_args(4242, Path::new("/usr/bin/open"), bundle, &env);
    assert_eq!(args[5], bundle.as_os_str());
    assert_eq!(args[6..], env);
}

/// The opener gets the environment arguments, each as one argument,
/// whatever characters the values hold.
#[test]
fn relaunch_helper_hands_the_environment_arguments_to_the_opener() {
    let dir = hostile_dir();
    let bundle = dir.path().join(HOSTILE_BUNDLE);
    fs::write(&bundle, "printf '%s\\n' \"$@\" > args\n").expect("stand-in bundle written");
    let env = [
        OsString::from("--env"),
        OsString::from("A=$(touch pwned) b"),
    ];

    let output = run(Command::new("/bin/sh")
        .args(relaunch_args(999_999, Path::new("/bin/sh"), &bundle, &env))
        .current_dir(dir.path()));

    assert!(output.status.success());
    // The opener is a shell that runs the stand-in bundle as a script,
    // so its own arguments are the ones listed.
    assert_eq!(
        fs::read_to_string(dir.path().join("args")).expect("the script ran"),
        "--env\nA=$(touch pwned) b\n"
    );
    assert_not_pwned(dir.path());
}

#[cfg(feature = "test-update-trust")]
#[test]
fn a_rehearsal_relaunch_passes_exactly_the_allowlisted_variables() {
    let environment = [
        (
            OsString::from("TORCHSNAP_PROFILE_DIR"),
            OsString::from("/tmp/p"),
        ),
        (OsString::from("HOME"), OsString::from("/Users/x")),
        (
            OsString::from("TORCHSNAP_UPDATE_PUBKEY"),
            OsString::from("a2V5"),
        ),
        (
            OsString::from("TORCHSNAP_TEST_INSTANCE"),
            OsString::from("1"),
        ),
        (
            OsString::from("TORCHSNAP_UPDATE_FEED"),
            OsString::from("http://127.0.0.1:1/f"),
        ),
        (OsString::from("TORCHSNAP_SECRET"), OsString::from("no")),
    ];
    let args = rehearsal_env_args(&environment);
    let rendered: Vec<_> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        rendered,
        [
            "--env",
            "TORCHSNAP_PROFILE_DIR=/tmp/p",
            "--env",
            "TORCHSNAP_TEST_INSTANCE=1",
            "--env",
            "TORCHSNAP_UPDATE_FEED=http://127.0.0.1:1/f",
            "--env",
            "TORCHSNAP_UPDATE_PUBKEY=a2V5",
        ]
    );
}

/// Without the feature a release passes nothing, whatever its
/// environment holds.
#[cfg(not(feature = "test-update-trust"))]
#[test]
fn a_release_relaunch_passes_no_environment() {
    assert!(relaunch_environment_args().is_empty());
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
        .args(relaunch_args(gone, Path::new("/bin/sh"), &bundle, &[]))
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
