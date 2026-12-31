// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
// Creating a symlink needs a privilege on Windows, so the tests that
// build one run on unix only.
#[cfg(unix)]
use std::os::unix::fs::symlink;
use tempfile::TempDir;

use torchsnap_base::paths::{GadgetPaths, PlatformPaths};

fn ctx_for(tmp: &TempDir) -> GadgetPaths {
    let root = tmp.path().to_path_buf();
    GadgetPaths {
        platform: std::sync::Arc::new(PlatformPaths {
            home: root.join("home"),
            xdg_config: root.join("xdg-config"),
            xdg_data: root.join("xdg-data"),
        }),
        gadget_data: root.join("gadget-data"),
        gadget_archive: root.join("gadget-archive"),
    }
}

// ─── validate_request_path ─────────────────────────────

#[test]
fn validate_request_path_accepts_clean_absolute() {
    validate_request_path("/etc/hosts").expect("clean absolute");
}

#[test]
fn validate_request_path_rejects_empty() {
    match validate_request_path("") {
        Err(FilesystemCapError::InvalidPath(_)) => {}
        other => panic!("expected InvalidPath, got {other:?}"),
    }
}

#[test]
fn validate_request_path_rejects_relative() {
    match validate_request_path("etc/hosts") {
        Err(FilesystemCapError::InvalidPath(_)) => {}
        other => panic!("expected InvalidPath, got {other:?}"),
    }
}

#[test]
fn validate_request_path_rejects_traversal() {
    for bad in ["/foo/../bar", "/foo/./bar", "/.."] {
        match validate_request_path(bad) {
            Err(FilesystemCapError::InvalidPath(_)) => {}
            other => panic!("{bad}: expected InvalidPath, got {other:?}"),
        }
    }
}

#[test]
fn validate_request_path_rejects_double_slash() {
    match validate_request_path("/foo//bar") {
        Err(FilesystemCapError::InvalidPath(_)) => {}
        other => panic!("expected InvalidPath, got {other:?}"),
    }
}

#[test]
fn validate_request_path_rejects_nul_byte() {
    match validate_request_path("/foo\0bar") {
        Err(FilesystemCapError::InvalidPath(_)) => {}
        other => panic!("expected InvalidPath, got {other:?}"),
    }
}

// ─── canonicalize_pattern ──────────────────────────────

#[cfg(unix)]
#[test]
fn canonicalize_pattern_resolves_existing_path() {
    let tmp = TempDir::new().expect("tempdir");
    let real = tmp.path().join("real");
    std::fs::create_dir(&real).expect("mkdir");
    let link = tmp.path().join("link");
    symlink(&real, &link).expect("symlink");
    std::fs::write(real.join("file.txt"), b"content").expect("write");

    let pattern = format!("{}/file.txt", link.display());
    let canonical = canonicalize_pattern(&pattern);
    let real_canonical = std::fs::canonicalize(&real).expect("canonicalize real");
    assert_eq!(canonical, format!("{}/file.txt", real_canonical.display()));
}

#[test]
fn canonicalize_pattern_preserves_glob_suffix() {
    let tmp = TempDir::new().expect("tempdir");
    let real = tmp.path().join("real");
    std::fs::create_dir(&real).expect("mkdir");

    let pattern = format!("{}/*.txt", real.display());
    let canonical = canonicalize_pattern(&pattern);
    let real_canonical = std::fs::canonicalize(&real).expect("canonicalize real");
    assert_eq!(canonical, format!("{}/*.txt", real_canonical.display()));
}

#[test]
fn canonicalize_pattern_handles_nonexistent_leaf() {
    let tmp = TempDir::new().expect("tempdir");
    let real = tmp.path().join("real");
    std::fs::create_dir(&real).expect("mkdir");

    // File doesn't exist yet — the deepest existing ancestor is `real`.
    let pattern = format!("{}/missing.txt", real.display());
    let canonical = canonicalize_pattern(&pattern);
    let real_canonical = std::fs::canonicalize(&real).expect("canonicalize real");
    assert_eq!(
        canonical,
        format!("{}/missing.txt", real_canonical.display())
    );
}

#[test]
fn canonicalize_pattern_returns_unchanged_on_unresolvable() {
    let pattern = "/this/path/cannot/exist/anywhere/sane/file.txt";
    let canonical = canonicalize_pattern(pattern);
    // Best effort: at minimum the input survives; if `/` happens to
    // canonicalize the result still contains the unchanged suffix.
    assert!(canonical.ends_with("/this/path/cannot/exist/anywhere/sane/file.txt"));
}

// ─── compile_fs_patterns ───────────────────────────────

#[test]
fn compile_fs_patterns_substitutes_variables() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    std::fs::create_dir_all(&ctx.platform.xdg_config).expect("mkdir xdg-config");
    let target = ctx.platform.xdg_config.join("config.toml");
    std::fs::write(&target, b"x").expect("write");

    let allowlist =
        compile_fs_patterns(&["${xdg-config}/config.toml".into()], &ctx).expect("compile");

    let canonical_target = std::fs::canonicalize(&target).expect("canonicalize");
    assert!(allowlist.globset.is_match(&canonical_target));
}

#[test]
fn compile_fs_patterns_star_stays_in_one_segment() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    let root = std::fs::canonicalize(tmp.path()).expect("canonicalize");
    let root = root.display();

    let allowlist = compile_fs_patterns(
        &[format!("{root}/one/*.json"), format!("{root}/many/**")],
        &ctx,
    )
    .expect("compile");

    let matches = |path: String| allowlist.globset.is_match(path);
    assert!(matches(format!("{root}/one/a.json")));
    assert!(!matches(format!("{root}/one/sub/a.json")));
    assert!(matches(format!("{root}/many/sub/deeper/a.json")));
}

#[test]
fn compile_fs_patterns_rejects_unknown_variable() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    let err = compile_fs_patterns(&["${nope}/x".into()], &ctx).expect_err("should fail");
    assert!(err.to_string().contains("substitution failed"));
}

#[test]
fn compile_fs_patterns_rejects_unsupported_glob_metacharacter() {
    // Brace alternation, `?`, and character classes are
    // not part of the supported glob surface — only `*`
    // and `**`. The check runs after substitution so a
    // legitimate `${xdg-config}` token never trips it.
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    for pattern in ["/etc/{a,b}.conf", "/etc/h?st", "/etc/[abc].conf"] {
        let err = compile_fs_patterns(&[pattern.into()], &ctx)
            .expect_err(&format!("expected rejection for `{pattern}`"));
        assert!(
            err.to_string().contains("unsupported glob metacharacter"),
            "pattern `{pattern}`: {err}"
        );
    }
}

#[test]
fn the_messages_of_a_rejected_pattern_in_full() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    let text = |pattern: &str| {
        let err = compile_fs_patterns(&[pattern.into()], &ctx).expect_err(pattern);
        format!("{err:#}")
    };

    assert_eq!(
        text("${nope}/x"),
        "`[permissions.filesystem]` pattern `${nope}/x` substitution failed: unknown \
             variable `${nope}`"
    );
    assert_eq!(
        text("/etc/h?st"),
        "`[permissions.filesystem]` pattern `/etc/h?st` uses unsupported glob \
             metacharacter `?`; only `*` (single segment) and `**` (multi-segment) are accepted"
    );
}

// ─── Backslashes in patterns ───────────────────────────

/// The request for `path` against a cap built from `patterns` with
/// `home` as the `${home}` directory.
fn allows(tmp: &TempDir, patterns: &[&str], path: &Path) -> bool {
    let ctx = ctx_for(tmp);
    let patterns: Vec<String> = patterns.iter().map(|p| (*p).to_string()).collect();
    let allowlist = compile_fs_patterns(&patterns, &ctx).expect("patterns compile");
    match resolve_request(&allowlist, path.to_str().expect("utf-8 path")) {
        Ok(_) => true,
        Err(FilesystemCapError::Denied(_)) => false,
        Err(other) => panic!("{}: {other:?}", path.display()),
    }
}

#[test]
fn a_backslash_does_not_escape_the_next_character() {
    let tmp = TempDir::new().expect("tempdir");
    let ssh = ctx_for(&tmp).platform.home.join(".ssh");
    std::fs::create_dir_all(&ssh).expect("mkdir .ssh");
    std::fs::write(ssh.join("key"), "secret").expect("write key");

    assert!(!allows(&tmp, &["${home}/.ss\\h/**"], &ssh.join("key")));
}

#[cfg(unix)]
#[test]
fn a_backslash_matches_a_literal_backslash_in_a_name() {
    let tmp = TempDir::new().expect("tempdir");
    let dir = ctx_for(&tmp).platform.home.join(".ss\\h");
    std::fs::create_dir_all(&dir).expect("mkdir");
    std::fs::write(dir.join("x"), "x").expect("write");
    std::fs::write(dir.parent().expect("parent").join("a\\"), "a").expect("write a");
    let home = ctx_for(&tmp).platform.home.clone();

    assert!(allows(&tmp, &["${home}/.ss\\h/**"], &dir.join("x")));
    assert!(allows(&tmp, &["${home}/a\\"], &home.join("a\\")));
}

/// The review sets a pattern aside as "for other systems" only when it
/// cannot reach a file here. Every pattern it sets aside on this
/// system must be denied for every file a gadget could ask for.
#[test]
fn nothing_the_review_sets_aside_is_readable_here() {
    use torchsnap_base::paths::{Platform, is_for_other_system};

    let tmp = TempDir::new().expect("tempdir");
    let home = ctx_for(&tmp).platform.home.clone();
    let mut probes = Vec::new();
    let mut files = vec![".ssh/key", "Library/x", "a b/x"];
    // A backslash cannot be part of a file name on Windows.
    if cfg!(unix) {
        files.push(".ss\\h/key");
    }
    for relative in files {
        let file = home.join(relative);
        std::fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
        std::fs::write(&file, "x").expect("write probe");
        probes.push(file);
    }
    probes.extend(
        ["/etc/hosts", "/private/etc/hosts", "/usr/share/dict/words"]
            .map(PathBuf::from)
            .into_iter()
            .filter(|path| path.exists()),
    );

    let patterns = [
        "${home}/.ss\\h/**",
        "${home}/.ssh/**",
        "${home}/Library/**",
        "${home}/a\\ b/**",
        "/etc/**",
        "/private/etc/**",
        "/var/lib/**",
        "/usr/share/**",
        "/proc/**",
        "/sys/**",
        "/run/**",
        "/Library/**",
        "C:\\Users\\x\\**",
        "d:/data/**",
    ];
    let mut set_aside = 0;
    for pattern in patterns {
        if !is_for_other_system(pattern, Platform::current()) {
            continue;
        }
        set_aside += 1;
        for probe in &probes {
            assert!(
                !allows(&tmp, &[pattern], probe),
                "`{pattern}` is set aside for other systems but allows {}",
                probe.display()
            );
        }
    }
    assert!(set_aside > 0, "the list holds patterns of other systems");
}

#[test]
fn a_rejected_pattern_is_a_permission_error_with_the_pattern() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);

    let err = compile_fs_patterns(&["/etc/h?st".into()], &ctx).expect_err("rejected");

    assert!(matches!(
        torchsnap_base::error::find_source::<PermissionError>(&*err),
        Some(PermissionError::UnsupportedGlobCharacter { pattern, character: '?' })
            if pattern == "/etc/h?st"
    ));
}

#[test]
fn compile_fs_patterns_accepts_substitution_token_braces() {
    // Regression: a `${xdg-config}` token must not trip
    // the metacharacter check — the braces there belong
    // to the substitution syntax, and after substitution
    // they're gone entirely.
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    std::fs::create_dir_all(&ctx.platform.xdg_config).expect("mkdir xdg-config");
    compile_fs_patterns(
        &["${xdg-config}/ZeroTier/One/authtoken.secret".into()],
        &ctx,
    )
    .expect("compile should succeed for substitution-only pattern");
}

// ─── resolve_request ───────────────────────────────────

#[test]
fn resolve_request_accepts_allowed_existing_path() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    std::fs::create_dir_all(&ctx.platform.xdg_config).expect("mkdir");
    let path = ctx.platform.xdg_config.join("ok.txt");
    std::fs::write(&path, b"hello").expect("write");

    let allowlist = compile_fs_patterns(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");

    let canonical = resolve_request(&allowlist, path.to_str().unwrap()).expect("allowed");
    assert_eq!(canonical, std::fs::canonicalize(&path).unwrap());
}

#[test]
fn resolve_request_denies_path_outside_allowlist() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    std::fs::create_dir_all(&ctx.platform.xdg_config).expect("mkdir xdg");
    std::fs::create_dir_all(&ctx.platform.home).expect("mkdir home");
    let outside = ctx.platform.home.join("secret.txt");
    std::fs::write(&outside, b"nope").expect("write");

    let allowlist = compile_fs_patterns(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");

    match resolve_request(&allowlist, outside.to_str().unwrap()) {
        Err(FilesystemCapError::Denied(_)) => {}
        other => panic!("expected Denied, got {other:?}"),
    }
}

/// The path a gadget asked for can come from what a person typed, and
/// the error text reaches the log file.
#[test]
fn a_rejected_request_path_is_not_quoted_in_its_error() {
    for path in ["relative-SECRET.txt", "/a//SECRET", "/a/../SECRET"] {
        let error = validate_request_path(path).expect_err("rejected");
        assert!(!error.to_string().contains("SECRET"), "{path}: {error}");
    }
}

#[test]
fn a_denied_request_names_no_path() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    std::fs::create_dir_all(&ctx.platform.xdg_config).expect("mkdir xdg");
    std::fs::create_dir_all(&ctx.platform.home).expect("mkdir home");
    let outside = ctx.platform.home.join("SECRET-denied.txt");
    std::fs::write(&outside, b"nope").expect("write");
    let allowlist = compile_fs_patterns(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");

    let error = resolve_request(&allowlist, outside.to_str().unwrap()).expect_err("denied");

    assert!(!error.to_string().contains("SECRET"), "{error}");
}

#[test]
fn resolve_request_returns_not_found_for_missing_path() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    std::fs::create_dir_all(&ctx.platform.xdg_config).expect("mkdir");
    let allowlist = compile_fs_patterns(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");

    let missing = ctx.platform.xdg_config.join("missing.txt");
    match resolve_request(&allowlist, missing.to_str().unwrap()) {
        Err(FilesystemCapError::NotFound) => {}
        other => panic!("expected NotFound, got {other:?}"),
    }
}

#[cfg(unix)]
#[test]
fn resolve_request_follows_symlink_target_through_allowlist() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    std::fs::create_dir_all(&ctx.platform.xdg_config).expect("mkdir xdg");
    std::fs::create_dir_all(&ctx.platform.home).expect("mkdir home");

    // Real file lives inside xdg_config; a symlink in xdg_config
    // points to it. Both source and target are inside the
    // allowlist so the read should succeed.
    let real = ctx.platform.xdg_config.join("real.txt");
    std::fs::write(&real, b"contents").expect("write");
    let link = ctx.platform.xdg_config.join("link.txt");
    symlink(&real, &link).expect("symlink");

    let allowlist = compile_fs_patterns(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");

    resolve_request(&allowlist, link.to_str().unwrap()).expect("symlink-to-allowed");
}

#[cfg(unix)]
#[test]
fn resolve_request_denies_symlink_pointing_outside_allowlist() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    std::fs::create_dir_all(&ctx.platform.xdg_config).expect("mkdir xdg");
    std::fs::create_dir_all(&ctx.platform.home).expect("mkdir home");

    // Real file lives in `home` (not in allowlist); a symlink in
    // xdg_config (which IS in allowlist) points to it. Resolving
    // through the symlink to the real path must fail because
    // the real path is outside the allowlist.
    let real = ctx.platform.home.join("escape.txt");
    std::fs::write(&real, b"escape").expect("write");
    let link = ctx.platform.xdg_config.join("link.txt");
    symlink(&real, &link).expect("symlink");

    let allowlist = compile_fs_patterns(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");

    match resolve_request(&allowlist, link.to_str().unwrap()) {
        Err(FilesystemCapError::Denied(_)) => {}
        other => panic!("expected Denied (symlink escape), got {other:?}"),
    }
}

#[test]
fn resolve_request_rejects_traversal_in_request() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    let allowlist = compile_fs_patterns(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");

    match resolve_request(&allowlist, "/etc/../etc/hosts") {
        Err(FilesystemCapError::InvalidPath(_)) => {}
        other => panic!("expected InvalidPath, got {other:?}"),
    }
}

// ─── FilesystemCap construction ────────────────────────

#[test]
fn new_compiles_patterns() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    std::fs::create_dir_all(&ctx.platform.xdg_config).expect("mkdir xdg-config");

    let cap = FilesystemCap::new(&["${xdg-config}/*.txt".into()], &ctx, &[])
        .expect("construction succeeds");
    assert!(!cap.allowlist.canonical_patterns.is_empty());
}

// ─── A cap below a test root ───────────────────────────

/// Writes `contents` to the file below `root` that a guest names
/// `guest_path`.
fn put_below(root: &Path, guest_path: &str, contents: &[u8]) {
    let file = root.join(guest_path.trim_start_matches('/'));
    std::fs::create_dir_all(file.parent().expect("a guest path has a parent")).expect("mkdir");
    std::fs::write(file, contents).expect("write");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rooted_cap_finds_a_permitted_path_below_its_root() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    let root = tmp.path().join("root");
    let plist = "/Applications/Example.app/Contents/Info.plist";
    put_below(&root, plist, b"<plist/>");

    let cap = FilesystemCap::below_root(&[plist.into()], &ctx, &root).expect("compile");

    assert!(cap.file_exists(plist));
    assert_eq!(
        cap.read_file(plist, false).expect("the file reads"),
        b"<plist/>"
    );
    let metadata = cap.metadata(plist).expect("the metadata reads");
    assert_eq!(metadata.size, 8);
    assert!(!metadata.is_symlink);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_modification_time_is_signed_milliseconds_since_the_epoch() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    std::fs::write(dir.join("fresh.dat"), b"x").expect("write");

    let fresh = dir.join("fresh.dat");
    let metadata = cap
        .metadata(fresh.to_str().expect("utf-8 path"))
        .expect("metadata");

    let now = torchsnap_base::time::now_unix_ms();
    assert!(
        (now - 60_000..=now + 60_000).contains(&metadata.modified_unix_ms),
        "{} is not near {now}",
        metadata.modified_unix_ms
    );
}

#[test]
fn a_too_large_refusal_names_the_limit_it_carries() {
    let refusal = FilesystemCapError::TooLarge { limit: 4_096 };

    assert_eq!(
        refusal.to_string(),
        "the file is longer than the 4096-byte read limit"
    );
}

/// A pattern's variables name directories on the real disk; in a rooted
/// cap they name the same directories below the root.
#[tokio::test(flavor = "multi_thread")]
async fn a_rooted_cap_substitutes_variables_before_it_adds_the_root() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    let root = tmp.path().join("root");
    let guest = ctx.platform.xdg_config.join("settings.json");
    let guest = guest.to_str().expect("utf-8 path");
    put_below(&root, guest, b"{}");

    let cap =
        FilesystemCap::below_root(&["${xdg-config}/*.json".into()], &ctx, &root).expect("compile");

    assert!(cap.file_exists(guest));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rooted_cap_does_not_see_the_real_disk() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    let root = tmp.path().join("root");
    std::fs::create_dir(&root).expect("mkdir root");
    let real = tmp.path().join("outside").join("real.txt");
    std::fs::create_dir_all(real.parent().expect("parent")).expect("mkdir");
    std::fs::write(&real, b"real").expect("write");
    let real = real.to_str().expect("utf-8 path");

    let cap = FilesystemCap::below_root(&[real.into()], &ctx, &root).expect("compile");

    assert!(!cap.file_exists(real));
    assert!(matches!(
        cap.read_file(real, false),
        Err(FilesystemCapError::NotFound)
    ));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_symlink_below_the_root_cannot_leave_it() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    let root = tmp.path().join("root");
    let secret = tmp.path().join("outside").join("secret.txt");
    std::fs::create_dir_all(secret.parent().expect("parent")).expect("mkdir");
    std::fs::write(&secret, b"secret").expect("write");
    std::fs::create_dir_all(root.join("data")).expect("mkdir data");
    symlink(&secret, root.join("data/link.txt")).expect("symlink");

    let cap = FilesystemCap::below_root(&["/data/**".into()], &ctx, &root).expect("compile");

    let result = cap.read_file("/data/link.txt", false);
    assert!(
        matches!(result, Err(FilesystemCapError::Denied(_))),
        "{result:?}"
    );
    assert!(!cap.file_exists("/data/link.txt"));
}

/// Compiling a pattern resolves the symlinks of its fixed part, so a
/// linked directory below the root would turn `/data/**` into a
/// pattern for the link's target outside the root.
#[cfg(unix)]
#[test]
fn a_pattern_through_a_linked_directory_that_leaves_the_root_is_refused() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    let root = tmp.path().join("root");
    let outside = tmp.path().join("outside");
    std::fs::create_dir_all(&outside).expect("mkdir outside");
    std::fs::write(outside.join("secret.txt"), b"secret").expect("write");
    std::fs::create_dir_all(&root).expect("mkdir root");
    symlink(&outside, root.join("data")).expect("symlink");

    let error = FilesystemCap::below_root(&["/data/**".into()], &ctx, &root)
        .err()
        .expect("a pattern that leaves the root is refused");

    assert!(
        format!("{error:#}").contains("lies outside the test root"),
        "{error:#}"
    );
}

#[test]
fn a_pattern_without_a_leading_slash_is_refused_below_a_root() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    let root = tmp.path().join("root");
    std::fs::create_dir_all(root.join("data")).expect("mkdir data");

    let error = FilesystemCap::below_root(&["data/**".into()], &ctx, &root)
        .err()
        .expect("a pattern that does not start below the root is refused");

    assert!(
        format!("{error:#}").contains("lies outside the test root"),
        "{error:#}"
    );
}

/// The root's text is put in front of every pattern, so a root the
/// pattern syntax would read as a glob or a variable is refused.
#[test]
fn a_root_the_pattern_syntax_would_read_is_refused() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    for name in ["glob*root", "brace{root", "var${home}root", "class[root"] {
        let root = tmp.path().join(name);
        std::fs::create_dir(&root).expect("mkdir root");

        let error = FilesystemCap::below_root(&["/x".into()], &ctx, &root)
            .err()
            .unwrap_or_else(|| panic!("`{name}` is accepted as a root"));

        assert!(
            format!("{error:#}").contains("a character the pattern syntax reads"),
            "{name}: {error:#}"
        );
    }
}

#[test]
fn a_missing_root_is_refused() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);

    let result = FilesystemCap::below_root(&["/x".into()], &ctx, &tmp.path().join("missing"));

    assert!(result.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rooted_cap_validates_the_guest_path_as_given() {
    let tmp = TempDir::new().expect("tempdir");
    let ctx = ctx_for(&tmp);
    let root = tmp.path().join("root");
    put_below(&root, "/data/file.txt", b"x");

    let cap = FilesystemCap::below_root(&["/data/**".into()], &ctx, &root).expect("compile");

    for bad in ["data/file.txt", "/data/../data/file.txt", "/data//file.txt"] {
        assert!(
            matches!(
                cap.read_file(bad, false),
                Err(FilesystemCapError::InvalidPath(_))
            ),
            "{bad}"
        );
    }
}

// ─── What a gadget sees, and what the host keeps ─────────

/// A cap that allows `*.dat` under the config directory, the directory
/// itself and a file in it that the operating system will not open.
#[cfg(unix)]
fn cap_with_an_unreadable_file(tmp: &TempDir) -> (FilesystemCap, PathBuf) {
    use std::os::unix::fs::PermissionsExt as _;

    let ctx = ctx_for(tmp);
    std::fs::create_dir_all(&ctx.platform.xdg_config).expect("mkdir config");
    let file = ctx.platform.xdg_config.join("locked.dat");
    std::fs::write(&file, b"secret").expect("write");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    let cap = FilesystemCap::new(&["${xdg-config}/*.dat".into()], &ctx, &[]).expect("compile");
    (cap, file)
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_io_failure_reaches_the_guest_as_the_os_message() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, file) = cap_with_an_unreadable_file(&tmp);
    if std::fs::File::open(&file).is_ok() {
        return; // privileged user: the file opens regardless
    }

    let error = cap
        .read_file(file.to_str().expect("utf-8 path"), false)
        .expect_err("the file is not readable");

    match error {
        FilesystemCapError::Io(source) => {
            assert_eq!(source.to_string(), "Permission denied (os error 13)");
        }
        other => panic!("expected Io, got {other:?}"),
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_io_failure_keeps_the_io_error_as_its_source() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, file) = cap_with_an_unreadable_file(&tmp);
    if std::fs::File::open(&file).is_ok() {
        return; // privileged user: the file opens regardless
    }

    let error = cap
        .read_file(file.to_str().expect("utf-8 path"), false)
        .expect_err("the file is not readable");

    let io = torchsnap_base::error::find_source::<std::io::Error>(&error)
        .unwrap_or_else(|| panic!("{error:?} has no io::Error among its sources"));
    assert_eq!(io.raw_os_error(), Some(13));
}

// ─── Only bounded regular files are read ──────────────────

/// A cap that allows every `*.dat` under the config directory, which
/// exists.
fn cap_for_dat_files(tmp: &TempDir) -> (FilesystemCap, PathBuf) {
    let ctx = ctx_for(tmp);
    std::fs::create_dir_all(&ctx.platform.xdg_config).expect("mkdir config");
    let cap = FilesystemCap::new(&["${xdg-config}/*.dat".into()], &ctx, &[]).expect("compile");
    (cap, ctx.platform.xdg_config.clone())
}

fn read(cap: &FilesystemCap, path: &Path) -> Result<Vec<u8>, FilesystemCapError> {
    cap.read_file(path.to_str().expect("utf-8 path"), false)
}

/// Runs `work` on its own thread and gives it ten seconds. A read that
/// opens a FIFO blocks until a writer shows up.
#[cfg(unix)]
fn answers_within<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || drop(sender.send(work())));
    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the read blocked on the FIFO instead of refusing it")
}

#[cfg(unix)]
fn make_fifo(path: &Path) {
    let made = std::process::Command::new("mkfifo")
        .arg(path)
        .status()
        .expect("mkfifo exists on unix");
    assert!(made.success());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_fifo_is_refused_without_blocking() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let fifo = dir.join("pipe.dat");
    make_fifo(&fifo);

    let result = answers_within(move || read(&cap, &fifo));

    assert!(
        matches!(result, Err(FilesystemCapError::NotAFile)),
        "{result:?}"
    );
}

/// The refusal must not open the FIFO: a writer that waits in its own
/// open would be woken and its next write would break.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn refusing_a_fifo_leaves_its_waiting_writer_waiting() {
    use std::os::unix::fs::OpenOptionsExt as _;

    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let fifo = dir.join("pipe.dat");
    make_fifo(&fifo);
    let (opened, writer_opened) = std::sync::mpsc::channel();
    let writer_path = fifo.clone();
    let writer = std::thread::spawn(move || {
        let handle = std::fs::OpenOptions::new().write(true).open(writer_path);
        torchsnap_base::best_effort::discard(
            opened.send(()),
            "the test stopped listening once it has its answer",
        );
        drop(handle);
    });
    // The writer's open parks in the kernel until a reader opens. The
    // read below returns first, so a writer that got through shows up
    // on the channel by the time the refusal came back.
    let result = read(&cap, &fifo);
    assert!(matches!(result, Err(FilesystemCapError::NotAFile)));
    assert!(
        writer_opened
            .recv_timeout(std::time::Duration::from_millis(300))
            .is_err(),
        "the refusal opened the FIFO and woke its writer"
    );

    // Release the writer so the thread ends.
    let release = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&fifo)
        .expect("open the FIFO for reading");
    writer_opened
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the writer is released by a reader");
    writer.join().expect("writer thread ends");
    drop(release);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_directory_is_refused() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let folder = dir.join("folder.dat");
    std::fs::create_dir(&folder).expect("mkdir");

    let result = read(&cap, &folder);

    assert!(
        matches!(result, Err(FilesystemCapError::NotAFile)),
        "{result:?}"
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_symlink_that_resolves_to_a_fifo_or_directory_is_refused() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let fifo = dir.join("target-pipe.dat");
    make_fifo(&fifo);
    let folder = dir.join("target-folder.dat");
    std::fs::create_dir(&folder).expect("mkdir");
    symlink(&fifo, dir.join("link-pipe.dat")).expect("symlink");
    symlink(&folder, dir.join("link-folder.dat")).expect("symlink");

    let cap = std::sync::Arc::new(cap);

    for name in ["link-pipe.dat", "link-folder.dat"] {
        let path = dir.join(name);
        let cap = std::sync::Arc::clone(&cap);
        let result = answers_within(move || read(&cap, &path));
        assert!(
            matches!(result, Err(FilesystemCapError::NotAFile)),
            "{name}: {result:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_of_exactly_the_cap_is_read_and_one_byte_more_is_refused() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let at_cap = dir.join("at.dat");
    let over = dir.join("over.dat");
    std::fs::File::create(&at_cap)
        .expect("create")
        .set_len(MAX_FILE_READ_BYTES)
        .expect("extend");
    std::fs::File::create(&over)
        .expect("create")
        .set_len(MAX_FILE_READ_BYTES + 1)
        .expect("extend");

    let bytes = read(&cap, &at_cap).expect("a file at the cap");
    let refused = read(&cap, &over);

    assert_eq!(bytes.len() as u64, MAX_FILE_READ_BYTES);
    assert!(
        matches!(refused, Err(FilesystemCapError::TooLarge { limit }) if limit == MAX_FILE_READ_BYTES),
        "{refused:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn small_and_empty_files_are_read() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    std::fs::write(dir.join("small.dat"), b"hello").expect("write");
    std::fs::write(dir.join("empty.dat"), b"").expect("write");

    assert_eq!(read(&cap, &dir.join("small.dat")).expect("small"), b"hello");
    assert_eq!(read(&cap, &dir.join("empty.dat")).expect("empty"), b"");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_reaches_the_guest_as_its_own_case_without_the_path() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let folder = dir.join("folder.dat");
    std::fs::create_dir(&folder).expect("mkdir");
    let over = dir.join("over.dat");
    std::fs::File::create(&over)
        .expect("create")
        .set_len(MAX_FILE_READ_BYTES + 1)
        .expect("extend");

    let not_regular = read(&cap, &folder).expect_err("a directory");
    let too_large = read(&cap, &over).expect_err("over the cap");

    match (not_regular, too_large) {
        (FilesystemCapError::NotAFile, FilesystemCapError::TooLarge { limit }) => {
            assert_eq!(limit, MAX_FILE_READ_BYTES);
        }
        other => panic!("expected not-a-file and too-large, got {other:?}"),
    }
}

// ─── Readers that keep a file open ────────────────────────

fn open(cap: &FilesystemCap, path: &Path) -> Result<OpenedFile, FilesystemCapError> {
    cap.open_reader(path.to_str().expect("utf-8 path"), false)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reader_gives_the_size_the_time_and_any_range_of_its_file() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let file = dir.join("words.dat");
    std::fs::write(&file, b"0123456789").expect("write");

    let reader = open(&cap, &file).expect("opens");

    assert_eq!(reader.size(), 10);
    let now = torchsnap_base::time::now_unix_ms();
    assert!((now - 60_000..=now + 60_000).contains(&reader.modified_unix_ms()));
    assert_eq!(reader.read_at(2, 3).expect("reads"), b"234");
    assert_eq!(reader.read_at(8, 100).expect("reads"), b"89");
    assert_eq!(reader.read_at(10, 4).expect("reads"), b"");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reader_asked_for_more_than_a_read_may_return_is_refused_with_the_limit() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let file = dir.join("words.dat");
    std::fs::write(&file, b"abc").expect("write");
    let reader = open(&cap, &file).expect("opens");
    let most = u32::try_from(MAX_FILE_READ_BYTES).expect("the cap fits a u32");

    assert_eq!(reader.read_at(0, most).expect("exactly the cap"), b"abc");
    let refused = reader.read_at(0, most + 1);

    assert!(
        matches!(refused, Err(FilesystemCapError::TooLarge { limit }) if limit == MAX_FILE_READ_BYTES),
        "{refused:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_longer_than_a_whole_read_may_be_opened_and_read_in_parts() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let file = dir.join("big.dat");
    std::fs::File::create(&file)
        .expect("create")
        .set_len(MAX_FILE_READ_BYTES + 1)
        .expect("extend");

    let reader = open(&cap, &file).expect("a file past the whole-read cap opens");

    assert_eq!(reader.size(), MAX_FILE_READ_BYTES + 1);
    assert_eq!(reader.read_at(MAX_FILE_READ_BYTES, 10).expect("reads"), [0]);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_reader_keeps_reading_the_file_it_opened_after_a_rename_over_its_path() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let file = dir.join("words.dat");
    std::fs::write(&file, b"first version").expect("write");
    let reader = open(&cap, &file).expect("opens");
    let replacement = dir.join("words.dat.new");
    std::fs::write(&replacement, b"second").expect("write");

    std::fs::rename(&replacement, &file).expect("rename over");

    assert_eq!(reader.size(), 13);
    assert_eq!(reader.read_at(0, 100).expect("reads"), b"first version");
}

#[tokio::test(flavor = "multi_thread")]
async fn opening_follows_the_rules_of_a_whole_read() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let folder = dir.join("folder.dat");
    std::fs::create_dir(&folder).expect("mkdir");
    std::fs::write(tmp.path().join("outside.txt"), b"x").expect("write");

    assert!(matches!(
        open(&cap, &folder),
        Err(FilesystemCapError::NotAFile)
    ));
    assert!(matches!(
        open(&cap, &dir.join("missing.dat")),
        Err(FilesystemCapError::NotFound)
    ));
    assert!(matches!(
        open(&cap, &tmp.path().join("outside.txt")),
        Err(FilesystemCapError::Denied(_))
    ));
    assert!(matches!(
        cap.open_reader("relative.dat", false),
        Err(FilesystemCapError::InvalidPath(_))
    ));
    assert!(matches!(
        cap.open_reader(&format!("{}/../x.dat", dir.display()), false),
        Err(FilesystemCapError::InvalidPath(_))
    ));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_symlink_that_leaves_the_allowlist_is_refused_when_opening() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let outside = tmp.path().join("secret.txt");
    std::fs::write(&outside, b"secret").expect("write");
    symlink(&outside, dir.join("link.dat")).expect("symlink");

    let refused = open(&cap, &dir.join("link.dat"));

    assert!(
        matches!(refused, Err(FilesystemCapError::Denied(_))),
        "{refused:?}"
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_fifo_is_refused_when_opening_without_blocking() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let fifo = dir.join("pipe.dat");
    make_fifo(&fifo);

    let result = answers_within(move || open(&cap, &fifo).map(|_| ()));

    assert!(
        matches!(result, Err(FilesystemCapError::NotAFile)),
        "{result:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn at_most_eight_readers_are_open_at_a_time_and_a_closed_one_frees_its_place() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let file = dir.join("words.dat");
    std::fs::write(&file, b"x").expect("write");

    let mut open_readers: Vec<_> = (0..MAX_OPEN_READERS)
        .map(|_| open(&cap, &file).expect("a place is free"))
        .collect();
    let ninth = open(&cap, &file);

    assert!(
        matches!(ninth, Err(FilesystemCapError::TooManyOpen { limit }) if limit == MAX_OPEN_READERS),
        "{ninth:?}"
    );
    drop(open_readers.pop());
    open(&cap, &file).expect("the closed reader's place is free again");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_open_takes_no_place() {
    let tmp = TempDir::new().expect("tempdir");
    let (cap, dir) = cap_for_dat_files(&tmp);
    let file = dir.join("words.dat");
    std::fs::write(&file, b"x").expect("write");

    for _ in 0..MAX_OPEN_READERS * 2 {
        open(&cap, &dir.join("missing.dat")).expect_err("no such file");
    }

    let held: Vec<_> = (0..MAX_OPEN_READERS)
        .map(|_| open(&cap, &file).expect("every place is still free"))
        .collect();
    assert_eq!(held.len(), MAX_OPEN_READERS);
}

// ─── Torchsnap's own files ─────────────────────────────

/// A home folder with Torchsnap's own directories in it and a gadget that
/// may read all of the home folder.
struct HomeWithTorchsnap {
    home: PathBuf,
    own_dirs: Vec<OwnDir>,
    paths: GadgetPaths,
}

impl HomeWithTorchsnap {
    fn below(root: &Path) -> Self {
        let home = root.join("home");
        let data = home.join("data/app.torchsnap");
        let paths = GadgetPaths {
            platform: std::sync::Arc::new(PlatformPaths {
                home: home.clone(),
                xdg_config: home.join("config"),
                xdg_data: home.join("data"),
            }),
            gadget_data: data.join("gadget-home/the-gadget"),
            gadget_archive: data.join("gadgets/the-gadget.torchsnap"),
        };
        let own_dirs = vec![
            OwnDir::Data(data),
            OwnDir::Config(home.join("config/app.torchsnap")),
            OwnDir::Cache(home.join("cache/app.torchsnap")),
            OwnDir::Logs(home.join("state/app.torchsnap")),
        ];
        std::fs::create_dir_all(&home).expect("create the home folder");
        Self {
            home,
            own_dirs,
            paths,
        }
    }

    fn cap(&self) -> FilesystemCap {
        FilesystemCap::new(&["${home}/**".into()], &self.paths, &self.own_dirs).expect("compile")
    }

    /// Writes a file at `path` below the home folder.
    fn put(&self, path: impl AsRef<Path>) -> PathBuf {
        let file = self.home.join(path);
        std::fs::create_dir_all(file.parent().expect("a parent")).expect("create the folder");
        std::fs::write(&file, b"contents").expect("write the file");
        file
    }
}

const HISTORY: &str = "data/app.torchsnap/gadget-home/clipboard/sql/storage.sqlite3";

fn assert_kept_out(cap: &FilesystemCap, file: &Path) {
    let error = read(cap, file).expect_err("the file belongs to Torchsnap");
    assert_eq!(
        error.to_string(),
        "path not permitted: the path lies in Torchsnap's own files",
        "{}",
        file.display()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wide_pattern_reads_no_other_gadgets_database() {
    let tmp = TempDir::new().expect("tempdir");
    let torchsnap = HomeWithTorchsnap::below(tmp.path());
    let database = torchsnap.put(HISTORY);

    assert_kept_out(&torchsnap.cap(), &database);
}

#[tokio::test(flavor = "multi_thread")]
async fn opening_and_asking_about_an_own_file_is_refused_like_reading_it() {
    let tmp = TempDir::new().expect("tempdir");
    let torchsnap = HomeWithTorchsnap::below(tmp.path());
    let database = torchsnap.put(HISTORY);
    let cap = torchsnap.cap();
    let path = database.to_str().expect("UTF-8");

    let opened = open(&cap, &database);
    let metadata = cap.metadata(path);
    let exists = cap.file_exists(path);

    assert!(
        matches!(opened, Err(FilesystemCapError::Denied(_))),
        "{opened:?}"
    );
    assert!(
        matches!(metadata, Err(FilesystemCapError::Denied(_))),
        "{metadata:?}"
    );
    assert!(!exists);
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_cache_and_log_are_kept_out_too() {
    let tmp = TempDir::new().expect("tempdir");
    let torchsnap = HomeWithTorchsnap::below(tmp.path());
    let cap = torchsnap.cap();

    let read_anyway: Vec<_> = [
        "config/app.torchsnap/settings.json",
        "cache/app.torchsnap/icons/a.webp",
        "state/app.torchsnap/torchsnap.log",
    ]
    .into_iter()
    .filter(|own| read(&cap, &torchsnap.put(own)).is_ok())
    .collect();

    assert_eq!(read_anyway, Vec::<&str>::new());
}

/// The cap is built when the gadget loads, and a directory such as the
/// log's can appear after that.
#[tokio::test(flavor = "multi_thread")]
async fn an_own_directory_created_after_the_cap_is_kept_out() {
    let tmp = TempDir::new().expect("tempdir");
    let torchsnap = HomeWithTorchsnap::below(tmp.path());
    let cap = torchsnap.cap();

    let log = torchsnap.put("state/app.torchsnap/torchsnap.log");

    assert_kept_out(&cap, &log);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_symlink_leads_to_no_own_file() {
    let tmp = TempDir::new().expect("tempdir");
    let torchsnap = HomeWithTorchsnap::below(tmp.path());
    let database = torchsnap.put(HISTORY);
    let link = torchsnap.home.join("notes.txt");
    symlink(&database, &link).expect("symlink");

    assert_kept_out(&torchsnap.cap(), &link);
}

/// A data directory that is itself a link, as one moved to another volume.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_own_directory_behind_a_symlink_is_kept_out_under_both_names() {
    let tmp = TempDir::new().expect("tempdir");
    let torchsnap = HomeWithTorchsnap::below(tmp.path());
    let moved = torchsnap.put("volume/torchsnap/gadget-home/clipboard/sql/storage.sqlite3");
    std::fs::create_dir_all(torchsnap.home.join("data")).expect("mkdir");
    symlink(
        torchsnap.home.join("volume/torchsnap"),
        torchsnap.home.join("data/app.torchsnap"),
    )
    .expect("symlink");
    let cap = torchsnap.cap();

    assert_kept_out(&cap, &moved);
    assert_kept_out(&cap, &torchsnap.home.join(HISTORY));
}

/// A cache folder linked to a volume that is not mounted: the host cannot
/// tell which files would lie in it.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_own_directory_that_cannot_be_resolved_refuses_the_read() {
    let tmp = TempDir::new().expect("tempdir");
    let torchsnap = HomeWithTorchsnap::below(tmp.path());
    let file = torchsnap.put("notes.txt");
    std::fs::create_dir_all(torchsnap.home.join("cache")).expect("mkdir");
    symlink(
        torchsnap.home.join("not-mounted"),
        torchsnap.home.join("cache/app.torchsnap"),
    )
    .expect("symlink");

    assert_kept_out(&torchsnap.cap(), &file);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_gadget_reads_its_own_state_and_package() {
    let tmp = TempDir::new().expect("tempdir");
    let torchsnap = HomeWithTorchsnap::below(tmp.path());
    let state = torchsnap.put(torchsnap.paths.gadget_data.join("sql/storage.sqlite3"));
    let package = torchsnap.put(&torchsnap.paths.gadget_archive);
    let cap = torchsnap.cap();

    read(&cap, &state).expect("the gadget's own state");
    read(&cap, &package).expect("the gadget's own package");
}

/// A gadget without a package on disk has an empty path for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_gadget_without_a_package_on_disk_gets_no_further() {
    let tmp = TempDir::new().expect("tempdir");
    let mut torchsnap = HomeWithTorchsnap::below(tmp.path());
    torchsnap.paths.gadget_archive = PathBuf::new();
    let database = torchsnap.put(HISTORY);

    assert_kept_out(&torchsnap.cap(), &database);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_users_files_beside_the_own_directories_stay_readable() {
    let tmp = TempDir::new().expect("tempdir");
    let torchsnap = HomeWithTorchsnap::below(tmp.path());
    let cap = torchsnap.cap();

    for file in [
        "notes.txt",
        "data/app.torchsnap-notes/a.txt",
        "data/other/b.txt",
    ] {
        read(&cap, &torchsnap.put(file)).unwrap_or_else(|error| panic!("{file}: {error}"));
    }
}

/// The user's choice is the grant, for Torchsnap's log as for any file.
#[tokio::test(flavor = "multi_thread")]
async fn a_picked_own_file_opens() {
    let tmp = TempDir::new().expect("tempdir");
    let torchsnap = HomeWithTorchsnap::below(tmp.path());
    let log = torchsnap.put("state/app.torchsnap/torchsnap.log");

    torchsnap.cap().open_picked(&log).expect("the picked file");
}
