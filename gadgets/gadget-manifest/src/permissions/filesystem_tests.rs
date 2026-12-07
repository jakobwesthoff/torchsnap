// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::Manifest;
use crate::test_helpers::minimal;

// =====================================================
// Permissions: fs
// =====================================================

#[test]
fn fs_pattern_with_substitution_token_passes_metachar_check() {
    // Regression: the `${xdg-config}` token's literal `{`
    // and `}` must not trip the unsupported-glob-metachar
    // scan. The check should ignore characters inside
    // `${...}` substitutions.
    let m = Manifest::parse(&minimal(
        r#"[permissions.filesystem]
               read = ["${xdg-config}/ZeroTier/One/authtoken.secret"]"#,
    ))
    .expect("should parse");
    let fs = m.permissions.unwrap().filesystem.unwrap();
    assert_eq!(fs.read.len(), 1);
}

#[test]
fn fs_section_with_an_empty_read_list_and_no_pick_grants_nothing() {
    let err = Manifest::parse(&minimal(
        r#"[permissions.filesystem]
               read = []"#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("grants nothing"));
}

#[test]
fn fs_section_with_pick_false_alone_grants_nothing() {
    let err = Manifest::parse(&minimal(
        r#"[permissions.filesystem]
               pick = false"#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("grants nothing"));
}

#[test]
fn fs_pick_alone_is_a_grant() {
    let m = Manifest::parse(&minimal(
        r#"[permissions.filesystem]
               pick = true"#,
    ))
    .expect("pick alone parses");
    let fs = m.permissions.unwrap().filesystem.unwrap();
    assert!(fs.pick);
    assert!(fs.read.is_empty());
}

#[test]
fn fs_pick_beside_read_patterns_keeps_both() {
    let m = Manifest::parse(&minimal(
        r#"[permissions.filesystem]
               read = ["/etc/hosts"]
               pick = true"#,
    ))
    .expect("both parse");
    let fs = m.permissions.unwrap().filesystem.unwrap();
    assert!(fs.pick);
    assert_eq!(fs.read, ["/etc/hosts"]);
}

#[test]
fn fs_read_without_pick_does_not_pick() {
    let m = Manifest::parse(&minimal(
        r#"[permissions.filesystem]
               read = ["/etc/hosts"]"#,
    ))
    .expect("parses");
    assert!(!m.permissions.unwrap().filesystem.unwrap().pick);
}

#[test]
fn fs_section_rejects_an_unknown_key() {
    assert!(
        Manifest::parse(&minimal(
            r#"[permissions.filesystem]
               pick = true
               write = true"#,
        ))
        .is_err()
    );
}

#[test]
fn fs_pattern_rejects_traversal() {
    let err = Manifest::parse(&minimal(
        r#"[permissions.filesystem]
               read = ["/etc/../etc/hosts"]"#,
    ))
    .unwrap_err();
    assert!(err.to_string().contains("traversal segment"));
}

#[test]
fn fs_pattern_rejects_unknown_substitution_variable() {
    let err = Manifest::parse(&minimal(
        r#"[permissions.filesystem]
               read = ["${nope}/foo"]"#,
    ))
    .unwrap_err();
    assert!(
        crate::chain::Chain(&err)
            .to_string()
            .contains("unknown variable")
    );
}

#[test]
fn fs_pattern_rejects_relative_path() {
    for pattern in [
        "myapp/config.toml",
        "./config.toml",
        "*.toml",
        "home/${home}",
    ] {
        let err = Manifest::parse(&minimal(&format!(
            "[permissions.filesystem]\nread = [\"/etc/hosts\", \"{pattern}\"]"
        )))
        .expect_err(pattern);
        let message = err.to_string();
        assert!(message.contains("read[1]"), "{pattern}: {message}");
        assert!(message.contains("not absolute"), "{pattern}: {message}");
    }
}

#[test]
fn fs_pattern_accepts_absolute_and_variable_anchored_paths() {
    // The Windows forms are absolute there; zerotier's manifest lists
    // one next to the macOS and Linux paths.
    let m = Manifest::parse(&minimal(
        r#"[permissions.filesystem]
               read = [
                   "/etc/hosts",
                   "${home}/.myapprc",
                   'C:\ProgramData\MyApp\config.toml',
                   "d:/data/myapp.json",
               ]"#,
    ))
    .expect("should parse");
    assert_eq!(m.permissions.unwrap().filesystem.unwrap().read.len(), 4);
}

#[test]
fn fs_pattern_accepts_glob_metachars_star_and_doublestar() {
    let m = Manifest::parse(&minimal(
        r#"[permissions.filesystem]
               read = [
                   "${xdg-config}/myapp/*.toml",
                   "${xdg-data}/myapp/**/*.json",
               ]"#,
    ))
    .expect("should parse");
    let fs = m.permissions.unwrap().filesystem.unwrap();
    assert_eq!(fs.read.len(), 2);
}
