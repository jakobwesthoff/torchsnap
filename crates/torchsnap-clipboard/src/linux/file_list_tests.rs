// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;

fn paths(list: &[&str]) -> Vec<PathBuf> {
    list.iter().map(PathBuf::from).collect()
}

// The cases of clipboard-rs 1.0's `uri_paths_preserve_bytes_and_reject_remote_entries`,
// with a remote or malformed line dropped instead of failing the list.

#[test]
fn a_path_keeps_its_bytes_through_the_uri_list() {
    let path = PathBuf::from(OsString::from_vec(b"/x# %\n\xff".to_vec()));
    let encoded = encode_uri_list(std::slice::from_ref(&path));
    assert_eq!(encoded, "file:///x%23%20%25%0A%FF\r\n");
    assert_eq!(decode_uri_list(encoded.as_bytes()), [path]);
}

#[test]
fn remote_other_scheme_and_malformed_lines_are_dropped_and_the_rest_kept() {
    assert_eq!(
        decode_uri_list(b"file:///local\r\nfile://remote/no\r\nhttps://example.org/f\r\n"),
        paths(&["/local"])
    );
    assert!(decode_uri_list(b"file:///bad%0").is_empty());
}

#[test]
fn an_encoded_nul_or_slash_drops_the_line() {
    assert!(decode_uri_list(b"file:///nul%00").is_empty());
    assert!(decode_uri_list(b"file:///a%2Fb").is_empty());
}

#[test]
fn comments_empty_lines_and_localhost_are_accepted() {
    assert_eq!(
        decode_uri_list(b"# note\r\n\r\nfile://localhost/tmp/a\r\n"),
        paths(&["/tmp/a"])
    );
}

#[test]
fn paths_with_spaces_and_utf8_round_trip() {
    let list = paths(&["/home/me/My Files/größe.txt", "/tmp/日本.png"]);
    assert_eq!(decode_uri_list(encode_uri_list(&list).as_bytes()), list);
}

/// COSMIC Files separates its paths with `\r\n` (vm-results-extra.md:294).
#[test]
fn crlf_and_lf_separated_lists_both_decode() {
    assert_eq!(
        decode_uri_list(b"file:///a\r\nfile:///b"),
        paths(&["/a", "/b"])
    );
    assert_eq!(
        decode_uri_list(b"file:///a\nfile:///b\n"),
        paths(&["/a", "/b"])
    );
}

#[test]
fn gnome_copied_files_drop_their_copy_or_cut_line() {
    assert_eq!(
        decode_gnome_copied_files(b"copy\nfile:///a\nfile:///b"),
        paths(&["/a", "/b"])
    );
    assert_eq!(decode_gnome_copied_files(b"cut\nfile:///a"), paths(&["/a"]));
}

/// The bytes Thunar offers itself (vm-logs/xfce/watch-x11.log:136).
#[test]
fn gnome_copied_files_are_written_as_copy_without_a_trailing_newline() {
    assert_eq!(
        encode_gnome_copied_files(&paths(&["/a b", "/c"])),
        "copy\nfile:///a%20b\nfile:///c"
    );
}

#[test]
fn json_holds_the_paths_as_strings() {
    let list = paths(&["/a", "/b c"]);
    let json = paths_to_json(&list).expect("two paths");
    assert_eq!(json, br#"["/a","/b c"]"#);
    assert_eq!(json_to_paths(&json), list);
}

#[test]
fn a_path_that_is_not_utf8_is_dropped_from_json() {
    let list = vec![
        PathBuf::from(OsString::from_vec(b"/bad\xff".to_vec())),
        PathBuf::from("/good"),
    ];
    assert_eq!(
        paths_to_json(&list).expect("one path is left"),
        br#"["/good"]"#
    );
}

#[test]
fn an_empty_list_is_no_json() {
    assert_eq!(paths_to_json(&[]), None);
    let only_bad = [PathBuf::from(OsString::from_vec(b"/bad\xff".to_vec()))];
    assert_eq!(paths_to_json(&only_bad), None);
}

#[test]
fn json_that_is_not_a_list_of_strings_gives_no_paths() {
    assert!(json_to_paths(b"{}").is_empty());
    assert!(json_to_paths(b"not json").is_empty());
}
