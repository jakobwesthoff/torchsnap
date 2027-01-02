// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::super::test_support::*;
use super::super::*;
use super::*;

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

/// The attack on macOS, where the data folder lies below
/// `~/Library/Application Support/`: the gadget writes the file and has a
/// granted program read it.
#[test]
fn a_fixed_path_into_a_folder_with_a_space_is_rejected() {
    let outer = tempfile::TempDir::new().expect("tempdir");
    let root = outer.path().join("Application Support");
    std::fs::create_dir(&root).expect("folder with a space");
    let file = app_data(&root).join("gadget-home/w/x.conf");
    let file = file.display();
    let values = [
        format!("{file}"),
        format!("--config={file}"),
        format!("-c{file}"),
        format!("--config {file} --quiet"),
        format!("/etc:{file}"),
        format!("file://{file}"),
        format!("http://localhost:{file}"),
    ];

    let loaded: Vec<String> = values
        .iter()
        .flat_map(|value| {
            [
                format!("argv = [{{ kind = \"literal\", value = \"{value}\" }}]"),
                format!("argv = [{{ kind = \"enum\", values = [\"{value}\"] }}]"),
            ]
        })
        .filter(|body| load_error(&root, body) == "loaded")
        .collect();

    assert_eq!(loaded, Vec::<String>::new());

    let env = format!(
        "[permissions.command.env]\nX = {{ kind = \"literal\", value = \"--config={file}\" }}"
    );
    let error = load_error(&root, &env);
    assert!(error.contains("the gadget can write"), "{error}");
}

#[test]
fn a_fixed_path_with_a_space_elsewhere_loads() {
    let outer = tempfile::TempDir::new().expect("tempdir");
    let root = outer.path().join("Application Support");
    std::fs::create_dir(&root).expect("folder with a space");
    app_data(&root);

    let body = format!(
        "argv = [{{ kind = \"literal\", value = \"--config={}\" }}]",
        root.join("Other App/x.conf").display()
    );

    assert_eq!(load_error(&root, &body), "loaded");
}

/// No check at a call looks at a fixed value, so one that leads nowhere yet
/// is refused at load.
#[cfg(unix)]
#[test]
fn a_fixed_path_through_a_dangling_symlink_is_rejected() {
    let root = tempfile::TempDir::new().expect("tempdir");
    app_data(root.path());
    let link = root.path().join("link");
    std::os::unix::fs::symlink(root.path().join("missing"), &link).expect("link");

    let error = load_error(
        root.path(),
        &format!(
            "argv = [{{ kind = \"literal\", value = \"{}/x\" }}]",
            link.display()
        ),
    );

    assert!(error.contains("cannot be resolved"), "{error}");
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
