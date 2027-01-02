// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::super::test_support::*;
use super::*;

// ─── timeout / output clamp arithmetic ────────────────

const NO_RULE_BOUNDS: argv_matcher::RuleBounds = argv_matcher::RuleBounds {
    timeout_ms_max: None,
    max_output_bytes: None,
    max_stdin_bytes: None,
};

#[test]
fn timeout_clamps_to_30_minutes() {
    assert_eq!(
        resolve_timeout_ms(Some(999_999_999), &NO_RULE_BOUNDS),
        1_800_000
    );
    assert_eq!(MAX_COMMAND_TIMEOUT_MS, 1_800_000);
}

#[test]
fn timeout_default_when_none() {
    assert_eq!(
        resolve_timeout_ms(None, &NO_RULE_BOUNDS),
        DEFAULT_COMMAND_TIMEOUT_MS
    );
}

#[test]
fn timeout_passes_through_in_range_value() {
    assert_eq!(resolve_timeout_ms(Some(5_000), &NO_RULE_BOUNDS), 5_000);
}

#[test]
fn a_rules_timeout_ceiling_clamps_the_guest_and_the_default() {
    let rule = argv_matcher::RuleBounds {
        timeout_ms_max: Some(5_000),
        ..NO_RULE_BOUNDS
    };
    assert_eq!(resolve_timeout_ms(Some(60_000), &rule), 5_000);
    assert_eq!(resolve_timeout_ms(None, &rule), 5_000);
    assert_eq!(resolve_timeout_ms(Some(1_000), &rule), 1_000);
}

#[test]
fn a_rules_timeout_ceiling_above_the_host_maximum_leaves_the_host_maximum() {
    let rule = argv_matcher::RuleBounds {
        timeout_ms_max: Some(u32::MAX),
        ..NO_RULE_BOUNDS
    };
    assert_eq!(
        resolve_timeout_ms(Some(u32::MAX), &rule),
        MAX_COMMAND_TIMEOUT_MS
    );
}

#[test]
fn the_timeout_ceiling_is_the_rules_bound_cut_to_the_host_maximum() {
    assert_eq!(timeout_ceiling_ms(None), MAX_COMMAND_TIMEOUT_MS);
    assert_eq!(timeout_ceiling_ms(Some(5_000)), 5_000);
    assert_eq!(
        timeout_ceiling_ms(Some(MAX_COMMAND_TIMEOUT_MS as u32)),
        MAX_COMMAND_TIMEOUT_MS
    );
    assert_eq!(timeout_ceiling_ms(Some(u32::MAX)), MAX_COMMAND_TIMEOUT_MS);
}

#[test]
fn the_output_ceiling_is_the_rules_bound_cut_to_the_host_maximum() {
    assert_eq!(output_ceiling_bytes(None), MAX_COMMAND_OUTPUT_BYTES);
    assert_eq!(output_ceiling_bytes(Some(1024)), 1024);
    assert_eq!(
        output_ceiling_bytes(Some(MAX_COMMAND_OUTPUT_BYTES)),
        MAX_COMMAND_OUTPUT_BYTES
    );
    assert_eq!(
        output_ceiling_bytes(Some(u64::MAX)),
        MAX_COMMAND_OUTPUT_BYTES
    );
}

#[test]
fn output_bytes_clamps_to_max() {
    assert_eq!(
        resolve_max_output_bytes(Some(u64::MAX), &NO_RULE_BOUNDS),
        MAX_COMMAND_OUTPUT_BYTES
    );
}

#[test]
fn output_bytes_default_when_none() {
    assert_eq!(
        resolve_max_output_bytes(None, &NO_RULE_BOUNDS),
        DEFAULT_COMMAND_OUTPUT_BYTES
    );
}

#[test]
fn output_bytes_passes_through_in_range_value() {
    assert_eq!(resolve_max_output_bytes(Some(1024), &NO_RULE_BOUNDS), 1024);
}

#[test]
fn a_rules_output_ceiling_clamps_the_guest_and_the_default() {
    let rule = argv_matcher::RuleBounds {
        max_output_bytes: Some(1024),
        ..NO_RULE_BOUNDS
    };
    assert_eq!(resolve_max_output_bytes(Some(1024 * 1024), &rule), 1024);
    assert_eq!(resolve_max_output_bytes(None, &rule), 1024);
}

/// Stdin cannot be cut without changing what the command reads, so a
/// call over the rule's ceiling is refused.
#[test]
fn stdin_over_the_rules_ceiling_is_refused() {
    let cap = CommandCap::from_compiled_rules(
        vec![CompiledCommandRule {
            binary: "/bin/cat".into(),
            argv: vec![],
            cwd: None,
            env: vec![],
            bounds: argv_matcher::RuleBounds {
                max_stdin_bytes: Some(4),
                ..NO_RULE_BOUNDS
            },
        }],
        PathBuf::from("/tmp/test"),
    );
    let prepared = cap.prepare(
        "/bin/cat",
        CommandOptions {
            args: vec![],
            cwd: None,
            env: vec![],
            stdin: Some(b"12345".to_vec()),
            timeout_ms: None,
            max_output_bytes: None,
        },
    );
    let Err(error) = prepared else {
        panic!("expected Denied, the call was let through");
    };
    match error {
        CommandCapError::Denied { message, .. } => {
            assert!(message.contains("max-stdin-bytes"), "{message}");
        }
        other => panic!("expected Denied, got {other:?}"),
    }
}

// ─── permission denied ────────────────────────────────

#[test]
fn run_with_empty_rules_returns_denied() {
    let cap = CommandCap::from_compiled_rules(vec![], PathBuf::from("/tmp/test"));
    let result = cap.run(
        "/bin/echo",
        CommandOptions {
            args: vec!["hello".into()],
            cwd: None,
            env: vec![],
            stdin: None,
            timeout_ms: None,
            max_output_bytes: None,
        },
    );
    match result {
        Err(CommandCapError::Denied { message, .. }) => {
            assert!(message.contains("/bin/echo"));
        }
        other => panic!("expected Denied, got {other:?}"),
    }
}

// ─── default working directory ────────────────────────

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn default_cwd_is_outside_the_gadget_data_dir() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = spawning_cap(root.path());

    let cwd = stdout_line(&cap.run("/bin/pwd", options(&[])).expect("pwd runs"));

    let data = gadget_paths(root.path(), "spawner").gadget_data;
    std::fs::create_dir_all(&data).expect("data dir");
    let data = data.canonicalize().expect("canonical data dir");
    assert!(
        !std::path::Path::new(&cwd).starts_with(&data),
        "the default cwd `{cwd}` lies in the gadget's data directory"
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn each_spawn_gets_its_own_cwd() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = spawning_cap(root.path());

    let first = stdout_line(&cap.run("/bin/pwd", options(&[])).expect("pwd runs"));
    let second = stdout_line(&cap.run("/bin/pwd", options(&[])).expect("pwd runs"));

    assert_ne!(first, second, "two spawns shared the cwd `{first}`");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn default_cwd_is_removed_after_the_run() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = spawning_cap(root.path());

    let cwd = stdout_line(&cap.run("/bin/pwd", options(&[])).expect("pwd runs"));

    assert!(
        !std::path::Path::new(&cwd).exists(),
        "the default cwd `{cwd}` outlived the run"
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn no_exec_cwd_is_created_in_the_gadget_data_dir() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = spawning_cap(root.path());

    cap.run("/bin/pwd", options(&[])).expect("pwd runs");

    let data = gadget_paths(root.path(), "spawner").gadget_data;
    assert!(
        !data.join("exec-cwd").exists(),
        "a run created `exec-cwd/` in the gadget's data directory"
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn default_cwd_is_empty() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = spawning_cap(root.path());
    cap.run("/bin/sh", options(&["-c", "touch left-behind"]))
        .expect("sh runs");

    let listing = cap.run("/bin/ls", options(&["-A"])).expect("ls runs");

    assert_eq!(stdout_line(&listing), "", "the default cwd is not empty");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn spawn_dirs_are_removed_after_a_timeout() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let (cap, base) = cap_with_spawn_base(root.path());
    let mut opts = options(&["-c", "sleep 5"]);
    opts.timeout_ms = Some(150);

    let result = cap.run("/bin/sh", opts);

    assert!(
        matches!(result, Err(CommandCapError::TimedOut)),
        "{result:?}"
    );
    assert_eq!(entries(&base), Vec::<String>::new());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn spawn_dirs_are_removed_after_too_much_output() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let (cap, base) = cap_with_spawn_base(root.path());
    let mut opts = options(&["-c", "head -c 1024 /dev/zero"]);
    opts.max_output_bytes = Some(64);

    let result = cap.run("/bin/sh", opts);

    assert!(
        matches!(result, Err(CommandCapError::OutputTooLarge(..))),
        "{result:?}"
    );
    assert_eq!(entries(&base), Vec::<String>::new());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn spawn_dirs_are_removed_after_a_failed_spawn() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let base = root.path().join("spawn-base");
    std::fs::create_dir_all(&base).expect("spawn base");
    let missing = root.path().join("no-such-program");
    let cap = CommandCap::from_compiled_rules(
        vec![CompiledCommandRule {
            binary: missing.to_string_lossy().into_owned(),
            argv: vec![],
            cwd: None,
            env: vec![],
            bounds: Default::default(),
        }],
        gadget_paths(root.path(), "spawner").gadget_data,
    )
    .with_spawn_base(base.clone());

    let result = cap.run(&missing.to_string_lossy(), options(&[]));

    assert!(
        matches!(result, Err(CommandCapError::SpawnFailed { .. })),
        "{result:?}"
    );
    assert_eq!(entries(&base), Vec::<String>::new());
}

// ─── openers behind another name ──────────────────────

/// A program `dir/name` that creates `marker` when it runs.
#[cfg(unix)]
fn marker_program(dir: &std::path::Path, name: &str, marker: &std::path::Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    std::fs::create_dir_all(dir).expect("program dir");
    let program = dir.join(name);
    std::fs::write(
        &program,
        format!("#!/bin/sh\n/usr/bin/touch '{}'\n", marker.display()),
    )
    .expect("write the program");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
        .expect("make the program executable");
    program
}

/// A cap with one rule that grants `binary` without arguments, whose
/// children get `search_path` as their `PATH`.
#[cfg(unix)]
fn cap_granting(root: &std::path::Path, binary: &str, search_path: &str) -> CommandCap {
    CommandCap::from_compiled_rules(
        vec![CompiledCommandRule {
            binary: binary.to_owned(),
            argv: vec![],
            cwd: None,
            env: vec![],
            bounds: Default::default(),
        }],
        gadget_paths(root, "spawner").gadget_data,
    )
    .with_search_path(search_path)
}

/// An opener hands its argument to any registered application, so a
/// link that gives one an innocent name is refused like the opener.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_symlink_to_an_opener_under_another_name_is_denied() {
    for opener in ["open", "xdg-open", "Start"] {
        let root = tempfile::TempDir::new().expect("tempdir");
        let marker = root.path().join("ran");
        let target = marker_program(&root.path().join("bin"), opener, &marker);
        let launcher = root.path().join("launcher");
        std::os::unix::fs::symlink(&target, &launcher).expect("link the opener");
        let binary = launcher.to_string_lossy().into_owned();

        let result = cap_granting(root.path(), &binary, &macos_profile().search_path)
            .run(&binary, options(&[]));

        match result {
            Err(CommandCapError::Denied { message, .. }) => {
                assert!(message.contains("opener"), "{opener}: {message}");
            }
            other => panic!("{opener}: expected Denied, got {other:?}"),
        }
        assert!(!marker.exists(), "{opener}: the opener ran");
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_bare_name_that_the_path_resolves_to_an_opener_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let marker = root.path().join("ran");
    let target = marker_program(&root.path().join("bin"), "xdg-open", &marker);
    let search_dir = root.path().join("search");
    std::fs::create_dir_all(&search_dir).expect("search dir");
    std::os::unix::fs::symlink(&target, search_dir.join("launcher")).expect("link the opener");

    let result = cap_granting(root.path(), "launcher", &search_dir.to_string_lossy())
        .run("launcher", options(&[]));

    match result {
        Err(CommandCapError::Denied { message, .. }) => {
            assert!(message.contains("opener"), "{message}");
        }
        other => panic!("expected Denied, got {other:?}"),
    }
    assert!(!marker.exists(), "the opener ran");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_symlink_to_a_program_that_is_no_opener_runs() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let marker = root.path().join("ran");
    let target = marker_program(&root.path().join("bin"), "opener-tool", &marker);
    let runner = root.path().join("runner");
    std::os::unix::fs::symlink(&target, &runner).expect("link the program");
    let binary = runner.to_string_lossy().into_owned();

    cap_granting(root.path(), &binary, &macos_profile().search_path)
        .run(&binary, options(&[]))
        .expect("the program runs");

    assert!(marker.exists(), "the program did not run");
}

// ─── the program that runs is the program checked ─────

/// A link pointed at an opener between the check and the start does not
/// change what runs.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_link_changed_after_the_check_does_not_change_the_program_that_runs() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let tool_ran = root.path().join("tool.ran");
    let open_ran = root.path().join("open.ran");
    let tool = marker_program(&root.path().join("bin"), "tool", &tool_ran);
    let opener = marker_program(&root.path().join("bin"), "open", &open_ran);
    let link = root.path().join("launcher");
    std::os::unix::fs::symlink(&tool, &link).expect("link the tool");
    let binary = link.to_string_lossy().into_owned();
    let cap = cap_granting(root.path(), &binary, &macos_profile().search_path);

    let (run, _kill) = cap
        .start(&binary, options(&[]))
        .expect("a link to the tool passes the check");
    std::fs::remove_file(&link).expect("unlink");
    std::os::unix::fs::symlink(&opener, &link).expect("link the opener");
    run.await.expect("the checked program runs");

    assert!(tool_ran.exists(), "the checked program did not run");
    assert!(!open_ran.exists(), "the opener ran");
}

/// A program reads the name it was started by from `argv[0]`, so a link
/// keeps working as the rule's name.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_program_started_through_a_link_sees_the_rule_name_as_argv0() {
    use argv_matcher::CompiledArgvConstraint as C;
    let root = tempfile::TempDir::new().expect("tempdir");
    let link = root.path().join("launcher");
    std::os::unix::fs::symlink("/bin/bash", &link).expect("link bash");
    let binary = link.to_string_lossy().into_owned();
    let cap = CommandCap::from_compiled_rules(
        vec![CompiledCommandRule {
            binary: binary.clone(),
            argv: vec![C::Literal("-c".into()), C::AnyString],
            cwd: None,
            env: vec![],
            bounds: Default::default(),
        }],
        gadget_paths(root.path(), "spawner").gadget_data,
    );

    let result = cap
        .run(&binary, options(&["-c", r#"printf %s "$0""#]))
        .expect("bash runs");

    assert_eq!(String::from_utf8_lossy(&result.stdout), binary);
}

/// A program that is missing at the check fails the call even when it
/// appears before the start, so nothing unchecked runs.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_program_missing_at_the_check_does_not_run_when_it_appears_later() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let search_dir = root.path().join("search");
    std::fs::create_dir_all(&search_dir).expect("search dir");
    let bare = ("late-tool".to_owned(), "late-tool", search_dir.clone());
    let absolute = (
        root.path().join("late").to_string_lossy().into_owned(),
        "late",
        root.path().to_path_buf(),
    );

    for (binary, name, dir) in [bare, absolute] {
        let marker = root.path().join(format!("{name}.ran"));
        let cap = cap_granting(root.path(), &binary, &search_dir.to_string_lossy());
        let (run, _kill) = cap
            .start(&binary, options(&[]))
            .expect("a missing program is no refusal");
        marker_program(&dir, name, &marker);

        let error = run.await.expect_err("the program was missing at the check");

        assert!(
            matches!(error, CommandCapError::SpawnFailed { .. }),
            "{binary}: {error:?}"
        );
        assert_eq!(
            error.guest_message(),
            format!("spawn `{binary}`: No such file or directory (os error 2)")
        );
        assert!(!marker.exists(), "{binary}: the late program ran");
    }
}

/// A refusal of the arguments comes before a missing program, so a call
/// the rule denies cannot tell which programs exist.
#[tokio::test(flavor = "multi_thread")]
async fn a_denied_argument_with_a_missing_program_is_denied_not_reported_missing() {
    use argv_matcher::CompiledArgvConstraint as C;
    let root = tempfile::TempDir::new().expect("tempdir");
    let app_data = app_data(root.path());
    let missing = root.path().join("no-such-program");
    let binary = missing.to_string_lossy().into_owned();
    let cap = CommandCap::from_compiled_rules(
        vec![CompiledCommandRule {
            binary: binary.clone(),
            argv: vec![C::PathUnder(root.path().to_path_buf())],
            cwd: None,
            env: vec![],
            bounds: Default::default(),
        }],
        gadget_paths(root.path(), "w").gadget_data,
    );
    let inside_app_data = app_data.join("gadget-home/w/sql").display().to_string();

    assert_denied(cap.run(&binary, options(&[&inside_app_data])));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn spawn_dirs_with_read_only_subdirectories_are_removed() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let (cap, base) = cap_with_spawn_base(root.path());

    let result = cap
        .run(
            "/bin/sh",
            options(&[
                "-c",
                "mkdir -p a/b && touch a/b/f && chmod 555 a/b a && chmod 000 a",
            ]),
        )
        .expect("sh runs");

    assert_eq!(
        result.exit_code,
        Some(0),
        "{:?}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(entries(&base), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn denied_call_creates_no_spawn_dir() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let (cap, base) = cap_with_spawn_base(root.path());
    let mut guest_cwd = options(&[]);
    guest_cwd.cwd = Some(root.path().to_string_lossy().into_owned());
    let mut undeclared_env = options(&[]);
    undeclared_env.env = vec![("GIT_DIR".into(), "x".into())];
    let denials = [
        ("argv no rule accepts", options(&["unexpected-argument"])),
        ("cwd without a rule cwd", guest_cwd),
        ("env not declared", undeclared_env),
    ];

    for (case, opts) in denials {
        let result = cap.run("/bin/pwd", opts);

        assert!(
            matches!(result, Err(CommandCapError::Denied { .. })),
            "{case}: {result:?}"
        );
        assert_eq!(entries(&base), Vec::<String>::new(), "{case}");
    }
}

/// The child's environment as `/usr/bin/env` prints it, which adds
/// nothing of its own (a shell would add `PWD`, `SHLVL` and `_`).
#[cfg(unix)]
fn child_env(cap: &CommandCap) -> Vec<(String, String)> {
    let result = cap.run("/usr/bin/env", options(&[])).expect("env runs");
    String::from_utf8_lossy(&result.stdout)
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

#[cfg(unix)]
fn child_var(env: &[(String, String)], key: &str) -> Option<String> {
    env.iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.clone())
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn child_env_has_only_allowlisted_keys() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = spawning_cap(root.path());

    let unexpected: Vec<String> = child_env(&cap)
        .into_iter()
        .map(|(key, _)| key)
        .filter(|key| {
            !matches!(
                key.as_str(),
                "LANG" | "LANGUAGE" | "TZ" | "__CF_USER_TEXT_ENCODING" | "PATH" | "HOME" | "TMPDIR"
            ) && !key.starts_with("LC_")
        })
        .collect();

    assert_eq!(
        unexpected,
        Vec::<String>::new(),
        "keys outside the allowlist"
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn child_path_is_the_fixed_path() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = spawning_cap(root.path());

    let path = child_var(&child_env(&cap), "PATH");

    assert_eq!(
        path.as_deref(),
        Some("/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin")
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn child_home_and_tmpdir_are_empty_spawn_dirs() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let (cap, base) = cap_with_spawn_base(root.path());
    let base = base.canonicalize().expect("canonical base");

    let result = cap
        .run(
            "/bin/sh",
            options(&[
                "-c",
                "cd \"$HOME\" && pwd -P && ls -A && cd \"$TMPDIR\" && pwd -P && ls -A",
            ]),
        )
        .expect("sh runs");

    let output = String::from_utf8_lossy(&result.stdout).into_owned();
    let lines: Vec<&str> = output.lines().collect();
    assert_eq!(
        lines.len(),
        2,
        "HOME or TMPDIR is missing or not empty: {output:?}"
    );
    for dir in lines {
        assert!(
            std::path::Path::new(dir).starts_with(&base),
            "`{dir}` is not a spawn directory"
        );
    }
}

#[test]
fn credentials_are_not_inherited() {
    let dirs = SpawnDirs::create(&std::env::temp_dir()).expect("spawn dirs");
    let inherited = [
        "PGPASSWORD",
        "MYSQL_PWD",
        "DATABASE_URL",
        "SENTRY_DSN",
        "KUBECONFIG",
        "GITHUB_TOKEN",
        "SSH_AUTH_SOCK",
        "USER",
    ]
    .map(|key| (key.into(), "secret".into()));

    let env = build_command_env(inherited, &macos_profile(), &dirs, &[]);

    let leaked: Vec<_> = env
        .iter()
        .filter(|(_, value)| value == "secret")
        .map(|(key, _)| key.clone())
        .collect();
    assert_eq!(leaked, Vec::<std::ffi::OsString>::new());
}

#[test]
fn locale_and_time_zone_are_inherited() {
    let dirs = SpawnDirs::create(&std::env::temp_dir()).expect("spawn dirs");
    let inherited = [
        ("LANG", "de_DE.UTF-8"),
        ("LANGUAGE", "de"),
        ("LC_CTYPE", "UTF-8"),
        ("LC_ALL", "C"),
        ("TZ", "Europe/Berlin"),
        ("__CF_USER_TEXT_ENCODING", "0x1F5:0x0:0x0"),
    ]
    .map(|(key, value)| (key.into(), value.into()));

    let env = build_command_env(inherited.clone(), &macos_profile(), &dirs, &[]);

    for (key, value) in inherited {
        assert!(
            env.contains(&(key.clone(), value)),
            "{key:?} was not inherited"
        );
    }
}

#[test]
fn the_linux_profile_passes_the_session_to_the_child_and_the_macos_profile_does_not() {
    let dirs = SpawnDirs::create(&std::env::temp_dir()).expect("spawn dirs");
    let session = [
        ("DISPLAY", ":0"),
        ("WAYLAND_DISPLAY", "wayland-0"),
        ("XAUTHORITY", "/run/user/1000/.Xauthority"),
        ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus"),
        ("XDG_RUNTIME_DIR", "/run/user/1000"),
    ]
    .map(|(key, value)| {
        (
            std::ffi::OsString::from(key),
            std::ffi::OsString::from(value),
        )
    });
    let linux = CommandProfile::linux(std::env::temp_dir(), std::path::Path::new("/home/ada"));

    let on_linux = build_command_env(session.clone(), &linux, &dirs, &[]);
    let on_macos = build_command_env(session.clone(), &macos_profile(), &dirs, &[]);

    for entry in &session {
        assert!(
            on_linux.contains(entry),
            "{:?} did not reach Linux",
            entry.0
        );
        assert!(!on_macos.contains(entry), "{:?} reached macOS", entry.0);
    }
}

#[test]
fn the_linux_child_gets_the_linux_search_path() {
    let dirs = SpawnDirs::create(&std::env::temp_dir()).expect("spawn dirs");
    let linux = CommandProfile::linux(std::env::temp_dir(), std::path::Path::new("/home/ada"));

    let env = build_command_env([], &linux, &dirs, &[]);

    assert!(env.contains(&("PATH".into(), linux.search_path.clone().into())));
}

#[cfg(unix)]
#[test]
fn a_key_that_is_not_utf8_is_not_inherited() {
    use std::os::unix::ffi::OsStringExt;
    let dirs = SpawnDirs::create(&std::env::temp_dir()).expect("spawn dirs");
    let key = std::ffi::OsString::from_vec(b"LC_\xff".to_vec());

    let env = build_command_env([(key.clone(), "x".into())], &macos_profile(), &dirs, &[]);

    assert!(!env.iter().any(|(name, _)| name == &key));
}

#[test]
fn host_path_home_and_tmpdir_are_replaced() {
    let dirs = SpawnDirs::create(&std::env::temp_dir()).expect("spawn dirs");
    let inherited = [
        ("PATH", "/Users/me/evil:/usr/bin"),
        ("HOME", "/Users/me"),
        ("TMPDIR", "/var/folders/xy/T/"),
    ]
    .map(|(key, value)| (key.into(), value.into()));

    let env = build_command_env(inherited, &macos_profile(), &dirs, &[]);

    let value = |key: &str| {
        env.iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    };
    assert_eq!(value("PATH"), Some(macos_profile().search_path.into()));
    assert_eq!(value("HOME"), Some(dirs.home().as_os_str().to_owned()));
    assert_eq!(value("TMPDIR"), Some(dirs.tmp().as_os_str().to_owned()));
}

#[test]
fn overrides_replace_existing_env_vars() {
    let dirs = SpawnDirs::create(&std::env::temp_dir()).expect("spawn dirs");
    let inherited = [("LANG".into(), "de_DE.UTF-8".into())];

    let env = build_command_env(
        inherited,
        &macos_profile(),
        &dirs,
        &[("LANG".into(), "C".into())],
    );

    let langs: Vec<_> = env.iter().filter(|(key, _)| key == "LANG").collect();
    assert_eq!(langs, vec![&("LANG".into(), "C".into())]);
}

// ─── declared environment overrides ───────────────────

/// A cap over `/usr/bin/env` whose rule declares the env keys of
/// `declaration` (TOML table body), compiled for a gadget laid out
/// below `root`.
fn env_cap(root: &std::path::Path, declaration: &str) -> CommandCap {
    let manifest = torchsnap_gadget_manifest::Manifest::parse(&format!(
        r#"
            [gadget]
            id = "env"
            name = "Env"
            description = "Env"
            version = "0.1.0"
            wasm = "env.wasm"
            icon = "heroicons:beaker"
            api = "0.19"
            [[permissions.command]]
            binary = "/usr/bin/env"
            [permissions.command.env]
            {declaration}
            "#
    ))
    .expect("test manifest parses");
    let rules = manifest.permissions.expect("permissions").command;
    let paths = gadget_paths(root, "env");
    CommandCap::new(&rules, &paths, &own_dirs(root), macos_profile()).expect("rules compile")
}

fn with_env(pairs: &[(&str, &str)]) -> CommandOptions {
    let mut opts = options(&[]);
    opts.env = pairs
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect();
    opts
}

#[tokio::test(flavor = "multi_thread")]
async fn undeclared_env_override_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = env_cap(root.path(), r#"GIT_AUTHOR_NAME = { kind = "any-string" }"#);

    assert_denied(cap.run("/usr/bin/env", with_env(&[("GIT_COMMITTER_NAME", "x")])));
}

#[tokio::test(flavor = "multi_thread")]
async fn ld_preload_override_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = env_cap(root.path(), r#"GIT_AUTHOR_NAME = { kind = "any-string" }"#);

    assert_denied(cap.run("/usr/bin/env", with_env(&[("LD_PRELOAD", "evil.so")])));
}

#[tokio::test(flavor = "multi_thread")]
async fn path_override_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = env_cap(root.path(), r#"GIT_AUTHOR_NAME = { kind = "any-string" }"#);

    assert_denied(cap.run("/usr/bin/env", with_env(&[("PATH", "/tmp")])));
}

#[tokio::test(flavor = "multi_thread")]
async fn env_key_case_must_match_the_declaration() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = env_cap(root.path(), r#"GIT_AUTHOR_NAME = { kind = "any-string" }"#);

    assert_denied(cap.run("/usr/bin/env", with_env(&[("git_author_name", "x")])));
}

#[tokio::test(flavor = "multi_thread")]
async fn env_value_violating_its_constraint_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = env_cap(
        root.path(),
        r#"LC_ALL = { kind = "enum", values = ["C", "en_US.UTF-8"] }"#,
    );

    assert_denied(cap.run("/usr/bin/env", with_env(&[("LC_ALL", "de_DE.UTF-8")])));
}

#[tokio::test(flavor = "multi_thread")]
async fn env_value_with_nul_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = env_cap(root.path(), r#"GIT_AUTHOR_NAME = { kind = "any-string" }"#);

    assert_denied(cap.run("/usr/bin/env", with_env(&[("GIT_AUTHOR_NAME", "a\0b")])));
}

#[tokio::test(flavor = "multi_thread")]
async fn pattern_env_value_with_a_path_separator_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = env_cap(root.path(), r#"GIT_DIR = { kind = "any-string" }"#);

    assert_denied(cap.run("/usr/bin/env", with_env(&[("GIT_DIR", "../repo/.git")])));
}

#[tokio::test(flavor = "multi_thread")]
async fn path_under_env_value_outside_root_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    projects(root.path());
    std::fs::create_dir_all(root.path().join("elsewhere")).expect("elsewhere");
    let cap = env_cap(
        root.path(),
        r#"GIT_DIR = { kind = "path-under", root = "${home}/projects" }"#,
    );

    let outside = root.path().join("elsewhere");
    assert_denied(cap.run(
        "/usr/bin/env",
        with_env(&[("GIT_DIR", &outside.to_string_lossy())]),
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn path_under_env_value_with_dotdot_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let repo = projects(root.path()).join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    let cap = env_cap(
        root.path(),
        r#"GIT_DIR = { kind = "path-under", root = "${home}/projects" }"#,
    );

    let value = repo.join("../repo");
    assert_denied(cap.run(
        "/usr/bin/env",
        with_env(&[("GIT_DIR", &value.to_string_lossy())]),
    ));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn path_under_env_value_reaches_the_child_canonical() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let repo = projects(root.path()).join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    std::os::unix::fs::symlink(&repo, projects(root.path()).join("alias")).expect("link");
    let cap = env_cap(
        root.path(),
        r#"GIT_DIR = { kind = "path-under", root = "${home}/projects" }"#,
    );

    let value = projects(root.path()).join("alias");
    let result = cap
        .run(
            "/usr/bin/env",
            with_env(&[("GIT_DIR", &value.to_string_lossy())]),
        )
        .expect("env runs");

    let env = String::from_utf8_lossy(&result.stdout).into_owned();
    let canonical = repo.canonicalize().expect("canonical repo");
    assert!(
        env.lines()
            .any(|line| line == format!("GIT_DIR={}", canonical.display())),
        "{env}"
    );
}

/// A cap over `/bin/echo` whose rule takes any number of `path-under`
/// arguments below `${home}/projects`, for a gadget laid out below `root`.
#[cfg(unix)]
fn echo_path_cap(root: &std::path::Path) -> CommandCap {
    let manifest = torchsnap_gadget_manifest::Manifest::parse(
        r#"
            [gadget]
            id = "echo"
            name = "Echo"
            description = "Test"
            version = "0.1.0"
            wasm = "echo.wasm"
            icon = "heroicons:beaker"
            api = "0.19"
            [[permissions.command]]
            binary = "/bin/echo"
            argv = [{ kind = "rest", constraint = { kind = "path-under", root = "${home}/projects" } }]
            "#,
    )
    .expect("test manifest parses");
    let rules = manifest.permissions.expect("permissions").command;
    CommandCap::new(
        &rules,
        &gadget_paths(root, "echo"),
        &own_dirs(root),
        macos_profile(),
    )
    .expect("rules compile")
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_path_under_argument_reaches_the_child_as_its_canonical_path() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let repo = projects(root.path()).join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    std::os::unix::fs::symlink(&repo, projects(root.path()).join("alias")).expect("link");
    let cap = echo_path_cap(root.path());
    let alias = projects(root.path()).join("alias");

    let result = cap
        .run(
            "/bin/echo",
            options(&[&alias.to_string_lossy(), &repo.to_string_lossy()]),
        )
        .expect("echo runs");

    let canonical = repo.canonicalize().expect("canonical repo");
    assert_eq!(
        String::from_utf8_lossy(&result.stdout),
        format!("{0} {0}\n", canonical.display())
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn declared_env_override_reaches_the_child() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = env_cap(root.path(), r#"GIT_AUTHOR_NAME = { kind = "any-string" }"#);

    let result = cap
        .run("/usr/bin/env", with_env(&[("GIT_AUTHOR_NAME", "Jo Doe")]))
        .expect("env runs");

    assert!(String::from_utf8_lossy(&result.stdout).contains("GIT_AUTHOR_NAME=Jo Doe\n"));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn declared_override_replaces_a_base_key() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = env_cap(root.path(), r#"LANG = { kind = "literal", value = "C" }"#);

    let result = cap
        .run("/usr/bin/env", with_env(&[("LANG", "C")]))
        .expect("env runs");

    let stdout = String::from_utf8_lossy(&result.stdout).into_owned();
    let langs: Vec<&str> = stdout
        .lines()
        .filter(|line| line.starts_with("LANG="))
        .collect();
    assert_eq!(langs, vec!["LANG=C"]);
}

// ─── the gadget's writable areas ──────────────────────

/// The three scripts `gadgets/app-torchsnap-awake/src/backend/amphetamine.rs`
/// sends, copied verbatim, so the host keeps accepting exactly
/// what awake emits.
const AWAKE_STATUS_SCRIPT: &str = "\
if application \"Amphetamine\" is running then\n\
tell application \"Amphetamine\"\n\
set isActive to session is active\n\
set remaining to session time remaining\n\
set displayAllowed to display sleep allowed\n\
end tell\n\
return isActive as text & \"|\" & remaining as text & \"|\" & displayAllowed as text\n\
else\n\
return \"not-running\"\n\
end if";
const AWAKE_STOP_SCRIPT: &str = "tell application \"Amphetamine\" to end session";
const AWAKE_START_SCRIPT: &str = "tell application \"Amphetamine\" to start new session \
         with options {duration:30, interval:minutes, displaySleepAllowed:false}";

#[test]
fn awake_manifest_compiles_into_a_command_cap() {
    let manifest = torchsnap_gadget_manifest::Manifest::parse(include_str!(
        "../../../../../gadgets/app-torchsnap-awake/manifest.toml"
    ))
    .expect("awake's manifest parses");
    let rules = manifest
        .permissions
        .expect("awake declares permissions")
        .command;
    let root = tempfile::TempDir::new().expect("tempdir");
    let paths = gadget_paths(root.path(), "app-torchsnap-awake");

    let cap = CommandCap::new(&rules, &paths, &own_dirs(root.path()), macos_profile())
        .expect("awake's command rules compile");

    for script in [AWAKE_STATUS_SCRIPT, AWAKE_STOP_SCRIPT, AWAKE_START_SCRIPT] {
        argv_matcher::matches(
            &cap.rules,
            "osascript",
            &[String::from("-e"), script.into()],
        )
        .unwrap_or_else(|e| panic!("awake's rule rejects {script:?}: {e}"));
    }
    let altered = AWAKE_STOP_SCRIPT.replace("end session", "quit");
    assert!(
        argv_matcher::matches(&cap.rules, "osascript", &["-e".into(), altered]).is_err(),
        "awake's rule must not accept other scripts"
    );
}

/// Awake names its binary without a path, so this pins that a bare
/// name still resolves and `osascript` runs in the environment the
/// host gives commands. The script touches no other application.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn osascript_runs_by_name_in_the_command_environment() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let paths = gadget_paths(root.path(), "app-torchsnap-awake");
    let rule = CommandPermissionDef {
        binary: "osascript".into(),
        argv: vec![
            torchsnap_gadget_manifest::ArgvConstraint::Literal { value: "-e".into() },
            torchsnap_gadget_manifest::ArgvConstraint::Literal {
                value: "return \"ok\"".into(),
            },
        ],
        cwd: None,
        timeout_ms_max: None,
        max_output_bytes: None,
        max_stdin_bytes: None,
        env: Default::default(),
    };
    let cap =
        CommandCap::new(&[rule], &paths, &own_dirs(root.path()), macos_profile()).expect("compile");

    let result = cap
        .run("osascript", options(&["-e", "return \"ok\""]))
        .expect("osascript runs");

    assert_eq!(
        result.exit_code,
        Some(0),
        "stderr: {:?}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, b"ok\n");
}

#[test]
fn attaching_a_console_writes_the_load_time_notes_once_as_warn_records() {
    let collector = Collector::new(true);
    let mut cap = CommandCap::from_compiled_rules(vec![], PathBuf::from("/tmp/test"));
    cap.load_notes = vec!["Command rule 0: cwd is checked when a call uses it".into()];
    let cap = cap.with_console(collector.log().for_gadget("app-torchsnap-zerotier"));
    assert!(cap.load_notes.is_empty());
    let records: Vec<_> = collector.records().into_iter().skip(1).collect();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].level, Level::Warn);
    assert_eq!(records[0].target, "gadget.cap.command");
    assert_eq!(records[0].gadget.as_deref(), Some("app-torchsnap-zerotier"));
}

// ─── What a gadget sees, and what the host keeps ─────────

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_program_reaches_the_guest_as_a_spawn_failure_with_the_os_reason() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let missing = root.path().join("no-such-program");
    let missing = missing.to_string_lossy().into_owned();
    let base = root.path().join("spawn-base");
    std::fs::create_dir_all(&base).expect("spawn base");
    let cap = CommandCap::from_compiled_rules(
        vec![CompiledCommandRule {
            binary: missing.clone(),
            argv: vec![],
            cwd: None,
            env: vec![],
            bounds: Default::default(),
        }],
        gadget_paths(root.path(), "spawner").gadget_data,
    )
    .with_spawn_base(base);

    let error = cap
        .run(&missing, options(&[]))
        .expect_err("nothing to spawn");

    let io = torchsnap_base::error::find_source::<std::io::Error>(&error)
        .unwrap_or_else(|| panic!("{error:?} has no io::Error among its sources"));
    assert_eq!(io.kind(), std::io::ErrorKind::NotFound);
    assert!(
        matches!(error, CommandCapError::SpawnFailed { .. }),
        "{error:?}"
    );
    assert_eq!(
        error.guest_message(),
        format!("spawn `{missing}`: No such file or directory (os error 2)")
    );
}

#[test]
fn a_missing_spawn_base_reaches_the_guest_with_the_os_reason_and_keeps_it() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let missing_base = root.path().join("missing");
    let cap = spawning_cap(root.path()).with_spawn_base(missing_base.clone());

    let error = cap
        .run("/bin/pwd", options(&[]))
        .expect_err("no spawn base");

    assert!(
        torchsnap_base::error::find_source::<std::io::Error>(&error).is_some(),
        "{error:?} has no io::Error among its sources"
    );
    assert!(
        matches!(error, CommandCapError::SpawnFailed { .. }),
        "{error:?}"
    );
    let message = error.guest_message();
    assert!(
        message.starts_with(&format!(
            "create the spawn directory in \"{}\": No such file or directory (os error 2)",
            missing_base.display()
        )),
        "{message}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_cwd_outside_the_rule_root_keeps_the_path_error_and_its_text() {
    let root = tempfile::TempDir::new().expect("tempdir");
    projects(root.path());
    let elsewhere = root.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("elsewhere");
    let elsewhere = std::fs::canonicalize(&elsewhere).expect("canonical");
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    let error = cap
        .run("/bin/pwd", with_cwd(&elsewhere))
        .expect_err("outside the root");

    assert!(
        torchsnap_base::error::find_source::<crate::gadget_source::path_safety::PathError>(&error)
            .is_some(),
        "{error:?} has no PathError among its sources"
    );
    // The start refusal the gadget reads is `start-error.denied`
    // with this text.
    assert!(matches!(error, CommandCapError::Denied { .. }));
    let message = error.guest_message();
    assert!(
        message.starts_with("working directory is not inside the rule's cwd: "),
        "{message}"
    );
}

/// What a gadget chose must not reach the log file through the text of
/// a denial, which the host's audit record carries. The gadget's own
/// text may hold the path error, which names the path the gadget chose.
fn assert_names_no_guest_text(error: &CommandCapError, secret: &str) {
    let text = error.log_text();
    assert!(!text.contains(secret), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_denied_argument_is_named_by_its_position_and_not_its_value() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let app_data = app_data(root.path());
    std::fs::create_dir_all(root.path().join("projects")).expect("projects");
    let cap = broad_cap(root.path());
    let mut opts = with_cwd(&root.path().join("projects"));
    opts.args = vec![
        app_data
            .join("gadget-home/w/SECRET-sql")
            .display()
            .to_string(),
    ];

    let error = cap.run("/bin/pwd", opts).expect_err("denied");

    assert_names_no_guest_text(&error, "SECRET-sql");
    assert!(!error.guest_message().contains("SECRET-sql"));
    assert!(
        error
            .guest_message()
            .starts_with("argument 1 lies in or contains")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_working_directory_outside_the_rule_root_is_not_quoted_in_either_text() {
    let root = tempfile::TempDir::new().expect("tempdir");
    projects(root.path());
    let elsewhere = root.path().join("elsewhere-SECRET");
    std::fs::create_dir_all(&elsewhere).expect("elsewhere");
    let elsewhere = std::fs::canonicalize(&elsewhere).expect("canonical");
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    let error = cap
        .run("/bin/pwd", with_cwd(&elsewhere))
        .expect_err("outside the root");

    assert_names_no_guest_text(&error, "elsewhere-SECRET");
    assert!(
        error
            .guest_message()
            .starts_with("working directory is not inside the rule's cwd"),
        "{}",
        error.guest_message()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_working_directory_with_dotdot_or_under_a_missing_root_is_not_quoted() {
    let root = tempfile::TempDir::new().expect("tempdir");
    projects(root.path());
    let cap = pwd_cap(root.path(), Some("${home}/projects"));
    let dotdot = format!("{}/home/projects/../SECRET-dd", root.path().display());

    let error = cap
        .run("/bin/pwd", with_cwd(std::path::Path::new(&dotdot)))
        .expect_err("dotdot");

    assert_names_no_guest_text(&error, "SECRET-dd");

    let missing = tempfile::TempDir::new().expect("tempdir");
    let cap = pwd_cap(missing.path(), Some("${home}/projects"));
    let guest = missing.path().join("home/projects/SECRET-repo");

    let error = cap
        .run("/bin/pwd", with_cwd(&guest))
        .expect_err("the rule root does not exist");

    assert_names_no_guest_text(&error, "SECRET-repo");
}

/// The io cause of a root that cannot be canonicalized is part of
/// the text the gadget sees, whether the path error prints it or a
/// source of the path error carries it.
#[tokio::test(flavor = "multi_thread")]
async fn a_guest_cwd_under_a_missing_rule_root_tells_the_gadget_the_os_reason() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let missing_root = root.path().join("home/projects");
    let guest_cwd = missing_root.join("repo");
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    let error = cap
        .run("/bin/pwd", with_cwd(&guest_cwd))
        .expect_err("the rule root does not exist");

    assert!(
        matches!(error, CommandCapError::SpawnFailed { .. }),
        "{error:?}"
    );
    assert_eq!(
        error.guest_message(),
        format!(
            "resolve working directory: root path `{}` could not be \
                 canonicalized: No such file or directory (os error 2)",
            missing_root.display()
        )
    );
}

// ─── the call's ceiling holds for pipes ───────────────

/// Runs `start` to its end.
#[cfg(unix)]
async fn start_and_wait(
    cap: &CommandCap,
    binary: &str,
    opts: CommandOptions,
) -> Result<CommandResult, CommandCapError> {
    let (future, _kill) = cap.start(binary, opts)?;
    future.await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_started_command_is_denied_before_its_spawn_dir_exists() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let (cap, base) = cap_with_spawn_base(root.path());
    let mut guest_cwd = options(&[]);
    guest_cwd.cwd = Some(root.path().to_string_lossy().into_owned());
    let mut undeclared_env = options(&[]);
    undeclared_env.env = vec![("GIT_DIR".into(), "x".into())];
    let denials = [
        ("argv no rule accepts", options(&["unexpected-argument"])),
        ("cwd without a rule cwd", guest_cwd),
        ("env not declared", undeclared_env),
    ];

    for (case, opts) in denials {
        let result = cap.start("/bin/pwd", opts);

        assert!(
            matches!(result, Err(CommandCapError::Denied { .. })),
            "{case}: the start must be refused"
        );
        assert_eq!(entries(&base), Vec::<String>::new(), "{case}");
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_started_command_runs_and_its_spawn_dirs_are_gone_after() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let (cap, base) = cap_with_spawn_base(root.path());

    let (future, _kill) = cap.start("/bin/pwd", options(&[])).expect("pwd starts");
    assert_eq!(
        entries(&base).len(),
        1,
        "the directories exist from the start"
    );
    let result = future.await.expect("pwd runs");

    let cwd = stdout_line(&result);
    assert!(cwd.starts_with(&*base.canonicalize().unwrap().to_string_lossy()));
    assert!(!std::path::Path::new(&cwd).exists());
    assert_eq!(entries(&base), Vec::<String>::new());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_started_command_that_times_out_is_a_timeout_and_leaves_no_dirs() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let (cap, base) = cap_with_spawn_base(root.path());
    let mut opts = options(&["-c", "sleep 5"]);
    opts.timeout_ms = Some(150);

    let result = start_and_wait(&cap, "/bin/sh", opts).await;

    assert!(
        matches!(result, Err(CommandCapError::TimedOut)),
        "{result:?}"
    );
    assert_eq!(entries(&base), Vec::<String>::new());
}
