// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use super::{DisplayServer, LinuxSession, can_work, optical_drive};

/// A made-up environment of `variables`.
fn session_of(variables: &[(&str, OsString)]) -> LinuxSession {
    let variables: HashMap<String, OsString> = variables
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect();
    let names: Vec<OsString> = variables.keys().map(OsString::from).collect();
    LinuxSession::from_variables(DisplayServer::Wayland, &names, |name| {
        variables.get(name).cloned()
    })
}

/// Writes an empty file at `path` with `mode`, making its folders.
fn write_file(path: &Path, mode: u32) {
    fs::create_dir_all(path.parent().expect("a file path has a parent")).expect("create folders");
    fs::write(path, "").expect("write the file");
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("set the mode");
}

/// A folder with an executable `gio` and `systemd-run`, and a runtime
/// folder in which the user's service manager listens.
struct Fixture {
    _root: tempfile::TempDir,
    bin: PathBuf,
    runtime: PathBuf,
}

fn fixture() -> Fixture {
    let root = tempfile::tempdir().expect("create a temp dir");
    let bin = root.path().join("bin");
    write_file(&bin.join("gio"), 0o755);
    write_file(&bin.join("systemd-run"), 0o755);
    let runtime = root.path().join("run");
    write_file(&runtime.join("systemd/private"), 0o600);
    Fixture {
        _root: root,
        bin,
        runtime,
    }
}

#[test]
fn the_desktops_are_the_current_desktop_list_in_its_order() {
    let session = session_of(&[("XDG_CURRENT_DESKTOP", "ubuntu:GNOME".into())]);
    assert_eq!(session.desktops, ["ubuntu", "GNOME"]);
}

#[test]
fn a_session_without_a_current_desktop_names_none() {
    assert!(session_of(&[]).desktops.is_empty());
    let empty = session_of(&[("XDG_CURRENT_DESKTOP", "".into())]);
    assert!(empty.desktops.is_empty());
}

#[test]
fn an_x11_display_is_one_the_session_names() {
    assert!(session_of(&[("DISPLAY", ":0".into())]).x11_display);
    assert!(!session_of(&[("DISPLAY", "".into())]).x11_display);
    assert!(!session_of(&[]).x11_display);
}

#[test]
fn the_programs_are_found_on_the_search_path() {
    let fixture = fixture();
    let session = session_of(&[
        ("PATH", fixture.bin.clone().into()),
        ("XDG_RUNTIME_DIR", fixture.runtime.clone().into()),
    ]);
    assert_eq!(session.gio, Some(fixture.bin.join("gio")));
    assert_eq!(session.systemd_run, Some(fixture.bin.join("systemd-run")));
}

#[test]
fn the_first_folder_of_the_search_path_that_has_a_program_wins() {
    let fixture = fixture();
    let empty = fixture.bin.with_file_name("empty");
    fs::create_dir_all(&empty).expect("create a folder");
    let later = fixture.bin.with_file_name("later");
    write_file(&later.join("gio"), 0o755);
    let search_path =
        std::env::join_paths([&empty, &fixture.bin, &later]).expect("join the folders");
    let session = session_of(&[("PATH", search_path)]);
    assert_eq!(session.gio, Some(fixture.bin.join("gio")));
}

#[test]
fn a_file_that_is_not_executable_is_no_program() {
    let fixture = fixture();
    fs::set_permissions(fixture.bin.join("gio"), fs::Permissions::from_mode(0o644))
        .expect("set the mode");
    let session = session_of(&[("PATH", fixture.bin.clone().into())]);
    assert_eq!(session.gio, None);
}

#[test]
fn systemd_run_needs_the_running_user_manager() {
    let fixture = fixture();
    let without_runtime = session_of(&[("PATH", fixture.bin.clone().into())]);
    assert_eq!(without_runtime.systemd_run, None);

    fs::remove_file(fixture.runtime.join("systemd/private")).expect("remove the socket file");
    let stopped_manager = session_of(&[
        ("PATH", fixture.bin.clone().into()),
        ("XDG_RUNTIME_DIR", fixture.runtime.clone().into()),
    ]);
    assert_eq!(stopped_manager.systemd_run, None);
}

#[test]
fn without_a_search_path_no_program_is_found() {
    let fixture = fixture();
    let session = session_of(&[("XDG_RUNTIME_DIR", fixture.runtime.clone().into())]);
    assert_eq!(session.gio, None);
    assert_eq!(session.systemd_run, None);
}

#[test]
fn the_session_bus_is_the_address_the_session_names() {
    let session = session_of(&[(
        "DBUS_SESSION_BUS_ADDRESS",
        "unix:path=/run/user/1000/bus".into(),
    )]);
    assert_eq!(
        session.session_bus.as_deref(),
        Some("unix:path=/run/user/1000/bus")
    );
}

#[test]
fn without_a_named_address_the_session_bus_is_the_runtime_folders_socket() {
    let fixture = fixture();
    write_file(&fixture.runtime.join("bus"), 0o600);
    let session = session_of(&[("XDG_RUNTIME_DIR", fixture.runtime.clone().into())]);
    assert_eq!(
        session.session_bus,
        Some(format!(
            "unix:path={}",
            fixture.runtime.join("bus").display()
        ))
    );
}

#[test]
fn a_session_without_a_bus_names_none() {
    let fixture = fixture();
    let session = session_of(&[("XDG_RUNTIME_DIR", fixture.runtime.clone().into())]);
    assert_eq!(session.session_bus, None);
}

#[test]
fn the_program_folders_are_the_search_path_in_its_order() {
    let session = session_of(&[("PATH", "/usr/local/bin:/usr/bin".into())]);
    assert_eq!(
        session.program_folders,
        [PathBuf::from("/usr/local/bin"), PathBuf::from("/usr/bin")]
    );
}

// =========================================================
// Applications folders
// =========================================================

fn folders(session: &LinuxSession) -> Vec<String> {
    session
        .application_folders
        .iter()
        .map(|folder| folder.display().to_string())
        .collect()
}

#[test]
fn the_applications_folders_follow_the_xdg_defaults_and_add_the_exports() {
    let session = session_of(&[("HOME", "/home/ada".into())]);
    assert_eq!(
        folders(&session),
        [
            "/home/ada/.local/share/applications",
            "/usr/local/share/applications",
            "/usr/share/applications",
            "/home/ada/.local/share/flatpak/exports/share/applications",
            "/var/lib/flatpak/exports/share/applications",
            "/var/lib/snapd/desktop/applications",
        ]
    );
}

#[test]
fn the_named_data_folders_keep_their_order_and_an_export_they_list() {
    let session = session_of(&[
        ("HOME", "/home/ada".into()),
        ("XDG_DATA_HOME", "/data/ada".into()),
        (
            "XDG_DATA_DIRS",
            "/var/lib/flatpak/exports/share:/usr/share:relative/share".into(),
        ),
    ]);
    assert_eq!(
        folders(&session),
        [
            "/data/ada/applications",
            "/var/lib/flatpak/exports/share/applications",
            "/usr/share/applications",
            "/home/ada/.local/share/flatpak/exports/share/applications",
            "/var/lib/snapd/desktop/applications",
        ]
    );
}

#[test]
fn without_a_home_folder_only_the_system_folders_count() {
    let session = session_of(&[]);
    assert_eq!(
        folders(&session),
        [
            "/usr/local/share/applications",
            "/usr/share/applications",
            "/var/lib/flatpak/exports/share/applications",
            "/var/lib/snapd/desktop/applications",
        ]
    );
}

// =========================================================
// Languages
// =========================================================

#[test]
fn the_language_is_the_locale_without_its_encoding() {
    let session = session_of(&[("LANG", "de_DE.UTF-8".into())]);
    assert_eq!(session.languages, ["de_DE"]);
}

#[test]
fn the_language_list_comes_before_the_locale_and_lc_all_before_lang() {
    let session = session_of(&[
        ("LANGUAGE", "sr_RS.UTF-8@latin:en_GB".into()),
        ("LC_ALL", "fr_FR.UTF-8".into()),
        ("LANG", "de_DE.UTF-8".into()),
    ]);
    assert_eq!(session.languages, ["sr_RS@latin", "en_GB", "fr_FR"]);
}

#[test]
fn the_c_locale_names_no_language() {
    let session = session_of(&[("LANG", "C.UTF-8".into())]);
    assert!(session.languages.is_empty());
}

#[test]
fn the_own_variables_are_those_that_start_with_torchsnap() {
    let session = session_of(&[
        ("TORCHSNAP_PROFILE_DIR", "/tmp/profile".into()),
        ("TORCHSNAP_TEST_INSTANCE", "1".into()),
        ("TORCHSNAPSHOT", "no".into()),
        ("HOME", "/home/jakob".into()),
    ]);

    let mut own = session.own_variables;
    own.sort();
    assert_eq!(own, ["TORCHSNAP_PROFILE_DIR", "TORCHSNAP_TEST_INSTANCE"]);
}

// =========================================================
// Buses and drives
// =========================================================

#[test]
fn only_na_and_no_of_logind_rule_an_action_out() {
    for answer in ["yes", "challenge", "inhibited"] {
        assert!(can_work(answer), "{answer}");
    }
    assert!(!can_work("na"));
    assert!(!can_work("no"));
}

#[test]
fn the_optical_drive_is_the_first_sr_device() {
    let folder = tempfile::tempdir().expect("create a temp dir");
    for device in ["sda", "sr1", "sr0"] {
        write_file(&folder.path().join(device), 0o600);
    }
    assert_eq!(
        optical_drive(folder.path()),
        Some(PathBuf::from("/dev/sr0"))
    );
}

#[test]
fn a_computer_without_an_sr_device_has_no_optical_drive() {
    let folder = tempfile::tempdir().expect("create a temp dir");
    write_file(&folder.path().join("nvme0n1"), 0o600);
    assert_eq!(optical_drive(folder.path()), None);
    assert_eq!(optical_drive(&folder.path().join("missing")), None);
}
