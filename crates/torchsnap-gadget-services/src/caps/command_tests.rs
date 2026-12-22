// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// A test's blocking view of `start`: runs the command to its end.
trait RunForTests {
    fn run(&self, binary: &str, options: CommandOptions) -> Result<CommandResult, CommandCapError>;
}

impl RunForTests for CommandCap {
    fn run(&self, binary: &str, options: CommandOptions) -> Result<CommandResult, CommandCapError> {
        let prepared = self.prepare(binary, options)?;
        // The sender is dropped at once: nothing can ask a blocking run
        // to stop, and a dropped sender never fires the receiver.
        let (_, never_killed) = tokio::sync::oneshot::channel();
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(prepared.execute(never_killed))
        })
    }
}

/// The profile of macOS, whose values the tests were written against.
fn macos_profile() -> CommandProfile {
    CommandProfile::macos(std::env::temp_dir())
}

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

/// A cap over `/bin/pwd`, `/bin/ls -A` and `/bin/sh -c <script>`,
/// with the gadget's data directory in the host layout below
/// `root`.
fn spawning_cap(root: &std::path::Path) -> CommandCap {
    use argv_matcher::CompiledArgvConstraint as C;
    let paths = gadget_paths(root, "spawner");
    CommandCap::from_compiled_rules(
        vec![
            CompiledCommandRule {
                binary: "/bin/pwd".into(),
                argv: vec![],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            },
            CompiledCommandRule {
                binary: "/bin/ls".into(),
                argv: vec![C::Literal("-A".into())],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            },
            CompiledCommandRule {
                binary: "/bin/sh".into(),
                argv: vec![C::Literal("-c".into()), C::AnyString],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            },
            CompiledCommandRule {
                binary: "/usr/bin/env".into(),
                argv: vec![],
                cwd: None,
                env: vec![],
                bounds: Default::default(),
            },
        ],
        paths.gadget_data,
    )
}

#[cfg(unix)]
fn stdout_line(result: &CommandResult) -> String {
    String::from_utf8_lossy(&result.stdout)
        .trim_end()
        .to_string()
}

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

/// A cap whose spawn directories go below a base the test owns,
/// so the test can see whether a run leaves anything behind.
fn cap_with_spawn_base(root: &std::path::Path) -> (CommandCap, PathBuf) {
    let base = root.join("spawn-base");
    std::fs::create_dir_all(&base).expect("spawn base");
    (spawning_cap(root).with_spawn_base(base.clone()), base)
}

fn entries(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .expect("read dir")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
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

#[cfg(unix)]
#[test]
fn spawn_dirs_are_private_to_the_user() {
    use std::os::unix::fs::PermissionsExt;
    let base = tempfile::TempDir::new().expect("tempdir");

    let dirs = SpawnDirs::create(base.path()).expect("spawn dirs");

    let root = dirs.cwd().parent().expect("cwd has a parent");
    for dir in [root, dirs.cwd()] {
        let mode = std::fs::metadata(dir)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700, "{}", dir.display());
    }
    assert!(
        root.file_name()
            .expect("root has a name")
            .to_string_lossy()
            .starts_with(SPAWN_DIR_PREFIX)
    );
}

#[test]
fn dropping_spawn_dirs_removes_them() {
    let base = tempfile::TempDir::new().expect("tempdir");
    let dirs = SpawnDirs::create(base.path()).expect("spawn dirs");
    std::fs::write(dirs.cwd().join("file"), b"x").expect("write");

    drop(dirs);

    assert_eq!(entries(base.path()), Vec::<String>::new());
}

#[test]
fn dropping_spawn_dirs_that_are_already_gone_does_not_panic() {
    let base = tempfile::TempDir::new().expect("tempdir");
    let dirs = SpawnDirs::create(base.path()).expect("spawn dirs");
    std::fs::remove_dir_all(dirs.cwd().parent().expect("root")).expect("remove");

    drop(dirs);

    assert_eq!(entries(base.path()), Vec::<String>::new());
}

#[test]
fn making_a_missing_tree_removable_is_a_no_op() {
    let base = tempfile::TempDir::new().expect("tempdir");
    make_tree_removable(&base.path().join("missing"));
}

#[test]
fn a_missing_spawn_base_fails_the_spawn() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = spawning_cap(root.path()).with_spawn_base(root.path().join("missing"));

    let result = cap.run("/bin/pwd", options(&[]));

    assert!(
        matches!(result, Err(CommandCapError::SpawnFailed { .. })),
        "{result:?}"
    );
}

#[test]
fn spawn_dirs_in_a_missing_base_fail_to_create() {
    let base = tempfile::TempDir::new().expect("tempdir");
    assert!(SpawnDirs::create(&base.path().join("missing")).is_err());
}

// ─── the child's environment ──────────────────────────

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
            api = "0.17"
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
            api = "0.17"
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

/// Compile one rule (TOML body below `binary = "/bin/pwd"`) for the
/// gadget `w` laid out below `root` (app data at `root/app-data`).
fn cap_from_rule(
    root: &std::path::Path,
    body: &str,
    paths: &torchsnap_base::paths::GadgetPaths,
) -> anyhow::Result<CommandCap> {
    let manifest = torchsnap_gadget_manifest::Manifest::parse(&format!(
        r#"
            [gadget]
            id = "w"
            name = "W"
            description = "W"
            version = "0.1.0"
            wasm = "w.wasm"
            icon = "heroicons:beaker"
            api = "0.17"
            [[permissions.command]]
            binary = "/bin/pwd"
            {body}
            "#
    ))?;
    let rules = manifest.permissions.expect("permissions").command;
    CommandCap::new(&rules, paths, &own_dirs(root), macos_profile())
}

/// Torchsnap's own directories below `root`, laid out as a profile
/// lays them out: `app-data`, `cache` and `logs`.
fn own_dirs(root: &std::path::Path) -> Vec<OwnDir> {
    vec![
        OwnDir::Data(root.join("app-data")),
        OwnDir::Config(root.join("config")),
        OwnDir::Cache(root.join("cache")),
        OwnDir::Logs(root.join("logs")),
    ]
}

/// `root/cache` and `root/logs` with a file below each, created, as
/// the host and its gadgets fill them.
fn cache_and_logs(root: &std::path::Path) -> (PathBuf, PathBuf) {
    let cache = root.join("cache");
    let logs = root.join("logs");
    std::fs::create_dir_all(cache.join("icons")).expect("cache dirs");
    std::fs::create_dir_all(&logs).expect("log dir");
    std::fs::write(logs.join("torchsnap.log"), "").expect("log file");
    (cache, logs)
}

/// `root/app-data` with the gadget's data, another gadget's data and
/// the installed packages, created.
fn app_data(root: &std::path::Path) -> PathBuf {
    let app_data = root.join("app-data");
    for dir in ["gadget-home/w/sql", "gadget-home/other", "gadgets"] {
        std::fs::create_dir_all(app_data.join(dir)).expect("app data dirs");
    }
    app_data
}

fn load_error(root: &std::path::Path, body: &str) -> String {
    match cap_from_rule(root, body, &gadget_paths(root, "w")) {
        Ok(_) => "loaded".to_string(),
        Err(e) => format!("{e:#}"),
    }
}

#[test]
fn cwd_root_resolving_into_gadget_data_is_rejected() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let app_data = app_data(root.path());

    let error = load_error(
        root.path(),
        &format!("cwd = \"{}\"", app_data.join("gadget-home/w/sql").display()),
    );

    assert!(error.contains("the gadget can write"), "{error}");
}

#[test]
fn roots_in_other_gadgets_data_or_packages_are_rejected() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let app_data = app_data(root.path());
    let bodies = [
        format!("cwd = \"{}\"", app_data.join("gadget-home/other").display()),
        format!("cwd = \"{}\"", app_data.join("gadgets").display()),
        format!(
            "argv = [{{ kind = \"path-under\", root = \"{}\" }}]",
            app_data.join("gadget-home/other").display()
        ),
        format!(
            "[permissions.command.env]\nX = {{ kind = \"path-under\", root = \"{}\" }}",
            app_data.display()
        ),
    ];

    let loaded: Vec<&String> = bodies
        .iter()
        .filter(|body| load_error(root.path(), body) == "loaded")
        .collect();

    assert_eq!(loaded, Vec::<&String>::new());
}

#[cfg(unix)]
#[test]
fn symlinked_root_into_app_data_is_rejected() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let app_data = app_data(root.path());
    std::fs::create_dir_all(root.path().join("home")).expect("home");
    std::os::unix::fs::symlink(&app_data, root.path().join("home/link")).expect("link");

    let error = load_error(root.path(), "cwd = \"${home}/link/gadget-home\"");

    assert!(error.contains("the gadget can write"), "{error}");
}

/// APFS is case-insensitive by default: a root spelled in other case
/// names the same directory.
#[cfg(target_os = "macos")]
#[test]
fn case_variant_root_into_app_data_is_rejected() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let app_data = app_data(root.path());
    let variant = root.path().join("APP-DATA/GADGET-HOME/w/new");
    if !root.path().join("APP-DATA").exists() {
        return;
    }
    let _ = app_data;

    let error = load_error(root.path(), &format!("cwd = \"{}\"", variant.display()));

    assert!(error.contains("the gadget can write"), "{error}");
}

#[test]
fn literal_values_resolving_into_app_data_are_rejected() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let app_data = app_data(root.path()).display().to_string();
    let bodies = [
        format!("argv = [{{ kind = \"literal\", value = \"{app_data}/gadget-home/w/x\" }}]"),
        format!("argv = [{{ kind = \"literal\", value = \"--file={app_data}/./gadget-home/x\" }}]"),
        format!(
            "[permissions.command.env]\nX = {{ kind = \"literal\", value = \"/etc:{app_data}//gadget-home/w\" }}"
        ),
        format!(
            "[permissions.command.env]\nX = {{ kind = \"enum\", values = [\"file://{app_data}/gadgets/w.torchsnap\"] }}"
        ),
    ];

    let loaded: Vec<&String> = bodies
        .iter()
        .filter(|body| load_error(root.path(), body) == "loaded")
        .collect();

    assert_eq!(loaded, Vec::<&String>::new());
}

#[cfg(unix)]
#[test]
fn literal_through_symlink_into_app_data_is_rejected() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let app_data = app_data(root.path());
    std::os::unix::fs::symlink(&app_data, root.path().join("alias")).expect("link");

    let error = load_error(
        root.path(),
        &format!(
            "argv = [{{ kind = \"literal\", value = \"{}/gadget-home/w\" }}]",
            root.path().join("alias").display()
        ),
    );

    assert!(error.contains("the gadget can write"), "{error}");
}

#[test]
fn a_dev_gadget_package_is_off_limits_for_cwd_and_env() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    let package = root.path().join("repo/gadgets/w");
    std::fs::create_dir_all(package.join("scripts")).expect("package");
    let mut paths = gadget_paths(root.path(), "w");
    paths.gadget_archive = package.clone();
    let bodies = [
        format!("cwd = \"{}\"", package.join("scripts").display()),
        format!(
            "[permissions.command.env]\nX = {{ kind = \"literal\", value = \"{}/x\" }}",
            package.display()
        ),
    ];

    let loaded: Vec<&String> = bodies
        .iter()
        .filter(|body| cap_from_rule(root.path(), body, &paths).is_ok())
        .collect();

    assert_eq!(loaded, Vec::<&String>::new());
}

#[test]
fn argv_may_name_files_in_the_gadget_package() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    let paths = gadget_paths(root.path(), "w");

    let cap = cap_from_rule(
        root.path(),
        "argv = [{ kind = \"literal\", value = \"${gadget-archive}\" }]",
        &paths,
    );

    assert!(cap.is_ok(), "{:?}", cap.err());
}

#[test]
fn roots_and_fixed_values_in_the_cache_or_log_folder_are_rejected() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    let (cache, logs) = cache_and_logs(root.path());
    let bodies = [
        format!("cwd = \"{}\"", cache.join("icons").display()),
        format!("cwd = \"{}\"", logs.display()),
        format!(
            "argv = [{{ kind = \"path-under\", root = \"{}\" }}]",
            logs.display()
        ),
        format!(
            "argv = [{{ kind = \"literal\", value = \"{}\" }}]",
            logs.join("torchsnap.log").display()
        ),
        format!(
            "[permissions.command.env]\nX = {{ kind = \"path-under\", root = \"{}\" }}",
            cache.display()
        ),
        format!(
            "[permissions.command.env]\nX = {{ kind = \"literal\", value = \"{}/x\" }}",
            cache.display()
        ),
    ];

    let loaded: Vec<&String> = bodies
        .iter()
        .filter(|body| load_error(root.path(), body) == "loaded")
        .collect();

    assert_eq!(loaded, Vec::<&String>::new());
}

#[test]
fn a_rejected_root_names_the_folder_it_lies_in() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let app_data = app_data(root.path());
    let (cache, logs) = cache_and_logs(root.path());
    let cases = [
        (
            app_data.join("gadget-home/other"),
            "Torchsnap's data folder",
        ),
        (cache.join("icons"), "Torchsnap's cache folder"),
        (logs, "Torchsnap's log folder"),
    ];

    for (cwd, folder) in cases {
        let error = load_error(root.path(), &format!("cwd = \"{}\"", cwd.display()));

        assert!(error.contains(folder), "{error}");
    }
}

/// Where `settings.json` lies when it is not in the data folder, as on Linux.
#[test]
fn a_rule_rooted_in_the_settings_folder_is_rejected_and_names_it() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    let settings = root.path().join("config");
    std::fs::create_dir_all(&settings).expect("settings dir");
    std::fs::write(settings.join("settings.json"), "{}").expect("settings file");
    let bodies = [
        format!("cwd = \"{}\"", settings.display()),
        format!(
            "argv = [{{ kind = \"path-under\", root = \"{}\" }}]",
            settings.display()
        ),
        format!(
            "argv = [{{ kind = \"literal\", value = \"{}\" }}]",
            settings.join("settings.json").display()
        ),
    ];

    for body in bodies {
        let error = load_error(root.path(), &body);

        assert!(
            error.contains("Torchsnap's settings folder"),
            "{body}: {error}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn path_under_argv_value_in_the_settings_folder_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    let settings = root.path().join("config");
    std::fs::create_dir_all(&settings).expect("settings dir");
    std::fs::create_dir_all(root.path().join("projects")).expect("projects");
    let cap = broad_cap(root.path());
    let mut opts = with_cwd(&root.path().join("projects"));
    opts.args = vec![settings.join("settings.json").display().to_string()];

    assert_denied(cap.run("/bin/pwd", opts));
}

/// The package exception holds in whichever own folder the package
/// lies: an argument may name the gadget's own files there.
#[test]
fn argv_may_name_files_in_a_package_in_the_cache_folder() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    let (cache, _) = cache_and_logs(root.path());
    let package = cache.join("packages/w");
    std::fs::create_dir_all(package.join("scripts")).expect("package");
    let mut paths = gadget_paths(root.path(), "w");
    paths.gadget_archive = package.clone();

    let cap = cap_from_rule(
        root.path(),
        "argv = [{ kind = \"literal\", value = \"${gadget-archive}/scripts/run.sh\" }]",
        &paths,
    );

    assert!(cap.is_ok(), "{:?}", cap.err());
}

/// A root that cannot be resolved at load (a dangling link) loads,
/// and the check at run time denies it.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn root_through_dangling_symlink_loads_but_is_denied_at_run() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    std::fs::create_dir_all(root.path().join("home")).expect("home");
    std::os::unix::fs::symlink(root.path().join("missing"), root.path().join("home/link"))
        .expect("link");
    let cap = cap_from_rule(
        root.path(),
        "cwd = \"${home}/link/repo\"",
        &gadget_paths(root.path(), "w"),
    )
    .expect("loads");

    assert_denied(cap.run("/bin/pwd", options(&[])));
}

/// A rule whose root contains the app data (here: the test root).
fn broad_cap(root: &std::path::Path) -> CommandCap {
    cap_from_rule(
        root,
        &format!(
            "cwd = \"{}\"\nargv = [{{ kind = \"rest\", constraint = {{ kind = \"path-under\", root = \"{}\" }} }}]\n[permissions.command.env]\nGIT_DIR = {{ kind = \"path-under\", root = \"{}\" }}",
            root.display(),
            root.display(),
            root.display()
        ),
        &gadget_paths(root, "w"),
    )
    .expect("a root containing the app data loads")
}

#[tokio::test(flavor = "multi_thread")]
async fn guest_cwd_in_gadget_data_under_a_broad_root_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let app_data = app_data(root.path());
    let cap = broad_cap(root.path());

    assert_denied(cap.run("/bin/pwd", with_cwd(&app_data.join("gadget-home/w/sql"))));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guest_cwd_through_symlink_into_app_data_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let app_data = app_data(root.path());
    std::fs::create_dir_all(root.path().join("projects")).expect("projects");
    std::os::unix::fs::symlink(
        app_data.join("gadget-home/other"),
        root.path().join("projects/link"),
    )
    .expect("link");
    let cap = broad_cap(root.path());

    assert_denied(cap.run("/bin/pwd", with_cwd(&root.path().join("projects/link"))));
}

#[tokio::test(flavor = "multi_thread")]
async fn cwd_containing_the_app_data_dir_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    let cap = broad_cap(root.path());

    assert_denied(cap.run("/bin/pwd", with_cwd(root.path())));
}

#[tokio::test(flavor = "multi_thread")]
async fn default_cwd_at_a_root_containing_the_app_data_dir_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    let cap = broad_cap(root.path());

    assert_denied(cap.run("/bin/pwd", options(&[])));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn broad_root_containing_the_app_data_dir_allows_other_dirs() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    let projects = root.path().join("projects");
    std::fs::create_dir_all(&projects).expect("projects");
    let cap = broad_cap(root.path());

    let result = cap.run("/bin/pwd", with_cwd(&projects));

    assert!(result.is_ok(), "{result:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn path_under_argv_value_in_app_data_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let app_data = app_data(root.path());
    std::fs::create_dir_all(root.path().join("projects")).expect("projects");
    let cap = broad_cap(root.path());
    let mut opts = with_cwd(&root.path().join("projects"));
    opts.args = vec![app_data.join("gadget-home/w/sql").display().to_string()];

    assert_denied(cap.run("/bin/pwd", opts));
}

#[tokio::test(flavor = "multi_thread")]
async fn path_under_argv_value_containing_the_app_data_dir_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    std::fs::create_dir_all(root.path().join("projects")).expect("projects");
    let cap = broad_cap(root.path());
    let mut opts = with_cwd(&root.path().join("projects"));
    opts.args = vec![root.path().display().to_string()];

    assert_denied(cap.run("/bin/pwd", opts));
}

#[tokio::test(flavor = "multi_thread")]
async fn path_under_argv_value_with_dotdot_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    std::fs::create_dir_all(root.path().join("projects/a")).expect("projects");
    let cap = broad_cap(root.path());
    let mut opts = with_cwd(&root.path().join("projects"));
    opts.args = vec![root.path().join("projects/a/../a").display().to_string()];

    assert_denied(cap.run("/bin/pwd", opts));
}

#[tokio::test(flavor = "multi_thread")]
async fn path_under_env_value_in_app_data_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let app_data = app_data(root.path());
    std::fs::create_dir_all(root.path().join("projects")).expect("projects");
    let cap = broad_cap(root.path());
    let mut opts = with_cwd(&root.path().join("projects"));
    opts.env = vec![(
        "GIT_DIR".into(),
        app_data.join("gadget-home/other").display().to_string(),
    )];

    assert_denied(cap.run("/bin/pwd", opts));
}

#[tokio::test(flavor = "multi_thread")]
async fn guest_cwd_in_the_cache_or_log_folder_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    let (cache, logs) = cache_and_logs(root.path());
    let cap = broad_cap(root.path());

    assert_denied(cap.run("/bin/pwd", with_cwd(&cache.join("icons"))));
    assert_denied(cap.run("/bin/pwd", with_cwd(&logs)));
}

#[tokio::test(flavor = "multi_thread")]
async fn path_under_argv_value_in_the_log_folder_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    let (_, logs) = cache_and_logs(root.path());
    std::fs::create_dir_all(root.path().join("projects")).expect("projects");
    let cap = broad_cap(root.path());
    let mut opts = with_cwd(&root.path().join("projects"));
    opts.args = vec![logs.join("torchsnap.log").display().to_string()];

    assert_denied(cap.run("/bin/pwd", opts));
}

#[tokio::test(flavor = "multi_thread")]
async fn path_under_env_value_in_the_cache_or_log_folder_is_denied_and_names_it() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    let (cache, logs) = cache_and_logs(root.path());
    std::fs::create_dir_all(root.path().join("projects")).expect("projects");
    let cap = broad_cap(root.path());
    let cases = [
        (cache.join("icons"), "Torchsnap's cache folder"),
        (logs, "Torchsnap's log folder"),
    ];

    for (value, folder) in cases {
        let mut opts = with_cwd(&root.path().join("projects"));
        opts.env = vec![("GIT_DIR".into(), value.display().to_string())];

        match cap.run("/bin/pwd", opts) {
            Err(CommandCapError::Denied { message, .. }) => {
                assert!(message.contains(folder), "{message}");
            }
            other => panic!("expected Denied, got {other:?}"),
        }
    }
}

#[test]
fn stale_spawn_dirs_are_swept() {
    let base = tempfile::TempDir::new().expect("tempdir");
    let stale = base.path().join(format!("{SPAWN_DIR_PREFIX}stale"));
    let fresh = base.path().join(format!("{SPAWN_DIR_PREFIX}fresh"));
    let unrelated = base.path().join("unrelated");
    for dir in [&stale, &fresh, &unrelated] {
        std::fs::create_dir_all(dir.join("home")).expect("dir");
    }
    let two_hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
    for dir in [&stale, &unrelated] {
        std::fs::File::open(dir)
            .expect("open dir")
            .set_modified(two_hours_ago)
            .expect("set mtime");
    }

    sweep_stale_spawn_dirs(base.path(), std::time::Duration::from_secs(3600));

    let mut left = entries(base.path());
    left.sort();
    assert_eq!(
        left,
        vec![format!("{SPAWN_DIR_PREFIX}fresh"), "unrelated".to_string()]
    );
}

#[test]
fn sweeping_a_missing_base_does_nothing() {
    let base = tempfile::TempDir::new().expect("tempdir");
    sweep_stale_spawn_dirs(&base.path().join("missing"), std::time::Duration::ZERO);
}

#[test]
fn without_a_package_only_the_own_dirs_are_writable() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let app_data = app_data(root.path());
    let (cache, logs) = cache_and_logs(root.path());
    let mut paths = gadget_paths(root.path(), "w");
    paths.gadget_archive = PathBuf::new();
    let writable = WritableAreas::for_gadget(&own_dirs(root.path()), &paths);

    for scope in [Scope::Configuration, Scope::Argument] {
        for own in [&app_data, &cache, &logs] {
            assert_eq!(writable.holds(&own.join("x"), scope), Containment::Inside);
        }
        assert_eq!(writable.holds(root.path(), scope), Containment::Outside);
    }
}

/// Each own directory counts alone: a path that contains one of them
/// and none of the others still touches a writable area.
#[test]
fn a_path_containing_only_one_own_dir_touches_a_writable_area() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let mut paths = gadget_paths(root.path(), "w");
    paths.gadget_archive = PathBuf::new();
    let separate = [
        OwnDir::Data(root.path().join("data/app.torchsnap")),
        OwnDir::Cache(root.path().join("caches/app.torchsnap")),
        OwnDir::Logs(root.path().join("logs/Torchsnap")),
    ];
    for dir in &separate {
        std::fs::create_dir_all(dir.path()).expect("own dir");
    }
    let writable = WritableAreas::for_gadget(&separate, &paths);

    for (parent, folder) in [
        ("data", "Torchsnap's data folder"),
        ("caches", "Torchsnap's cache folder"),
        ("logs", "Torchsnap's log folder"),
    ] {
        let path = root.path().join(parent);

        let reason = writable
            .deny_touching(&path, Scope::Configuration)
            .expect_err("contains an own dir");

        assert!(reason.contains(folder), "{parent}: {reason}");
    }
}

#[cfg(unix)]
#[test]
fn sweeping_leaves_symlinks_alone() {
    let base = tempfile::TempDir::new().expect("tempdir");
    let target = tempfile::TempDir::new().expect("target");
    let link = base.path().join(format!("{SPAWN_DIR_PREFIX}link"));
    std::os::unix::fs::symlink(target.path(), &link).expect("link");

    sweep_stale_spawn_dirs(base.path(), std::time::Duration::ZERO);

    assert!(link.symlink_metadata().is_ok());
    assert!(target.path().exists());
}

// ─── the rule's cwd root ──────────────────────────────

/// A cap over `/bin/pwd` whose one rule declares `rule_cwd`, for a
/// gadget laid out below `root` (home at `root/home`).
fn pwd_cap(root: &std::path::Path, rule_cwd: Option<&str>) -> CommandCap {
    let paths = gadget_paths(root, "pwd");
    let rule = CommandPermissionDef {
        binary: "/bin/pwd".into(),
        argv: vec![],
        cwd: rule_cwd.map(str::to_string),
        timeout_ms_max: None,
        max_output_bytes: None,
        max_stdin_bytes: None,
        env: Default::default(),
    };
    CommandCap::new(&[rule], &paths, &own_dirs(root), macos_profile()).expect("rule compiles")
}

fn with_cwd(cwd: &std::path::Path) -> CommandOptions {
    let mut opts = options(&[]);
    opts.cwd = Some(cwd.to_string_lossy().into_owned());
    opts
}

/// `root/home/projects`, created, as the rule root
/// `${home}/projects` resolves it.
fn projects(root: &std::path::Path) -> PathBuf {
    let projects = root.join("home/projects");
    std::fs::create_dir_all(&projects).expect("projects dir");
    projects
}

fn assert_denied(result: Result<CommandResult, CommandCapError>) {
    assert!(
        matches!(result, Err(CommandCapError::Denied { .. })),
        "expected Denied, got {result:?}"
    );
}

fn assert_spawn_failed(result: Result<CommandResult, CommandCapError>) {
    assert!(
        matches!(result, Err(CommandCapError::SpawnFailed { .. })),
        "expected SpawnFailed, got {result:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn guest_cwd_without_rule_cwd_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = pwd_cap(root.path(), None);

    assert_denied(cap.run("/bin/pwd", with_cwd(root.path())));
}

#[tokio::test(flavor = "multi_thread")]
async fn guest_cwd_outside_rule_root_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    projects(root.path());
    let elsewhere = root.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("elsewhere");
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    assert_denied(cap.run("/bin/pwd", with_cwd(&elsewhere)));
}

#[tokio::test(flavor = "multi_thread")]
async fn guest_cwd_escaping_with_dotdot_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let projects = projects(root.path());
    std::fs::create_dir_all(root.path().join("home/elsewhere")).expect("elsewhere");
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    assert_denied(cap.run("/bin/pwd", with_cwd(&projects.join("../elsewhere"))));
}

#[tokio::test(flavor = "multi_thread")]
async fn guest_cwd_with_dotdot_inside_root_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let projects = projects(root.path());
    std::fs::create_dir_all(projects.join("repo")).expect("repo");
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    assert_denied(cap.run("/bin/pwd", with_cwd(&projects.join("repo/../repo"))));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guest_cwd_through_symlink_out_of_root_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let projects = projects(root.path());
    let elsewhere = root.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("elsewhere");
    std::os::unix::fs::symlink(&elsewhere, projects.join("link")).expect("symlink");
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    assert_denied(cap.run("/bin/pwd", with_cwd(&projects.join("link"))));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guest_cwd_through_dangling_symlink_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let projects = projects(root.path());
    std::os::unix::fs::symlink(root.path().join("missing"), projects.join("link"))
        .expect("symlink");
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    assert_denied(cap.run("/bin/pwd", with_cwd(&projects.join("link"))));
}

#[tokio::test(flavor = "multi_thread")]
async fn relative_guest_cwd_is_denied() {
    let root = tempfile::TempDir::new().expect("tempdir");
    projects(root.path());
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    assert_denied(cap.run("/bin/pwd", with_cwd(std::path::Path::new("."))));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn rule_cwd_is_the_default_cwd() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let projects = projects(root.path());
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    let cwd = stdout_line(&cap.run("/bin/pwd", options(&[])).expect("pwd runs"));

    assert_eq!(
        std::path::Path::new(&cwd),
        projects.canonicalize().expect("canonical projects")
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn missing_rule_cwd_root_is_created_for_the_default() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    let result = cap.run("/bin/pwd", options(&[]));

    assert!(result.is_ok(), "{result:?}");
    assert!(root.path().join("home/projects").is_dir());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guest_cwd_inside_rule_root_is_used() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let repo = projects(root.path()).join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    let cwd = stdout_line(&cap.run("/bin/pwd", with_cwd(&repo)).expect("pwd runs"));

    assert_eq!(
        std::path::Path::new(&cwd),
        repo.canonicalize().expect("canonical repo")
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guest_cwd_equal_to_rule_root_is_used() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let projects = projects(root.path());
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    let cwd = stdout_line(&cap.run("/bin/pwd", with_cwd(&projects)).expect("pwd runs"));

    assert_eq!(
        std::path::Path::new(&cwd),
        projects.canonicalize().expect("canonical projects")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_guest_cwd_inside_root_fails_to_spawn() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let projects = projects(root.path());
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    assert_spawn_failed(cap.run("/bin/pwd", with_cwd(&projects.join("missing"))));
}

#[tokio::test(flavor = "multi_thread")]
async fn guest_cwd_under_a_missing_rule_root_fails_to_spawn() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    assert_spawn_failed(cap.run(
        "/bin/pwd",
        with_cwd(&root.path().join("home/projects/repo")),
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_root_that_cannot_be_created_fails_to_spawn() {
    let root = tempfile::TempDir::new().expect("tempdir");
    std::fs::create_dir_all(root.path().join("home")).expect("home");
    std::fs::write(root.path().join("home/projects"), b"a file").expect("file");
    let cap = pwd_cap(root.path(), Some("${home}/projects/repo"));

    assert_spawn_failed(cap.run("/bin/pwd", options(&[])));
}

#[tokio::test(flavor = "multi_thread")]
async fn guest_cwd_that_is_a_file_fails_to_spawn() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let file = projects(root.path()).join("file");
    std::fs::write(&file, b"x").expect("file");
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    assert_spawn_failed(cap.run("/bin/pwd", with_cwd(&file)));
}

/// APFS volumes are case-insensitive by default, so a guest path in
/// other case names the same directory and stays inside the root.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn guest_cwd_in_other_case_resolves_inside_root() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let repo = projects(root.path()).join("Repo");
    std::fs::create_dir_all(&repo).expect("repo");
    let other_case = repo.with_file_name("REPO");
    if !other_case.exists() {
        // A case-sensitive volume has no such directory.
        return;
    }
    let cap = pwd_cap(root.path(), Some("${home}/projects"));

    let cwd = stdout_line(
        &cap.run("/bin/pwd", with_cwd(&other_case))
            .expect("pwd runs"),
    );

    assert_eq!(
        std::path::Path::new(&cwd),
        repo.canonicalize().expect("canonical repo")
    );
}

// ─── awake, the gadget that ships with a command grant ─

/// Paths for a gadget whose data directory follows the host's
/// `<app data>/gadget-home/<id>/` layout below `root`.
fn gadget_paths(root: &std::path::Path, gadget_id: &str) -> torchsnap_base::paths::GadgetPaths {
    torchsnap_base::paths::GadgetPaths {
        platform: std::sync::Arc::new(torchsnap_base::paths::PlatformPaths {
            home: root.join("home"),
            xdg_config: root.join("home/Library/Application Support"),
            xdg_data: root.join("home/Library/Application Support"),
        }),
        gadget_data: root.join("app-data/gadget-home").join(gadget_id),
        gadget_archive: root
            .join("app-data/gadgets")
            .join(format!("{gadget_id}.torchsnap")),
    }
}

fn options(args: &[&str]) -> CommandOptions {
    CommandOptions {
        args: args.iter().map(|arg| arg.to_string()).collect(),
        cwd: None,
        env: vec![],
        stdin: None,
        timeout_ms: Some(5_000),
        max_output_bytes: None,
    }
}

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
        "../../../../gadgets/app-torchsnap-awake/manifest.toml"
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

/// Runs `run_child_with_caps` the way `CommandCap::run` does, but
/// with a watchdog: a hang in the code under test fails the test
/// instead of blocking the suite.
#[cfg(unix)]
async fn run_raw(
    binary: &str,
    args: &[&str],
    stdin: Option<Vec<u8>>,
    timeout_ms: u64,
    max_output_bytes: u64,
) -> Result<CommandResult, CommandCapError> {
    let call = run_child_with_caps(
        raw_call(binary, args, stdin, timeout_ms, max_output_bytes),
        tokio::sync::oneshot::channel().1,
    );
    tokio::time::timeout(tokio::time::Duration::from_secs(15), call)
        .await
        .expect("the call outlived the watchdog, so the ceiling does not hold")
}

/// A call of `binary` in `/` with an empty environment.
#[cfg(unix)]
fn raw_call(
    binary: &str,
    args: &[&str],
    stdin: Option<Vec<u8>>,
    timeout_ms: u64,
    max_output_bytes: u64,
) -> ChildCall {
    ChildCall {
        binary: binary.to_owned(),
        program: resolve_program(binary, &macos_profile().search_path),
        args: args.iter().map(|arg| arg.to_string()).collect(),
        cwd: PathBuf::from("/"),
        env: vec![],
        stdin,
        timeout_ms,
        max_output_bytes,
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn stdin_larger_than_the_pipe_buffer_reaches_a_child_that_echoes_it() {
    let stdin = vec![b'x'; 16 << 20];

    let result = run_raw("/bin/cat", &[], Some(stdin), 10_000, 32 << 20)
        .await
        .expect("cat echoes the input");

    assert_eq!(result.exit_code, Some(0));
    assert_eq!(result.stdout.len(), 16 << 20);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_child_that_never_reads_stdin_is_stopped_at_the_timeout() {
    let stdin = vec![b'x'; 1 << 20];

    let result = run_raw("/bin/sleep", &["20"], Some(stdin), 300, 1024).await;

    assert!(
        matches!(result, Err(CommandCapError::TimedOut)),
        "{result:?}"
    );
}

/// Runs `script` in a shell that first notes its pid on a fifo, and
/// returns the call's result. The clock is paused, and the call is
/// polled once and then left alone until the shell has exited, so the
/// readers find all of the shell's output in the pipes when the call goes
/// on. The drain grace then passes on the paused clock instead of half a
/// second of real time.
#[cfg(unix)]
async fn run_after_the_shell_exited(script: &str) -> Result<CommandResult, CommandCapError> {
    let scratch = tempfile::TempDir::new().expect("tempdir");
    let fifo = scratch.path().join("talk");
    make_fifo(&fifo);
    let fifo_arg = fifo.to_string_lossy().into_owned();
    let noted = format!("exec 3> \"$1\"; echo $$ >&3; exec 3>&-; {script}");
    let mut call = std::pin::pin!(run_child_with_caps(
        raw_call(
            "/bin/sh",
            &["-c", &noted, "sh", &fifo_arg],
            None,
            10_000,
            1024
        ),
        tokio::sync::oneshot::channel().1,
    ));

    poll_once(call.as_mut()).await;
    let listener = listen(fifo);
    let pid = hear_pid(&listener).await;
    assert_eq!(
        exited_unreaped(pid).await,
        ChildEnd {
            code: libc::CLD_EXITED,
            status: 0
        },
        "the shell exits by itself"
    );
    call.await
}

/// A process the command started still holds the pipes when the drain
/// grace ends. The command's own status and the output it wrote are
/// the result; the call does not report a timeout for a command that
/// exited.
#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn a_background_process_holding_stdout_does_not_hold_the_call() {
    let result = run_after_the_shell_exited("sleep 20 & echo done")
        .await
        .expect("the shell exited, so its status is the result");

    assert_eq!(result.exit_code, Some(0));
    assert_eq!(result.stdout, b"done\n");
    assert!(result.output_incomplete);
}

#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn a_background_process_holding_only_stderr_keeps_what_both_pipes_delivered() {
    let result = run_after_the_shell_exited("echo out; echo err >&2; sleep 20 >/dev/null &")
        .await
        .expect("the shell exited, so its status is the result");

    assert_eq!(result.exit_code, Some(0));
    assert_eq!(result.stdout, b"out\n");
    assert_eq!(result.stderr, b"err\n");
    assert!(result.output_incomplete);
}

/// The stdout reader ends at the first byte past the cap even though
/// its pipe stays open, so the overflow is known while the stderr
/// reader still waits for the background process.
#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn too_much_output_while_a_background_process_holds_a_pipe_is_output_too_large() {
    let result = run_after_the_shell_exited("head -c 2000 /dev/zero; sleep 20 >/dev/null &").await;

    assert!(
        matches!(result, Err(CommandCapError::OutputTooLarge(..))),
        "{result:?}"
    );
}

/// Pins the flag against being set on every result.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_command_that_lets_go_of_its_pipes_has_complete_output() {
    let result = run_raw("/bin/sh", &["-c", "echo done"], None, 10_000, 1024)
        .await
        .expect("the shell runs");

    assert_eq!(result.stdout, b"done\n");
    assert!(!result.output_incomplete);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_child_that_exits_without_reading_stdin_reports_the_write_error() {
    let stdin = vec![b'x'; 1 << 20];

    let result = run_raw("/usr/bin/true", &[], Some(stdin), 10_000, 1024).await;

    assert!(
        matches!(result, Err(CommandCapError::SpawnFailed { .. })),
        "{result:?}"
    );
}

/// The write fails while the child still runs, so the call ends on the
/// failed write and not on the child's exit or the timeout.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_child_that_closes_stdin_and_keeps_running_reports_the_write_error() {
    let stdin = vec![b'x'; 1 << 20];

    let result = run_raw(
        "/bin/sh",
        &["-c", "exec 0<&-; exec sleep 20"],
        Some(stdin),
        10_000,
        1024,
    )
    .await;

    match result {
        Err(CommandCapError::SpawnFailed { message, source }) => {
            assert_eq!(message, "writing stdin");
            assert!(source.is_some(), "the write error is kept as the cause");
        }
        other => panic!("expected SpawnFailed, got {other:?}"),
    }
}

// ─── waiting for the child, not for the clock ─────────
//
// A test that must hold on a loaded machine waits for what the child
// reports on a fifo, and leaves the call unpolled meanwhile: an
// unpolled call sends no signal and passes no grace, as on a runtime
// that is slow to come back to it.

/// How long a test waits for a child before it fails. It only ends a
/// test that would otherwise hang, so it is generous.
#[cfg(unix)]
const CHILD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

#[cfg(unix)]
fn make_fifo(path: &std::path::Path) {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).expect("path has no NUL");
    // SAFETY: `c_path` is a valid NUL-terminated string.
    let made = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
    assert_eq!(made, 0, "mkfifo failed");
}

/// Runs the blocking `wait` and returns what it returns, failing with
/// `what` after `CHILD_TIMEOUT`. The guard is real time, so a paused
/// clock does not end it early.
#[cfg(unix)]
async fn wait_blocking<T: Send + 'static>(
    what: &'static str,
    wait: impl FnOnce() -> T + Send + 'static,
) -> T {
    tokio::task::spawn_blocking(move || {
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            torchsnap_base::best_effort::discard(
                done_tx.send(wait()),
                "a test that gave up no longer listens",
            );
        });
        done_rx.recv_timeout(CHILD_TIMEOUT).expect(what)
    })
    .await
    .expect("the waiting task does not panic")
}

/// What a test hears from a script on a fifo.
#[cfg(unix)]
#[derive(Debug, PartialEq)]
enum Heard {
    /// A line the script wrote.
    Line(String),
    /// The end of the file: every process that held the write end has
    /// exited.
    End,
}

#[cfg(unix)]
type Listener = std::sync::Arc<std::sync::Mutex<std::sync::mpsc::Receiver<Heard>>>;

/// Reads `fifo` on a thread of its own and passes on what it hears.
/// The open blocks until the script opens the write end.
#[cfg(unix)]
fn listen(fifo: PathBuf) -> Listener {
    use std::io::BufRead;
    let (heard_tx, heard_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let file = std::fs::File::open(&fifo).expect("open the fifo");
        for line in std::io::BufReader::new(file).lines() {
            let line = line.expect("read the fifo");
            heard_tx.send(Heard::Line(line)).expect("the test listens");
        }
        heard_tx.send(Heard::End).expect("the test listens");
    });
    std::sync::Arc::new(std::sync::Mutex::new(heard_rx))
}

#[cfg(unix)]
async fn hear(listener: &Listener, what: &'static str) -> Heard {
    let listener = std::sync::Arc::clone(listener);
    wait_blocking(what, move || {
        listener
            .lock()
            .expect("one hear at a time")
            .recv()
            .expect("the listener sends the end before it stops")
    })
    .await
}

/// The process id a script wrote as its next line.
#[cfg(unix)]
async fn hear_pid(listener: &Listener) -> i32 {
    match hear(listener, "the script notes its pid").await {
        Heard::Line(pid) => pid.parse().expect("a process id"),
        Heard::End => panic!("the script ended before it noted its pid"),
    }
}

/// How a child ended, as `waitid` reports it: `code` is `CLD_EXITED`
/// with the exit status, or `CLD_KILLED` with the signal.
#[cfg(unix)]
#[derive(Debug, PartialEq)]
struct ChildEnd {
    code: i32,
    status: i32,
}

/// Waits until the child `pid` has exited and leaves it unreaped, so
/// that the call under test collects its status on its next poll.
#[cfg(unix)]
async fn exited_unreaped(pid: i32) -> ChildEnd {
    wait_blocking("the child exits", move || {
        let pid = libc::id_t::try_from(pid).expect("a process id is positive");
        loop {
            // SAFETY: `siginfo_t` is plain data, valid as all zeros.
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            // SAFETY: `info` is a valid out-pointer; WNOWAIT leaves the
            // child waitable.
            let waited =
                unsafe { libc::waitid(libc::P_PID, pid, &mut info, libc::WEXITED | libc::WNOWAIT) };
            if waited == 0 {
                return ChildEnd {
                    code: info.si_code,
                    // SAFETY: `waitid` filled `info` for a child, so the
                    // status field is the one set.
                    status: unsafe { info.si_status() },
                };
            }
            let error = std::io::Error::last_os_error();
            assert_eq!(
                error.kind(),
                std::io::ErrorKind::Interrupted,
                "waitid {pid}: {error}"
            );
        }
    })
    .await
}

/// Polls `call` once and leaves it pending; it must not end.
#[cfg(unix)]
async fn poll_once<F>(mut call: std::pin::Pin<&mut F>)
where
    F: Future,
    F::Output: std::fmt::Debug,
{
    std::future::poll_fn(|cx| {
        if let std::task::Poll::Ready(outcome) = call.as_mut().poll(cx) {
            panic!("the call ended on a single poll: {outcome:?}");
        }
        std::task::Poll::Ready(())
    })
    .await;
}

// ─── no process outlives the call ─────────────────────

/// The shell exits at once, but the `sleep` it started holds the pipes,
/// so the call is still draining them when its ceiling passes. The
/// clock is paused and the call left unpolled until the shell is
/// waitable; the ceiling's poll reaps the shell before it looks at the
/// clock, so the timeout comes after the reap however slow the machine
/// is.
#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn a_timeout_after_the_child_was_reaped_still_ends_its_group() {
    let scratch = tempfile::TempDir::new().expect("tempdir");
    let fifo = scratch.path().join("talk");
    make_fifo(&fifo);
    let fifo_arg = fifo.to_string_lossy().into_owned();
    let ceiling_ms = 300;
    // The `sleep` keeps the fifo open, so the fifo ends when the
    // group's last process is gone.
    let script = "exec 3> \"$1\"; echo $$ >&3; sleep 1000 & echo x";
    let mut call = std::pin::pin!(run_child_with_caps(
        raw_call(
            "/bin/sh",
            &["-c", script, "sh", &fifo_arg],
            None,
            ceiling_ms,
            1024
        ),
        tokio::sync::oneshot::channel().1,
    ));

    poll_once(call.as_mut()).await;
    // The shell waits in `exec 3>` until the fifo has a reader, so it
    // cannot exit, and be reaped, within the poll that spawns it.
    let listener = listen(fifo);
    let pid = hear_pid(&listener).await;
    assert_eq!(
        exited_unreaped(pid).await,
        ChildEnd {
            code: libc::CLD_EXITED,
            status: 0
        },
        "the shell exits by itself before the ceiling"
    );
    tokio::time::advance(tokio::time::Duration::from_millis(ceiling_ms)).await;
    let result = call.await;

    assert!(
        matches!(result, Err(CommandCapError::TimedOut)),
        "{result:?}"
    );
    assert_eq!(
        hear(&listener, "the group ends").await,
        Heard::End,
        "the shell's group outlived the timeout"
    );
}

/// The shell notes its pid, starts a `sleep` that holds none of the
/// call's pipes, and exits. The call is left unpolled after its spawn
/// until the shell is waitable, so the readers have reached the end of
/// their files before the drain grace starts, however slow the machine
/// is.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_detached_process_does_not_outlive_a_normal_exit() {
    let scratch = tempfile::TempDir::new().expect("tempdir");
    let fifo = scratch.path().join("talk");
    make_fifo(&fifo);
    let fifo_arg = fifo.to_string_lossy().into_owned();
    // The shell applies the redirections before it forks, so the
    // background process never holds the call's pipes. Redirecting
    // inside the forked process leaves a window in which it does.
    // The `sleep` keeps the fifo open, so the fifo ends when it is gone.
    let script = "exec 3> \"$1\"; echo $$ >&3; { sleep 1000 & } </dev/null >/dev/null 2>&1; exit 0";
    let mut call = std::pin::pin!(run_child_with_caps(
        raw_call(
            "/bin/sh",
            &["-c", script, "sh", &fifo_arg],
            None,
            10_000,
            1024
        ),
        tokio::sync::oneshot::channel().1,
    ));

    poll_once(call.as_mut()).await;
    // The shell waits in `exec 3>` until the fifo has a reader, so it
    // cannot exit, and be reaped, within the poll that spawns it.
    let listener = listen(fifo);
    let pid = hear_pid(&listener).await;
    assert_eq!(
        exited_unreaped(pid).await,
        ChildEnd {
            code: libc::CLD_EXITED,
            status: 0
        },
        "the shell exits by itself"
    );
    let result = call.await;

    let result = result.expect("the shell exits normally");
    assert_eq!(result.exit_code, Some(0));
    assert_eq!(
        hear(&listener, "the detached process ends").await,
        Heard::End,
        "the detached process outlived the call"
    );
}

// ─── the drain of the pipes ───────────────────────────

/// A reader task that reaches the end of its pipe after `after`, or never.
fn reader_ending_after(
    after: Option<tokio::time::Duration>,
) -> tokio::task::JoinHandle<std::io::Result<()>> {
    tokio::spawn(async move {
        match after {
            Some(after) => tokio::time::sleep(after).await,
            None => std::future::pending().await,
        }
        Ok(())
    })
}

#[tokio::test(start_paused = true)]
async fn readers_at_the_end_of_their_pipes_end_the_drain_at_once() {
    let started = tokio::time::Instant::now();
    let mut stdout = reader_ending_after(Some(tokio::time::Duration::ZERO));
    let mut stderr = reader_ending_after(Some(tokio::time::Duration::ZERO));

    let drained = drain_pipes(&mut stdout, &mut stderr).await;

    assert!(drained.is_some());
    assert_eq!(started.elapsed(), tokio::time::Duration::ZERO);
}

/// A reader the runtime had not polled yet when the grace ended is not a
/// process that holds its pipe: a stalled machine ends the grace's timer
/// and the reader's wake-up in the same turn, in either order.
#[tokio::test(start_paused = true)]
async fn a_reader_the_runtime_polls_just_after_the_grace_still_counts() {
    let just_after = PIPE_DRAIN_GRACE + tokio::time::Duration::from_millis(10);
    let mut stdout = reader_ending_after(Some(just_after));
    let mut stderr = reader_ending_after(Some(tokio::time::Duration::ZERO));

    let drained = drain_pipes(&mut stdout, &mut stderr).await;

    assert!(drained.is_some(), "the reader ended 10 ms after the grace");
}

#[tokio::test(start_paused = true)]
async fn a_pipe_that_stays_open_ends_the_drain_with_nothing() {
    let started = tokio::time::Instant::now();
    let mut stdout = reader_ending_after(Some(tokio::time::Duration::ZERO));
    let mut stderr = reader_ending_after(None);

    let drained = drain_pipes(&mut stdout, &mut stderr).await;

    assert!(drained.is_none());
    assert_eq!(started.elapsed(), PIPE_DRAIN_GRACE + READER_CATCH_UP);
}

// ─── what a pipe reader keeps ─────────────────────────

/// A reader that yields `bytes`, then fails.
struct FailsAfter {
    bytes: Option<Vec<u8>>,
}

impl tokio::io::AsyncRead for FailsAfter {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.bytes.take() {
            Some(bytes) => {
                buf.put_slice(&bytes);
                std::task::Poll::Ready(Ok(()))
            }
            None => std::task::Poll::Ready(Err(std::io::Error::other("the pipe broke"))),
        }
    }
}

/// Feeds `bytes` through a pipe that stays open after them, which is
/// how the reader of a held pipe looks, and returns what was captured
/// once the reader finished or, when it did not, as it stands.
async fn captured_from(bytes: &[u8], cap: u64) -> Captured {
    use tokio::io::AsyncWriteExt;
    let (mut writer, reader) = tokio::io::duplex(64 * 1024);
    let capture = SharedCapture::default();
    let reading = tokio::spawn(read_capped(reader, cap, std::sync::Arc::clone(&capture)));
    writer.write_all(bytes).await.expect("the pipe takes it");
    // Closing the pipe is the end of file the reader waits for. An
    // overflowing reader has already returned and the close is no news
    // to it.
    drop(writer);
    reading
        .await
        .expect("the reader does not panic")
        .expect("the pipe reads");
    take_capture(&capture, None)
}

#[tokio::test]
async fn output_of_exactly_the_cap_does_not_overflow() {
    let captured = captured_from(&[b'x'; 1024], 1024).await;

    assert_eq!(captured.bytes.len(), 1024);
    assert!(!captured.overflowed);
}

#[tokio::test]
async fn one_byte_past_the_cap_overflows_and_is_cut_to_the_cap() {
    let captured = captured_from(&[b'x'; 1025], 1024).await;

    assert_eq!(captured.bytes.len(), 1024);
    assert!(captured.overflowed);
}

#[tokio::test]
async fn a_reader_that_fails_leaves_what_it_read_in_the_capture() {
    let capture = SharedCapture::default();
    let reader = FailsAfter {
        bytes: Some(b"partial".to_vec()),
    };

    let outcome = read_capped(reader, 1024, std::sync::Arc::clone(&capture)).await;

    assert!(outcome.is_err());
    assert_eq!(capture.lock().unwrap().bytes, b"partial");
    // A failed reader's output is not reported, as before.
    let reported = take_capture(&capture, Some(Ok(outcome)));
    assert!(reported.bytes.is_empty());
}

// ─── the awaited twin ─────────────────────────────────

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

// ─── a child that holds back the terminate signal ─────
//
// A child that the terminate signal ends at once can be gone before
// the poll that sent the signal checks on it, and that poll then reaps
// it, so nothing is left to look at. A shell trap does not hold the
// signal back reliably: bash 3.2, macOS's `sh`, can leave a trapped
// signal pending while it blocks in `wait`. The child is therefore the
// test binary itself, running `term_helper` alone.

/// Names the directory with `term_helper`'s fifos `talk` and `go`. Set
/// only for the child that `firing_the_kill_...` starts.
#[cfg(unix)]
const TERM_HELPER_DIR: &str = "TORCHSNAP_TEST_TERM_HELPER_DIR";

#[cfg(unix)]
const TERM_HELPER_TEST: &str = "caps::command::tests::term_helper";

/// The libtest arguments that run `term_helper` alone.
#[cfg(unix)]
const TERM_HELPER_ARGS: [&str; 3] = ["--exact", TERM_HELPER_TEST, "--test-threads=1"];

/// The write end of the pipe on which `term_helper`'s handler reports
/// the terminate signal.
#[cfg(unix)]
static TERM_HEARD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

#[cfg(unix)]
extern "C" fn note_term(_signal: libc::c_int) {
    let fd = TERM_HEARD.load(std::sync::atomic::Ordering::Relaxed);
    // SAFETY: `write` is async-signal-safe, and the byte outlives the
    // call.
    unsafe { libc::write(fd, [1u8].as_ptr().cast(), 1) };
}

/// The child of `firing_the_kill_...`; in every other run of the suite
/// it returns at once. Its handler catches the terminate signal, so the
/// signal does not end it on arrival, and reports it on a pipe. A mask
/// would not do: it belongs to one thread, and the harness has others.
/// The helper notes its pid on `talk`, waits for a line on `go`, then
/// for the handler's report, and ends itself by the terminate signal
/// with the default action restored.
#[cfg(unix)]
#[test]
fn term_helper() {
    use std::io::{BufRead, Read, Write};
    use std::os::fd::FromRawFd;

    let Some(dir) = std::env::var_os(TERM_HELPER_DIR) else {
        return;
    };
    let dir = PathBuf::from(dir);

    let mut heard = [0; 2];
    // SAFETY: `heard` has room for the two descriptors.
    let piped = unsafe { libc::pipe(heard.as_mut_ptr()) };
    assert_eq!(piped, 0, "pipe: {}", std::io::Error::last_os_error());
    TERM_HEARD.store(heard[1], std::sync::atomic::Ordering::Relaxed);
    // SAFETY: `sigaction` is plain data, valid as all zeros, and the
    // handler calls only `write`.
    let installed = unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        let handler: extern "C" fn(libc::c_int) = note_term;
        action.sa_sigaction = handler as libc::sighandler_t;
        action.sa_flags = libc::SA_RESTART;
        libc::sigaction(libc::SIGTERM, &action, std::ptr::null_mut())
    };
    assert_eq!(
        installed,
        0,
        "sigaction: {}",
        std::io::Error::last_os_error()
    );

    let mut talk = std::fs::OpenOptions::new()
        .write(true)
        .open(dir.join("talk"))
        .expect("open talk");
    writeln!(talk, "{}", std::process::id()).expect("note the pid");
    let go = std::fs::File::open(dir.join("go")).expect("open go");
    let mut line = String::new();
    std::io::BufReader::new(go)
        .read_line(&mut line)
        .expect("wait for go");
    // SAFETY: the read end is open and owned by nothing else.
    let mut heard_read = unsafe { std::fs::File::from_raw_fd(heard[0]) };
    heard_read
        .read_exact(&mut [0u8])
        .expect("wait for the terminate signal");

    // SAFETY: both take plain integers; `raise` signals this thread,
    // and the default action ends the process.
    unsafe {
        libc::signal(libc::SIGTERM, libc::SIG_DFL);
        libc::raise(libc::SIGTERM);
    }
    unreachable!("the terminate signal ends the helper");
}

/// A cap like `cap_with_spawn_base`'s that may also run `term_helper`,
/// with its fifos below `fifo_root`.
#[cfg(unix)]
fn term_helper_cap(
    root: &std::path::Path,
    fifo_root: &std::path::Path,
) -> (CommandCap, PathBuf, String) {
    use argv_matcher::CompiledArgvConstraint as C;
    let base = root.join("spawn-base");
    std::fs::create_dir_all(&base).expect("spawn base");
    let binary = std::env::current_exe()
        .expect("the test binary's path")
        .to_string_lossy()
        .into_owned();
    let cap = CommandCap::from_compiled_rules(
        vec![CompiledCommandRule {
            binary: binary.clone(),
            argv: TERM_HELPER_ARGS
                .iter()
                .map(|arg| C::Literal((*arg).into()))
                .collect(),
            cwd: None,
            env: vec![(
                TERM_HELPER_DIR.into(),
                C::PathUnder(fifo_root.canonicalize().expect("canonical fifo root")),
            )],
            bounds: Default::default(),
        }],
        gadget_paths(root, "spawner").gadget_data,
    )
    .with_spawn_base(base.clone());
    (cap, base, binary)
}

/// The kill sends the group a terminate signal, which ends the child.
/// The child holds the signal back until the test has seen the call
/// stay pending after the poll that sent it; the call is then left
/// unpolled until the child has exited, so no kill signal can follow,
/// and the dirs are checked after the child is gone.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn firing_the_kill_ends_the_child_and_keeps_the_dirs_until_it_has_exited() {
    let scratch = tempfile::TempDir::new().expect("tempdir");
    let root = tempfile::TempDir::new().expect("tempdir");
    let (cap, base, helper) = term_helper_cap(root.path(), scratch.path());
    let talk = scratch.path().join("talk");
    let go = scratch.path().join("go");
    make_fifo(&talk);
    make_fifo(&go);
    let mut opts = options(&TERM_HELPER_ARGS);
    opts.env = vec![(
        TERM_HELPER_DIR.into(),
        scratch.path().to_string_lossy().into_owned(),
    )];
    opts.timeout_ms = Some(60_000);
    let (future, kill) = cap.start(&helper, opts).expect("the helper starts");
    let mut call = std::pin::pin!(future);
    let listener = listen(talk);

    let pid = tokio::select! {
        outcome = call.as_mut() => panic!("the call ended before the kill: {outcome:?}"),
        pid = hear_pid(&listener) => pid,
    };
    assert_eq!(entries(&base).len(), 1, "the dirs exist while it runs");
    kill.send(()).expect("the future still listens");
    poll_once(call.as_mut()).await;
    wait_blocking("the helper takes the go", move || {
        use std::io::Write;
        let mut go = std::fs::OpenOptions::new()
            .write(true)
            .open(go)
            .expect("open go");
        writeln!(go, "go").expect("send the go");
    })
    .await;

    assert_eq!(hear(&listener, "the child exits").await, Heard::End);
    assert_eq!(
        exited_unreaped(pid).await,
        ChildEnd {
            code: libc::CLD_KILLED,
            status: libc::SIGTERM
        },
        "the terminate signal ended the child"
    );
    assert_eq!(entries(&base).len(), 1, "the dirs outlast the child");
    let ended = tokio::time::timeout(CHILD_TIMEOUT, call)
        .await
        .expect("the kill ends the call");

    assert!(ended.is_err(), "a killed command is no result: {ended:?}");
    // SAFETY: signal 0 only asks whether the process exists.
    let exists = unsafe { libc::kill(pid, 0) } == 0;
    assert!(!exists, "the call did not reap the child {pid}");
    assert_eq!(entries(&base), Vec::<String>::new());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn dropping_the_future_without_a_kill_ends_the_child() {
    let scratch = tempfile::TempDir::new().expect("tempdir");
    let root = tempfile::TempDir::new().expect("tempdir");
    let (cap, _base) = cap_with_spawn_base(root.path());
    let fifo = scratch.path().join("alive");
    make_fifo(&fifo);
    // `exec` makes `sleep` the child itself, holding the fifo's write
    // end: the read below sees the end of the file only when it dies.
    let script = format!("exec 3> '{}'; exec sleep 30", fifo.display());
    let mut opts = options(&["-c", &script]);
    opts.timeout_ms = Some(60_000);
    let (future, _kill) = cap.start("/bin/sh", opts).expect("sh starts");
    let task = tokio::spawn(future);
    let (opened_tx, opened_rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut file = std::fs::File::open(&fifo).expect("open the fifo");
        opened_tx.send(()).expect("the test listens");
        let mut sink = Vec::new();
        file.read_to_end(&mut sink)
            .expect("read until the writers are gone");
    });
    opened_rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the child opened the fifo");

    task.abort();
    torchsnap_base::best_effort::discard(task.await, "the aborted task ends with a cancellation");

    let (done_tx, done_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        reader.join().expect("the reader ends");
        done_tx.send(()).expect("the test listens");
    });
    done_rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the child survived the drop of its future");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_kill_fired_before_the_spawn_starts_no_child() {
    let scratch = tempfile::TempDir::new().expect("tempdir");
    let root = tempfile::TempDir::new().expect("tempdir");
    let (cap, base) = cap_with_spawn_base(root.path());
    let witness = scratch.path().join("ran");
    let script = format!("echo ran > '{}'", witness.display());
    let (future, kill) = cap
        .start("/bin/sh", options(&["-c", &script]))
        .expect("sh starts");
    kill.send(()).expect("the future still listens");

    let result = future.await;

    assert!(result.is_err(), "{result:?}");
    assert!(!witness.exists(), "a child was spawned after the kill");
    assert_eq!(entries(&base), Vec::<String>::new());
}
