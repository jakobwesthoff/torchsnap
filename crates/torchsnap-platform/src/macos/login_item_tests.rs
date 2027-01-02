// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::error_summary::{chain, find_source};

const EXECUTABLE: &str = "/Applications/Torchsnap.app/Contents/MacOS/torchsnap";

/// The plist releases up to 0.16 wrote, byte for byte
/// what `auto-launch` 0.6 generates for this name and path.
const RELEASED_PLIST: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n  \
<dict>\n  \
    <key>Label</key>\n  \
    <string>Torchsnap</string>\n  \
    <key>AssociatedBundleIdentifiers</key>\n  \
    <array></array>\n  \
    <key>ProgramArguments</key>\n  \
    <array><string>/Applications/Torchsnap.app/Contents/MacOS/torchsnap</string></array>\n  \
    <key>RunAtLoad</key>\n  \
    <true/>\n  \
    </dict>\n\
</plist>";

fn item(dir: &std::path::Path) -> MacLoginItem {
    MacLoginItem::new(dir.to_path_buf(), PathBuf::from(EXECUTABLE))
}

#[test]
fn empty_agents_directory_reads_as_disabled() {
    let dir = tempfile::tempdir().expect("temp dir is creatable");
    assert!(!item(dir.path()).is_enabled().expect("query succeeds"));
}

#[test]
fn missing_agents_directory_reads_as_disabled() {
    let dir = tempfile::tempdir().expect("temp dir is creatable");
    let item = item(&dir.path().join("LaunchAgents"));
    assert!(!item.is_enabled().expect("query succeeds"));
}

#[test]
fn plist_written_by_releases_up_to_0_16_reads_as_enabled() {
    let dir = tempfile::tempdir().expect("temp dir is creatable");
    std::fs::write(dir.path().join("Torchsnap.plist"), RELEASED_PLIST).expect("write");
    assert!(item(dir.path()).is_enabled().expect("query succeeds"));
}

#[test]
fn enabling_writes_the_plist_releases_up_to_0_16_wrote() {
    let dir = tempfile::tempdir().expect("temp dir is creatable");
    item(dir.path()).set_enabled(true).expect("enable succeeds");
    let written = std::fs::read_to_string(dir.path().join("Torchsnap.plist")).expect("read");
    assert_eq!(written, RELEASED_PLIST);
}

#[test]
fn enabling_creates_the_agents_directory() {
    let dir = tempfile::tempdir().expect("temp dir is creatable");
    let agents = dir.path().join("Library/LaunchAgents");
    let item = item(&agents);
    item.set_enabled(true).expect("enable succeeds");
    assert!(item.is_enabled().expect("query succeeds"));
}

#[test]
fn enabling_twice_keeps_one_current_plist() {
    let dir = tempfile::tempdir().expect("temp dir is creatable");
    std::fs::write(dir.path().join("Torchsnap.plist"), "stale").expect("write");
    let item = item(dir.path());
    item.set_enabled(true).expect("first enable");
    item.set_enabled(true).expect("second enable");
    let written = std::fs::read_to_string(dir.path().join("Torchsnap.plist")).expect("read");
    assert_eq!(written, RELEASED_PLIST);
}

#[test]
fn disabling_removes_a_plist_of_releases_up_to_0_16() {
    let dir = tempfile::tempdir().expect("temp dir is creatable");
    std::fs::write(dir.path().join("Torchsnap.plist"), RELEASED_PLIST).expect("write");
    let item = item(dir.path());
    item.set_enabled(false).expect("disable succeeds");
    assert!(!item.is_enabled().expect("query succeeds"));
    assert!(!dir.path().join("Torchsnap.plist").exists());
}

#[test]
fn disabling_when_disabled_succeeds() {
    let dir = tempfile::tempdir().expect("temp dir is creatable");
    item(dir.path())
        .set_enabled(false)
        .expect("nothing to remove");
}

#[test]
fn disabling_leaves_other_agents_alone() {
    let dir = tempfile::tempdir().expect("temp dir is creatable");
    std::fs::write(dir.path().join("Other.plist"), "other").expect("write");
    item(dir.path())
        .set_enabled(false)
        .expect("disable succeeds");
    assert!(dir.path().join("Other.plist").exists());
}

#[test]
fn markup_characters_in_the_path_are_escaped() {
    let dir = tempfile::tempdir().expect("temp dir is creatable");
    let item = MacLoginItem::new(
        dir.path().to_path_buf(),
        PathBuf::from("/A&B/<x>/torchsnap"),
    );
    item.set_enabled(true).expect("enable succeeds");
    let written = std::fs::read_to_string(dir.path().join("Torchsnap.plist")).expect("read");
    assert!(written.contains("<string>/A&amp;B/&lt;x&gt;/torchsnap</string>"));
}

#[test]
fn relative_executable_is_refused_without_writing() {
    let dir = tempfile::tempdir().expect("temp dir is creatable");
    let item = MacLoginItem::new(dir.path().to_path_buf(), PathBuf::from("torchsnap"));
    let error = item
        .set_enabled(true)
        .expect_err("relative path is refused");
    assert!(matches!(
        error,
        PlatformError::Failed {
            operation: "LoginItem::set_enabled",
            ..
        }
    ));
    assert!(!dir.path().join("Torchsnap.plist").exists());
}

#[test]
fn unknown_locations_fail_every_call() {
    let item = MacLoginItem {
        agents_dir: None,
        executable: None,
    };
    assert!(item.is_enabled().is_err());
    assert!(item.set_enabled(true).is_err());
    assert!(item.set_enabled(false).is_err());
}

#[test]
fn unwritable_agents_directory_reports_failure() {
    let dir = tempfile::tempdir().expect("temp dir is creatable");
    let blocker = dir.path().join("LaunchAgents");
    std::fs::write(&blocker, "a file where the directory belongs").expect("write");
    let error = item(&blocker)
        .set_enabled(true)
        .expect_err("directory is blocked");
    assert!(matches!(error, PlatformError::Failed { .. }));
    assert!(
        find_source::<std::io::Error>(&error).is_some(),
        "the OS error is a source: {}",
        chain(&error)
    );
    assert!(
        chain(&error).starts_with(&format!(
            "LoginItem::set_enabled failed: could not create {}: ",
            blocker.display()
        )),
        "the Settings line keeps the old sentence: {}",
        chain(&error)
    );
}

#[test]
fn a_plist_that_cannot_be_removed_keeps_the_os_error_as_its_source() {
    let dir = tempfile::tempdir().expect("temp dir is creatable");
    // A non-empty directory where the plist belongs: `remove_file`
    // refuses it for a reason other than "not found".
    let plist = dir.path().join("Torchsnap.plist");
    std::fs::create_dir(&plist).expect("creates");
    std::fs::write(plist.join("inner"), "x").expect("writes");

    let error = item(dir.path())
        .set_enabled(false)
        .expect_err("a directory is not removed as a file");

    assert!(
        find_source::<std::io::Error>(&error).is_some(),
        "{}",
        chain(&error)
    );
    assert!(
        chain(&error).starts_with(&format!(
            "LoginItem::set_enabled failed: could not remove {}: ",
            plist.display()
        )),
        "the Settings line keeps the old sentence: {}",
        chain(&error)
    );
}

#[test]
fn a_plist_that_cannot_be_written_keeps_the_os_error_as_its_source() {
    let dir = tempfile::tempdir().expect("temp dir is creatable");
    let plist = dir.path().join("Torchsnap.plist");
    std::fs::create_dir(&plist).expect("creates");

    let error = item(dir.path())
        .set_enabled(true)
        .expect_err("a directory is not written as a file");

    assert!(
        find_source::<std::io::Error>(&error).is_some(),
        "{}",
        chain(&error)
    );
    assert!(
        chain(&error).starts_with(&format!(
            "LoginItem::set_enabled failed: could not write {}: ",
            plist.display()
        )),
        "the Settings line keeps the old sentence: {}",
        chain(&error)
    );
}
