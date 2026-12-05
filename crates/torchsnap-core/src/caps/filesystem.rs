// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// FilesystemCap
//
// Read-only filesystem access capability. The gadget declares
// an allowlist of path patterns under `[permissions.filesystem]` in
// its manifest; the bridge expands `${...}` substitution
// variables, canonicalizes the static portion of each pattern,
// compiles them into a `GlobSet`, and passes the raw patterns
// to `FilesystemCap::new`.
//
// At runtime, `read_file` / `file_exists` / `metadata`
// canonicalize the request path and match the real path
// against the GlobSet. A pattern allows a request only if
// both have been resolved through symlinks; this is what
// makes "follow symlinks" safe, since a symlink inside an
// allowed location pointing outside the allow set is rejected
// after canonicalization.
//
// `std::fs::read` / `std::fs::canonicalize` block the OS
// thread, so the public methods wrap the I/O in
// `tokio::task::block_in_place` to keep other guest tasks
// runnable while one gadget is reading.
// =========================================================

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::Context as _;
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

use crate::paths::PathResolver;
use crate::wasm::manifest::PermissionError;

// =========================================================
// Error type
// =========================================================

/// Filesystem capability error. Mirrors the WIT `fs-error`
/// variants 1:1; the WASM bridge layer provides `From` impls
/// for the WIT type.
#[derive(Debug, thiserror::Error)]
pub enum FilesystemError {
    #[error("path not permitted: {0}")]
    PermissionDenied(String),
    #[error("invalid path: {0}")]
    InvalidPath(String),
    #[error("not found")]
    NotFound,
    #[error("io error")]
    Io(#[source] std::io::Error),
}

// =========================================================
// FileMetadata
// =========================================================

/// Metadata for a single file, returned by
/// `FilesystemCap::metadata`.
#[derive(Debug)]
pub struct FileMetadata {
    pub size: u64,
    pub modified_unix_ms: u64,
    pub is_symlink: bool,
}

// =========================================================
// FilesystemPermissions
// =========================================================

/// Permission configuration for constructing a `FilesystemCap`.
pub struct FilesystemPermissions {
    pub read_patterns: Vec<String>,
}

// =========================================================
// FsAllowlist (internal)
// =========================================================

/// Compiled fs allowlist for a single gadget instance.
///
/// `globset` is the matcher built from each pattern;
/// `canonical_patterns` is the human-readable form retained
/// only for diagnostics (e.g. logging which patterns a denied
/// request was checked against).
#[derive(Debug)]
struct FsAllowlist {
    globset: GlobSet,
    #[allow(dead_code)]
    canonical_patterns: Vec<String>,
}

// =========================================================
// FilesystemCap
// =========================================================

pub struct FilesystemCap {
    allowlist: FsAllowlist,
}

impl FilesystemCap {
    /// Compile manifest `[permissions.filesystem] read = [...]`
    /// patterns into a capability. Each pattern is substituted
    /// via the resolver, canonicalized, and compiled into a
    /// `GlobSet`.
    pub fn new(patterns: &[String], resolver: &impl PathResolver) -> anyhow::Result<Self> {
        let allowlist = compile_fs_patterns(patterns, resolver)?;
        Ok(Self { allowlist })
    }

    /// Read the contents of `path` if it passes validation
    /// and the allowlist gate.
    pub fn read_file(&self, path: &str) -> Result<Vec<u8>, FilesystemError> {
        tokio::task::block_in_place(|| {
            let canonical = resolve_request(&self.allowlist, path)?;
            std::fs::read(&canonical).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => FilesystemError::NotFound,
                _ => FilesystemError::Io(e),
            })
        })
    }

    /// Check whether `path` exists and is permitted by the
    /// allowlist. Returns `false` for paths that fail
    /// validation, are not found, or are outside the
    /// allowlist.
    pub fn file_exists(&self, path: &str) -> bool {
        tokio::task::block_in_place(|| resolve_request(&self.allowlist, path).is_ok())
    }

    /// Return metadata for `path` if it passes validation
    /// and the allowlist gate.
    pub fn metadata(&self, path: &str) -> Result<FileMetadata, FilesystemError> {
        tokio::task::block_in_place(|| {
            let is_symlink = std::fs::symlink_metadata(path)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);

            let canonical = resolve_request(&self.allowlist, path)?;
            let meta = std::fs::metadata(&canonical).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => FilesystemError::NotFound,
                _ => FilesystemError::Io(e),
            })?;

            let modified_unix_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);

            Ok(FileMetadata {
                size: meta.len(),
                modified_unix_ms,
                is_symlink,
            })
        })
    }
}

// =========================================================
// Internal helpers
// =========================================================

/// Compile a manifest's `read = [...]` patterns into a
/// `FsAllowlist`. Called by `FilesystemCap::new`.
///
/// For each pattern:
/// 1. Substitute `${...}` tokens via the resolver.
/// 2. Canonicalize the static prefix (everything up to the
///    first glob metacharacter), walking up through
///    non-existent components until an existing ancestor is
///    found. This resolves OS-level symlinks like macOS's
///    `/var → /private/var` so runtime canonicalize results
///    match patterns the manifest spelled with `/var`.
/// 3. Re-prepend the canonicalized prefix to the glob suffix.
/// 4. Compile with `literal_separator(true)` so `*` does not
///    cross `/`.
///
/// Patterns with traversal segments (`..`, `.`) or
/// unsupported glob metacharacters are rejected by the
/// manifest validator before this point — see
/// `validate_fs_pattern` in `manifest.rs`.
fn compile_fs_patterns(
    patterns: &[String],
    resolver: &impl PathResolver,
) -> anyhow::Result<FsAllowlist> {
    let mut builder = GlobSetBuilder::new();
    let mut canonical_patterns = Vec::with_capacity(patterns.len());

    for pattern in patterns {
        let substituted = resolver.substitute_variables(pattern).map_err(|source| {
            PermissionError::PatternSubstitutionFailed {
                pattern: pattern.clone(),
                source,
            }
        })?;

        // Reject unsupported glob shapes against the
        // post-substitution form so the check sees the actual
        // characters the GlobSet would compile, with no
        // `${...}` tokens to work around.
        if let Some(ch) = substituted
            .chars()
            .find(|c| matches!(c, '?' | '[' | ']' | '{' | '}'))
        {
            return Err(PermissionError::UnsupportedGlobCharacter {
                pattern: pattern.clone(),
                character: ch,
            }
            .into());
        }

        // Escaping stays off so that `${home}/.ss\h/**` cannot reach `.ssh`:
        // the install review decides from the text of a pattern which
        // files it can match, and it reads a backslash as an ordinary
        // character. On Windows globset reads a backslash as a separator
        // either way.
        let canonical = canonicalize_pattern(&substituted);
        let glob = GlobBuilder::new(&canonical)
            .literal_separator(true)
            .backslash_escape(false)
            .build()
            .map_err(|source| PermissionError::PatternNotAGlob {
                pattern: pattern.clone(),
                resolved: canonical.clone(),
                source,
            })?;
        builder.add(glob);
        canonical_patterns.push(canonical);
    }

    let globset = builder
        .build()
        .context("assemble the `[permissions.filesystem]` glob set")?;

    Ok(FsAllowlist {
        globset,
        canonical_patterns,
    })
}

/// Canonicalize the static prefix of `pattern` so the result
/// reflects real OS paths (resolving symlinks like macOS's
/// `/var → /private/var`). Glob metacharacters in the suffix
/// are preserved verbatim.
///
/// If the pattern's deepest existing ancestor cannot be
/// canonicalized (filesystem error, weird permissions), the
/// original pattern is returned unchanged — better to compile
/// a possibly-non-matching glob than to fail manifest load on
/// a transient filesystem state.
fn canonicalize_pattern(pattern: &str) -> String {
    // Split at the deepest path separator before any glob
    // metacharacter. The slash stays with the glob suffix so
    // re-joining doesn't have to insert one back.
    let glob_meta_at = pattern.find(['*', '?', '[', ']', '{', '}']);
    let static_end = match glob_meta_at {
        None => pattern.len(),
        Some(meta) => match pattern[..meta].rfind('/') {
            Some(0) => 1, // pattern like `/*.txt`: keep the root
            Some(slash) => slash,
            None => return pattern.to_string(),
        },
    };
    let (static_part, glob_part) = pattern.split_at(static_end);

    if static_part.is_empty() {
        return pattern.to_string();
    }

    // Walk up from the static portion until we hit an
    // existing ancestor. Components stripped along the way
    // accumulate as the suffix to re-attach after canonicalization.
    let static_path = PathBuf::from(static_part);
    let mut existing = static_path.as_path();
    let mut suffix_components: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            return pattern.to_string();
        };
        suffix_components.push(name.to_os_string());
        let Some(parent) = existing.parent() else {
            return pattern.to_string();
        };
        if parent == existing {
            return pattern.to_string();
        }
        existing = parent;
    }

    let Ok(canonical) = std::fs::canonicalize(existing) else {
        return pattern.to_string();
    };

    let mut resolved = canonical;
    for component in suffix_components.iter().rev() {
        resolved.push(component);
    }

    format!("{}{}", resolved.display(), glob_part)
}

/// Reject syntactically invalid request paths. The fs API
/// requires absolute, canonical-shape paths from gadgets —
/// `..` / `.` / `//` segments are refused before any I/O.
fn validate_request_path(path: &str) -> Result<(), FilesystemError> {
    if path.is_empty() {
        return Err(FilesystemError::InvalidPath("empty".into()));
    }
    if path.contains('\0') {
        return Err(FilesystemError::InvalidPath("contains NUL".into()));
    }
    if !Path::new(path).is_absolute() {
        return Err(FilesystemError::InvalidPath("must be absolute".into()));
    }
    if path.contains("//") {
        return Err(FilesystemError::InvalidPath("contains `//` segment".into()));
    }
    for segment in path.split('/') {
        if segment == ".." || segment == "." {
            return Err(FilesystemError::InvalidPath(format!(
                "contains `{segment}` traversal segment"
            )));
        }
    }
    Ok(())
}

/// Validate a request path and resolve it through the
/// allowlist gate. Returns the canonicalized real path on
/// success; the variant returned on failure tells the caller
/// whether to surface `not-found`, `permission-denied`, etc.
fn resolve_request(allowlist: &FsAllowlist, path: &str) -> Result<PathBuf, FilesystemError> {
    validate_request_path(path)?;

    let canonical = match std::fs::canonicalize(path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(FilesystemError::NotFound);
        }
        Err(e) => return Err(FilesystemError::Io(e)),
    };

    if !allowlist.globset.is_match(&canonical) {
        // The message names no path: the one a gadget asked for can come from
        // what a person typed, and the text reaches the log file.
        return Err(FilesystemError::PermissionDenied(
            "the path is outside the paths the gadget may use".into(),
        ));
    }

    Ok(canonical)
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;
    // Creating a symlink needs a privilege on Windows, so the tests that
    // build one run on unix only.
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    use crate::paths::{GadgetPaths, PlatformPaths};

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

    // ─── FilesystemPermissions ─────────────────────────────

    #[test]
    fn filesystem_permissions_stores_patterns() {
        let perms = FilesystemPermissions {
            read_patterns: vec!["${xdg-config}/*.txt".into(), "/etc/hosts".into()],
        };
        assert_eq!(perms.read_patterns.len(), 2);
    }

    #[test]
    fn filesystem_permissions_empty_patterns() {
        let perms = FilesystemPermissions {
            read_patterns: vec![],
        };
        assert!(perms.read_patterns.is_empty());
    }

    // ─── validate_request_path ─────────────────────────────

    #[test]
    fn validate_request_path_accepts_clean_absolute() {
        validate_request_path("/etc/hosts").expect("clean absolute");
    }

    #[test]
    fn validate_request_path_rejects_empty() {
        match validate_request_path("") {
            Err(FilesystemError::InvalidPath(_)) => {}
            other => panic!("expected InvalidPath, got {other:?}"),
        }
    }

    #[test]
    fn validate_request_path_rejects_relative() {
        match validate_request_path("etc/hosts") {
            Err(FilesystemError::InvalidPath(_)) => {}
            other => panic!("expected InvalidPath, got {other:?}"),
        }
    }

    #[test]
    fn validate_request_path_rejects_traversal() {
        for bad in ["/foo/../bar", "/foo/./bar", "/.."] {
            match validate_request_path(bad) {
                Err(FilesystemError::InvalidPath(_)) => {}
                other => panic!("{bad}: expected InvalidPath, got {other:?}"),
            }
        }
    }

    #[test]
    fn validate_request_path_rejects_double_slash() {
        match validate_request_path("/foo//bar") {
            Err(FilesystemError::InvalidPath(_)) => {}
            other => panic!("expected InvalidPath, got {other:?}"),
        }
    }

    #[test]
    fn validate_request_path_rejects_nul_byte() {
        match validate_request_path("/foo\0bar") {
            Err(FilesystemError::InvalidPath(_)) => {}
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
            Err(FilesystemError::PermissionDenied(_)) => false,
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
        use crate::gadget_install::permission_groups::{Platform, is_for_other_system};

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
            crate::error::find_source::<PermissionError>(&*err),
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

        let allowlist =
            compile_fs_patterns(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");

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

        let allowlist =
            compile_fs_patterns(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");

        match resolve_request(&allowlist, outside.to_str().unwrap()) {
            Err(FilesystemError::PermissionDenied(_)) => {}
            other => panic!("expected PermissionDenied, got {other:?}"),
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
        let allowlist =
            compile_fs_patterns(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");

        let error = resolve_request(&allowlist, outside.to_str().unwrap()).expect_err("denied");

        assert!(!error.to_string().contains("SECRET"), "{error}");
    }

    #[test]
    fn resolve_request_returns_not_found_for_missing_path() {
        let tmp = TempDir::new().expect("tempdir");
        let ctx = ctx_for(&tmp);
        std::fs::create_dir_all(&ctx.platform.xdg_config).expect("mkdir");
        let allowlist =
            compile_fs_patterns(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");

        let missing = ctx.platform.xdg_config.join("missing.txt");
        match resolve_request(&allowlist, missing.to_str().unwrap()) {
            Err(FilesystemError::NotFound) => {}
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

        let allowlist =
            compile_fs_patterns(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");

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

        let allowlist =
            compile_fs_patterns(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");

        match resolve_request(&allowlist, link.to_str().unwrap()) {
            Err(FilesystemError::PermissionDenied(_)) => {}
            other => panic!("expected PermissionDenied (symlink escape), got {other:?}"),
        }
    }

    #[test]
    fn resolve_request_rejects_traversal_in_request() {
        let tmp = TempDir::new().expect("tempdir");
        let ctx = ctx_for(&tmp);
        let allowlist =
            compile_fs_patterns(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");

        match resolve_request(&allowlist, "/etc/../etc/hosts") {
            Err(FilesystemError::InvalidPath(_)) => {}
            other => panic!("expected InvalidPath, got {other:?}"),
        }
    }

    // ─── FilesystemCap construction ────────────────────────

    #[test]
    fn new_compiles_patterns() {
        let tmp = TempDir::new().expect("tempdir");
        let ctx = ctx_for(&tmp);
        std::fs::create_dir_all(&ctx.platform.xdg_config).expect("mkdir xdg-config");

        let cap = FilesystemCap::new(&["${xdg-config}/*.txt".into()], &ctx)
            .expect("construction succeeds");
        assert!(!cap.allowlist.canonical_patterns.is_empty());
    }

    // ─── What a gadget sees, and what the host keeps ─────────

    /// A cap that allows `*.txt` under the config directory, and a
    /// directory named `folder.txt` there: allowed by the gate, but not
    /// readable as a file.
    fn cap_with_a_directory_named_like_a_file(tmp: &TempDir) -> (FilesystemCap, PathBuf) {
        let ctx = ctx_for(tmp);
        let folder = ctx.platform.xdg_config.join("folder.txt");
        std::fs::create_dir_all(&folder).expect("mkdir folder");
        let cap = FilesystemCap::new(&["${xdg-config}/*.txt".into()], &ctx).expect("compile");
        (cap, folder)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_io_failure_reaches_the_guest_as_the_os_message() {
        use crate::wasm::bindings::torchsnap::gadget::filesystem::FsError as Wit;

        let tmp = TempDir::new().expect("tempdir");
        let (cap, folder) = cap_with_a_directory_named_like_a_file(&tmp);

        let error = cap
            .read_file(folder.to_str().expect("utf-8 path"))
            .expect_err("a directory is not a file");

        match Wit::from(error) {
            Wit::Io(message) => assert_eq!(message, "Is a directory (os error 21)"),
            other => panic!("expected Io, got {other:?}"),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_io_failure_keeps_the_io_error_as_its_source() {
        let tmp = TempDir::new().expect("tempdir");
        let (cap, folder) = cap_with_a_directory_named_like_a_file(&tmp);

        let error = cap
            .read_file(folder.to_str().expect("utf-8 path"))
            .expect_err("a directory is not a file");

        let io = crate::error::find_source::<std::io::Error>(&error)
            .unwrap_or_else(|| panic!("{error:?} has no io::Error among its sources"));
        assert_eq!(io.raw_os_error(), Some(21));
    }
}
