// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Output;
use std::time::{Duration, SystemTime};

use super::*;
use crate::error_summary::{ErrorSummary, chain, find_source, summary};

// ---------------------------------------------------------
// Helpers
// ---------------------------------------------------------

/// The console thread the engine hands the install.
const THREAD: &str = "update:0.17.0";

/// Runs a command the tests use to check what this file builds.
#[expect(
    clippy::disallowed_methods,
    reason = "the tests run sh and codesign to prove the commands this file builds"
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

/// An installer over the real file system, whose requirement is the one
/// [`make_signed_bundle`] signs with.
fn installer() -> MacBundleInstaller {
    MacBundleInstaller {
        device: lstat_device,
        designated_requirement: test_requirement,
    }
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
fn swap_bundle_exchanges_the_two_bundles_in_place() {
    let dir = tempfile::tempdir().expect("temp dir");
    // Off APFS the swap is not supported and the test proves nothing;
    // on APFS it has to work, or no update installs.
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

/// Whether the temp folder is on APFS, the only file system the swap
/// works on. The tests that run the swap return early elsewhere.
fn swaps_in_the_temp_folder() -> bool {
    is_apfs(&std::env::temp_dir())
}

#[test]
fn install_puts_the_staged_bundle_in_place_and_touches_it() {
    if !swaps_in_the_temp_folder() {
        return;
    }
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    let past = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    fs::File::open(&paths.staged)
        .and_then(|dir| dir.set_modified(past))
        .expect("mtime set");

    installer()
        .install(&paths.staged, &paths.bundle, THREAD)
        .expect("the install succeeds");

    assert_eq!(version_of(&paths.bundle), "new");
    let modified = fs::metadata(&paths.bundle)
        .and_then(|meta| meta.modified())
        .expect("mtime readable");
    assert!(modified > past, "the bundle was touched");
    // The swap leaves the previous app at the staged path, inside the
    // staging directory the engine deletes.
    assert_eq!(version_of(&paths.staged), "old");
    assert!(paths.staged.starts_with(&paths.stage));
}

#[test]
fn install_with_hostile_names_puts_the_staged_bundle_in_place() {
    if !swaps_in_the_temp_folder() {
        return;
    }
    let paths = layout(hostile_dir(), HOSTILE_BUNDLE);
    installer()
        .install(&paths.staged, &paths.bundle, THREAD)
        .expect("the install succeeds");
    assert_eq!(version_of(&paths.bundle), "new");
}

#[test]
fn a_refused_swap_is_logged_in_the_thread_of_its_update() {
    if !swaps_in_the_temp_folder() {
        return;
    }
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    let _read_only = ReadOnly::new(&paths.apps);

    let mut result = None;
    let records = torchsnap_test_support::log_capture::capture(|| {
        result = Some(installer().install(&paths.staged, &paths.bundle, THREAD));
    });

    assert!(matches!(
        result.expect("the install ran"),
        Err(PlatformError::NotWritable { .. })
    ));
    let errors: Vec<_> = records
        .iter()
        .filter(|record| record.level == log::Level::Error)
        .collect();
    assert_eq!(errors.len(), 1, "{records:?}");
    assert!(
        errors[0]
            .message
            .starts_with("Could not swap the app bundle: ")
    );
    assert_eq!(errors[0].threads, [THREAD]);
}

#[test]
fn install_refuses_relative_paths_before_touching_anything() {
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");

    let error = installer()
        .install(Path::new("stage/Torchsnap.app"), &paths.bundle, THREAD)
        .expect_err("relative staged path");

    assert!(matches!(
        error,
        PlatformError::Failed {
            operation: INSTALL,
            ..
        }
    ));
    assert_eq!(version_of(&paths.bundle), "old");
    assert_eq!(version_of(&paths.staged), "new");
}

#[test]
fn install_rejects_a_staged_bundle_on_another_volume_before_the_swap() {
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    let installer = MacBundleInstaller {
        device: |path| {
            if path.ends_with("stage/Torchsnap.app") {
                Ok(2)
            } else {
                lstat_device(path)
            }
        },
        designated_requirement: test_requirement,
    };

    let error = installer
        .install(&paths.staged, &paths.bundle, THREAD)
        .expect_err("different volumes");

    assert!(matches!(
        error,
        PlatformError::Failed {
            operation: INSTALL,
            ..
        }
    ));
    assert_eq!(version_of(&paths.bundle), "old");
    assert_eq!(version_of(&paths.staged), "new");
}

#[test]
fn install_names_the_path_whose_volume_it_cannot_read() {
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    let installer = MacBundleInstaller {
        device: |path| {
            if path.ends_with("stage/Torchsnap.app") {
                Err(io::Error::from(io::ErrorKind::NotFound))
            } else {
                lstat_device(path)
            }
        },
        designated_requirement: test_requirement,
    };

    let error = installer
        .install(&paths.staged, &paths.bundle, THREAD)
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
fn install_fails_cleanly_when_nothing_is_staged() {
    if !swaps_in_the_temp_folder() {
        return;
    }
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    fs::remove_dir_all(&paths.staged).expect("staged removed");

    let error = installer()
        .install(&paths.staged, &paths.bundle, THREAD)
        .expect_err("nothing staged");

    assert!(matches!(
        error,
        PlatformError::Failed {
            operation: INSTALL,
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

#[test]
fn install_into_a_folder_the_user_may_not_change_is_a_not_writable_error() {
    if !swaps_in_the_temp_folder() {
        return;
    }
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");

    let result = {
        let _read_only = ReadOnly::new(&paths.apps);
        installer().install(&paths.staged, &paths.bundle, THREAD)
    };

    assert!(
        matches!(
            result,
            Err(PlatformError::NotWritable {
                operation: INSTALL,
                ..
            })
        ),
        "{result:?}"
    );
    assert_eq!(version_of(&paths.bundle), "old");
    assert_eq!(version_of(&paths.staged), "new");
}

#[test]
fn a_bundle_in_a_folder_the_user_may_write_is_writable() {
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    assert!(
        installer()
            .bundle_is_writable(&paths.bundle)
            .expect("the bundle exists")
    );
}

#[test]
fn a_bundle_in_a_folder_the_user_may_not_change_is_not_writable() {
    let paths = layout(tempfile::tempdir().expect("temp dir"), "Torchsnap.app");
    let writable = {
        let _read_only = ReadOnly::new(&paths.apps);
        installer().bundle_is_writable(&paths.bundle)
    };
    assert!(!writable.expect("the bundle exists"));
}

#[test]
fn the_rights_to_a_missing_bundle_cannot_be_read_and_the_error_names_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let missing = dir.path().join("Gone.app");
    let error = installer()
        .bundle_is_writable(&missing)
        .expect_err("no such bundle");
    assert!(
        matches!(&error, PlatformError::Failed { operation, .. } if *operation == BUNDLE_IS_WRITABLE),
        "{error:?}"
    );
    assert!(chain(&error).contains(&missing.display().to_string()));
}

#[test]
fn a_volume_can_swap_when_it_is_apfs() {
    let dir = tempfile::tempdir().expect("temp dir");
    assert_eq!(
        installer()
            .volume_can_swap(dir.path())
            .expect("the folder exists"),
        is_apfs(dir.path())
    );
}

#[test]
fn the_swap_of_a_missing_path_cannot_be_asked_and_the_error_names_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let missing = dir.path().join("Gone.app");
    let error = installer()
        .volume_can_swap(&missing)
        .expect_err("no such path");
    assert!(
        matches!(&error, PlatformError::Failed { operation, .. } if *operation == VOLUME_CAN_SWAP),
        "{error:?}"
    );
    assert!(chain(&error).contains(&missing.display().to_string()));
}

#[test]
fn the_volume_of_a_real_folder_names_its_file_system() {
    let dir = tempfile::tempdir().expect("temp dir");
    let volume = volume_of(dir.path()).expect("the folder exists");
    assert!(!volume.fs_type.is_empty());
    assert_eq!(volume.fs_type == "apfs", is_apfs(dir.path()));
}

#[test]
fn a_nul_terminated_array_reads_as_the_text_before_the_nul() {
    let chars: Vec<libc::c_char> = b"apfs\0junk".iter().map(|&b| b as libc::c_char).collect();
    assert_eq!(c_chars_to_string(&chars).expect("has a NUL"), "apfs");
}

#[test]
fn an_array_without_a_nul_is_an_error() {
    let chars: Vec<libc::c_char> = b"apfs".iter().map(|&b| b as libc::c_char).collect();
    assert!(c_chars_to_string(&chars).is_err());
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
        ..installer()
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
