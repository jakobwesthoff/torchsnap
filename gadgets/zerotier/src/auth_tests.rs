// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn macos_candidates_include_system_and_user_paths() {
    let paths = candidate_paths(&Os::Macos, "/Users/test/Library/Application Support");
    assert_eq!(paths.len(), 2);
    assert_eq!(
        paths[0],
        "/Library/Application Support/ZeroTier/One/authtoken.secret"
    );
    assert_eq!(
        paths[1],
        "/Users/test/Library/Application Support/ZeroTier/One/authtoken.secret"
    );
}

#[test]
fn linux_candidate_is_daemon_path_only() {
    let paths = candidate_paths(&Os::Linux, "/home/test/.config");
    assert_eq!(
        paths,
        vec!["/var/lib/zerotier-one/authtoken.secret".to_string()]
    );
}

#[test]
fn windows_candidate_is_programdata_path() {
    let paths = candidate_paths(&Os::Windows, "C:\\Users\\test\\AppData\\Roaming");
    assert_eq!(paths.len(), 1);
    assert!(paths[0].contains("ProgramData"));
}

#[test]
fn other_os_yields_no_candidates() {
    let paths = candidate_paths(&Os::Other("haiku".into()), "/anywhere");
    assert!(paths.is_empty());
}

#[test]
fn bytes_to_token_strips_surrounding_whitespace() {
    let token = bytes_to_token(b"  abc123\n").expect("non-empty");
    assert_eq!(token, "abc123");
}

#[test]
fn bytes_to_token_rejects_empty_and_whitespace_only_files() {
    assert!(bytes_to_token(b"").is_none());
    assert!(bytes_to_token(b"   \n\t").is_none());
}

#[test]
fn bytes_to_token_rejects_non_utf8() {
    assert!(bytes_to_token(&[0xff, 0xfe, 0x00]).is_none());
}
