// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_test_support::log_capture::capture;

// =========================================================
// Bundle fixtures
//
// Each test builds bundles in a temporary directory. Its path
// lies under /var/folders, which has no `Applications` folder,
// so a fixture passes the folder check only when the test puts
// it below an `Applications` folder of its own.
// =========================================================

/// Create `<root>/<relative>/Contents/Info.plist` holding `info`
/// and return the bundle path.
fn write_bundle(root: &Path, relative: &str, info: plist::Dictionary) -> PathBuf {
    let bundle = root.join(relative);
    let contents = bundle.join("Contents");
    std::fs::create_dir_all(&contents).expect("temporary directory is writable");
    plist::to_file_xml(contents.join("Info.plist"), &plist::Value::Dictionary(info))
        .expect("temporary directory is writable");
    bundle
}

fn plist_with_name(name: &str) -> plist::Dictionary {
    let mut info = plist::Dictionary::new();
    info.insert("CFBundleName".into(), name.into());
    info
}

fn names(apps: &[DiscoveredApp]) -> Vec<&str> {
    apps.iter().map(|app| app.name.as_str()).collect()
}

#[test]
fn a_top_level_app_is_listed_with_its_plist_metadata() {
    let root = tempfile::tempdir().expect("temporary directory can be created");
    let mut info = plist_with_name("Safari");
    info.insert("CFBundleDisplayName".into(), "Safari Display".into());
    info.insert("CFBundleIdentifier".into(), "com.apple.Safari".into());
    let bundle = write_bundle(root.path(), "Applications/Safari.app", info);

    let apps = apps_from_bundle_paths(std::slice::from_ref(&bundle));

    assert_eq!(apps.len(), 1);
    let app = &apps[0];
    assert_eq!(app.name, "Safari Display");
    assert_eq!(app.path, bundle);
    assert_eq!(app.bundle_id.as_deref(), Some("com.apple.Safari"));
    assert_eq!(app.id, bundle.to_string_lossy());
    assert!(app.keywords.is_empty());
}

#[test]
fn the_name_falls_back_to_cfbundlename() {
    let root = tempfile::tempdir().expect("temporary directory can be created");
    let bundle = write_bundle(
        root.path(),
        "Applications/Notes.app",
        plist_with_name("Notes Name"),
    );

    let apps = apps_from_bundle_paths(&[bundle]);

    assert_eq!(names(&apps), ["Notes Name"]);
    assert_eq!(apps[0].bundle_id, None);
}

#[test]
fn the_name_falls_back_to_the_file_stem() {
    let root = tempfile::tempdir().expect("temporary directory can be created");
    let bundle = write_bundle(
        root.path(),
        "Applications/Plain Tool.app",
        plist::Dictionary::new(),
    );

    let apps = apps_from_bundle_paths(&[bundle]);

    assert_eq!(names(&apps), ["Plain Tool"]);
}

#[test]
fn a_bundle_outside_an_applications_folder_is_skipped() {
    let root = tempfile::tempdir().expect("temporary directory can be created");
    let bundle = write_bundle(root.path(), "Downloads/Stray.app", plist_with_name("Stray"));

    let apps = apps_from_bundle_paths(&[bundle]);

    assert!(apps.is_empty(), "listed: {:?}", names(&apps));
}

#[test]
fn a_plist_that_cannot_be_read_keeps_the_parse_error_as_its_source() {
    let root = tempfile::tempdir().expect("temporary directory can be created");
    let broken = root.path().join("Applications/Broken.app");
    std::fs::create_dir_all(broken.join("Contents")).expect("temporary directory is writable");
    std::fs::write(broken.join("Contents/Info.plist"), "not a plist").expect("writable");

    let error = try_discover_app(&broken).expect_err("the plist is garbage");

    assert!(
        error.downcast_ref::<plist::Error>().is_some(),
        "the plist error is a source: {error:#}"
    );
    assert!(
        text(&error).starts_with("read the Info.plist of"),
        "{error:#}"
    );
}

#[test]
fn a_skipped_bundle_is_logged_with_its_path_and_cause() {
    let root = tempfile::tempdir().expect("temporary directory can be created");
    let broken = root.path().join("Applications/Broken.app");
    std::fs::create_dir_all(&broken).expect("temporary directory is writable");

    let records = capture(|| {
        apps_from_bundle_paths(std::slice::from_ref(&broken));
    });

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0].level, log::Level::Warn);
    assert!(
        records[0].message.contains("Broken.app") && records[0].message.contains("Info.plist"),
        "{}",
        records[0].message
    );
}

#[test]
fn a_bundle_without_a_readable_plist_is_skipped() {
    let root = tempfile::tempdir().expect("temporary directory can be created");
    let broken = root.path().join("Applications/Broken.app");
    std::fs::create_dir_all(&broken).expect("temporary directory is writable");
    let valid = write_bundle(
        root.path(),
        "Applications/Valid.app",
        plist_with_name("Valid"),
    );

    let apps = apps_from_bundle_paths(&[broken, valid]);

    assert_eq!(names(&apps), ["Valid"]);
}

#[test]
fn menu_bar_and_background_apps_stay_listed() {
    let root = tempfile::tempdir().expect("temporary directory can be created");
    let mut menu_bar = plist_with_name("Menu Bar");
    menu_bar.insert("LSUIElement".into(), true.into());
    let mut menu_bar_string = plist_with_name("Menu Bar String");
    menu_bar_string.insert("LSUIElement".into(), "1".into());
    let mut background = plist_with_name("Background");
    background.insert("LSBackgroundOnly".into(), true.into());
    let bundles = [
        write_bundle(root.path(), "Applications/Menu Bar.app", menu_bar),
        write_bundle(
            root.path(),
            "Applications/Menu Bar String.app",
            menu_bar_string,
        ),
        write_bundle(root.path(), "Applications/Background.app", background),
    ];

    let apps = apps_from_bundle_paths(&bundles);

    assert_eq!(names(&apps), ["Menu Bar", "Menu Bar String", "Background"]);
}

#[test]
fn an_app_in_contents_applications_of_a_bundle_outside_applications_stays_listed() {
    let root = tempfile::tempdir().expect("temporary directory can be created");
    let finder = write_bundle(
        root.path(),
        "CoreServices/Finder.app",
        plist_with_name("Finder"),
    );
    let airdrop = write_bundle(
        &finder,
        "Contents/Applications/AirDrop.app",
        plist_with_name("AirDrop"),
    );

    let apps = apps_from_bundle_paths(&[finder, airdrop]);

    assert_eq!(names(&apps), ["AirDrop"]);
}

// =========================================================
// Bundles nested in other apps
// =========================================================

/// Build a chain of nested bundles, each path relative to the
/// bundle before it (the first relative to a fresh temporary
/// directory), name each after its file stem, and return the
/// names `apps_from_bundle_paths` lists.
fn listed_names_of_chain(chain: &[&str]) -> Vec<String> {
    let root = tempfile::tempdir().expect("temporary directory can be created");
    let mut parent = root.path().to_owned();
    let mut bundles = Vec::new();
    for relative in chain {
        let stem = Path::new(relative)
            .file_stem()
            .expect("chain entries name a bundle")
            .to_string_lossy()
            .into_owned();
        let bundle = write_bundle(&parent, relative, plist_with_name(&stem));
        bundles.push(bundle.clone());
        parent = bundle;
    }

    apps_from_bundle_paths(&bundles)
        .into_iter()
        .map(|app| app.name)
        .collect()
}

#[test]
fn a_login_item_inside_an_app_is_skipped() {
    let listed = listed_names_of_chain(&[
        "Applications/Foo.app",
        "Contents/Library/LoginItems/Foo Login.app",
    ]);

    assert_eq!(listed, ["Foo"], "helper listed");
}

#[test]
fn a_helper_inside_a_framework_in_an_app_is_skipped() {
    let listed = listed_names_of_chain(&[
        "Applications/Foo.app",
        "Contents/Frameworks/Foo Framework.framework/Versions/A/Helpers/Foo Helper.app",
    ]);

    assert_eq!(listed, ["Foo"], "helper listed");
}

#[test]
fn an_app_in_a_subfolder_of_contents_applications_is_skipped() {
    let listed = listed_names_of_chain(&[
        "Applications/Foo.app",
        "Contents/Applications/Extras/Bar.app",
    ]);

    assert_eq!(listed, ["Foo"], "helper listed");
}

#[test]
fn an_app_inside_a_helper_is_skipped() {
    let listed = listed_names_of_chain(&[
        "Applications/Foo.app",
        "Contents/Library/LoginItems/Bar.app",
        "Contents/Applications/Baz.app",
    ]);

    assert_eq!(listed, ["Foo"], "helper listed");
}

#[test]
fn an_app_in_contents_applications_stays_listed() {
    let listed = listed_names_of_chain(&[
        "Applications/Xcode.app",
        "Contents/Applications/Instruments.app",
    ]);

    assert_eq!(listed, ["Xcode", "Instruments"]);
}

#[test]
fn an_app_in_contents_developer_applications_stays_listed() {
    let listed = listed_names_of_chain(&[
        "Applications/Xcode.app",
        "Contents/Developer/Applications/Simulator.app",
    ]);

    assert_eq!(listed, ["Xcode", "Simulator"]);
}

#[test]
fn an_app_nested_through_two_applications_folders_stays_listed() {
    let listed = listed_names_of_chain(&[
        "Applications/Outer.app",
        "Contents/Applications/Middle.app",
        "Contents/Applications/Inner.app",
    ]);

    assert_eq!(listed, ["Outer", "Middle", "Inner"]);
}

#[test]
fn a_top_level_app_is_no_embedded_helper() {
    assert!(!is_embedded_helper(Path::new("/Applications/Safari.app")));
}

#[test]
fn a_folder_merely_named_like_an_app_is_no_host_bundle() {
    assert!(!is_embedded_helper(Path::new(
        "/Applications/Old.app.backup/Bar.app"
    )));
}

#[test]
fn an_app_directly_in_contents_is_an_embedded_helper() {
    assert!(is_embedded_helper(Path::new(
        "/Applications/Foo.app/Contents/Bar.app"
    )));
}

#[test]
fn an_app_directly_in_an_applications_folder_of_an_app_is_no_embedded_helper() {
    assert!(!is_embedded_helper(Path::new(
        "/Applications/Foo.app/Applications/Bar.app"
    )));
}

#[test]
fn an_app_below_a_helper_is_an_embedded_helper() {
    assert!(is_embedded_helper(Path::new(
        "/Applications/Foo.app/Contents/Library/LoginItems/Bar.app/Contents/Applications/Baz.app"
    )));
}

#[test]
fn a_helper_with_a_non_utf8_name_is_an_embedded_helper() {
    use std::os::unix::ffi::OsStrExt;

    let path = Path::new("/Applications/Foo.app/Contents/Library/LoginItems")
        .join(OsStr::from_bytes(b"\xff.app"));

    assert!(is_embedded_helper(&path));
}

// =========================================================
// Discovery that ends with no application
// =========================================================

/// The error of a discovery that must have failed.
fn error_of(result: anyhow::Result<Vec<DiscoveredApp>>) -> anyhow::Error {
    match result {
        Ok(apps) => panic!("discovery succeeded with {:?}", names(&apps)),
        Err(error) => error,
    }
}

/// An error and its causes on one line.
fn text(error: &anyhow::Error) -> String {
    format!("{error:#}")
}

#[test]
fn no_spotlight_output_is_an_error() {
    let result = discover_from(|| Ok(Vec::new()));

    let error = error_of(result);
    assert!(
        text(&error).contains("of 0 Spotlight results"),
        "message: {error:#}"
    );
}

#[test]
fn only_paths_outside_applications_folders_is_an_error() {
    let root = tempfile::tempdir().expect("temporary directory can be created");
    let stray = write_bundle(root.path(), "Downloads/Stray.app", plist_with_name("Stray"));

    let result = discover_from(|| Ok(vec![stray]));

    error_of(result);
}

#[test]
fn only_embedded_helpers_is_an_error() {
    let helper = PathBuf::from("/Applications/Foo.app/Contents/Library/LoginItems/Foo Login.app");

    let result = discover_from(|| Ok(vec![helper]));

    error_of(result);
}

#[test]
fn only_unreadable_bundles_is_an_error() {
    let root = tempfile::tempdir().expect("temporary directory can be created");
    let broken = root.path().join("Applications/Broken.app");
    std::fs::create_dir_all(&broken).expect("temporary directory is writable");

    let result = discover_from(|| Ok(vec![broken]));

    error_of(result);
}

#[test]
fn the_error_counts_the_dropped_results() {
    let paths = vec![
        PathBuf::from("/Users/someone/Downloads/Stray.app"),
        PathBuf::from("/Applications/Foo.app/Contents/Library/LoginItems/Foo Login.app"),
    ];

    let result = discover_from(|| Ok(paths));

    let error = error_of(result);
    assert!(
        text(&error).contains("no application bundle left of 2 Spotlight results"),
        "message: {error:#}"
    );
}

#[test]
fn a_failing_query_keeps_its_context() {
    let result = discover_from(|| Err(anyhow::anyhow!("mdfind exited with 1")));

    let error = error_of(result);
    let chain = text(&error);
    assert!(
        chain.contains("query Spotlight for application bundles"),
        "message: {chain}"
    );
    assert!(chain.contains("mdfind exited with 1"), "message: {chain}");
}

#[test]
fn the_live_spotlight_index_lists_installed_apps() {
    let apps = MacAppDiscovery
        .applications()
        .expect("Spotlight indexes the Mac's applications");

    assert!(
        apps.iter().any(|app| app.name == "Safari"),
        "{} apps, no Safari",
        apps.len()
    );
    assert!(
        apps.iter()
            .all(|app| app.path.extension() == Some(OsStr::new("app")))
    );
}

#[test]
fn one_valid_app_among_dropped_paths_is_a_success() {
    let root = tempfile::tempdir().expect("temporary directory can be created");
    let valid = write_bundle(
        root.path(),
        "Applications/Valid.app",
        plist_with_name("Valid"),
    );
    let stray = PathBuf::from("/Users/someone/Downloads/Stray.app");

    let apps = discover_from(|| Ok(vec![stray, valid])).expect("one app is left");

    assert_eq!(names(&apps), ["Valid"]);
}

// =========================================================
// Time-limited commands
//
// These tests run real short-lived processes. Where a test
// depends on wall time, the limit and the process length differ
// by a factor of at least 25, except in the kill test, whose 2 s
// limit leaves the child time to write its pid and whose
// `sleep 5` must outlast limit plus reap grace.
// =========================================================

fn sh(script: &str) -> Command {
    let mut command = Command::new("sh");
    command.args(["-c", script]);
    command
}

#[test]
fn a_run_inside_the_limit_returns_its_output() {
    let output = output_within(&mut sh("sleep 0.2; printf ok"), Duration::from_secs(10))
        .expect("the run ends inside the limit");

    assert!(output.status.success());
    assert_eq!(output.stdout, b"ok");
}

#[test]
fn a_failing_status_and_stderr_are_returned() {
    let output = output_within(&mut sh("echo oops >&2; exit 3"), Duration::from_secs(10))
        .expect("a failing exit is not an error here");

    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stderr, b"oops\n");
}

#[test]
fn a_missing_program_is_an_error_with_context() {
    let result = output_within(
        &mut Command::new("torchsnap-test-no-such-tool"),
        Duration::from_secs(10),
    );

    let error = result.expect_err("the program does not exist");
    assert!(
        text(&error).contains("spawn torchsnap-test-no-such-tool process"),
        "message: {error:#}"
    );
    assert!(
        error.downcast_ref::<io::Error>().is_some(),
        "the OS error is a source: {error:#}"
    );
}

#[test]
fn output_larger_than_the_pipe_buffer_arrives_whole() {
    let output = output_within(
        Command::new("head").args(["-c", "1048576", "/dev/zero"]),
        Duration::from_secs(10),
    )
    .expect("the run ends inside the limit");

    assert_eq!(output.stdout.len(), 1_048_576);
}

#[test]
fn stderr_larger_than_the_pipe_buffer_does_not_block_the_run() {
    let output = output_within(
        &mut sh("head -c 1048576 /dev/zero >&2; head -c 1048576 /dev/zero"),
        Duration::from_secs(10),
    )
    .expect("the run ends inside the limit");

    assert_eq!(output.stderr.len(), 1_048_576);
    assert_eq!(output.stdout.len(), 1_048_576);
}

#[test]
fn a_run_past_the_limit_is_an_error() {
    let result = output_within(&mut sh("sleep 5"), Duration::from_millis(100));

    let error = result.expect_err("the run outlasts the limit");
    assert!(
        text(&error).contains("did not finish within"),
        "message: {error:#}"
    );
}

#[test]
fn a_run_past_the_limit_is_killed_and_reaped() {
    let root = tempfile::tempdir().expect("temporary directory can be created");
    let pid_file = root.path().join("pid");
    let mut command = sh(r#"echo $$ > "$1"; exec sleep 5"#);
    command.arg("sh").arg(&pid_file);

    let started = Instant::now();
    let result = output_within(&mut command, Duration::from_secs(2));
    let elapsed = started.elapsed();

    assert!(result.is_err(), "the run outlasts the limit");
    let pid: i32 = std::fs::read_to_string(&pid_file)
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .expect("child never wrote its pid");
    // A zombie still answers signal 0, so ESRCH proves the reap.
    // SAFETY: signal 0 only checks that the process exists.
    let alive = unsafe { libc::kill(pid, 0) } == 0;
    assert!(!alive, "child {pid} is still there");
    assert!(
        elapsed < Duration::from_secs(4),
        "returned after {elapsed:?}, so the child was waited for, not killed"
    );
}

/// `script` leaves a background `sleep` that holds one pipe open
/// after the shell has exited.
fn assert_a_held_pipe_is_an_error(script: &str) {
    let started = Instant::now();
    let result = output_within(&mut sh(script), Duration::from_millis(200));

    let error = result.expect_err("output came back with a pipe still open");
    assert!(
        text(&error).contains("did not finish within"),
        "message: {error:#}"
    );
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[test]
fn a_stdout_pipe_held_open_after_exit_is_an_error() {
    assert_a_held_pipe_is_an_error("sleep 5 2>/dev/null & exit 0");
}

#[test]
fn a_stderr_pipe_held_open_after_exit_is_an_error() {
    assert_a_held_pipe_is_an_error("sleep 5 >/dev/null & exit 0");
}

/// A reader whose `read` fails.
struct FailingReader;

impl Read for FailingReader {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("pipe broke"))
    }
}

/// A reader whose `read` panics.
struct PanickingReader;

impl Read for PanickingReader {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        panic!("reader panics on purpose");
    }
}

#[test]
fn a_failing_reader_is_an_error_naming_the_program() {
    let reader = drain(FailingReader);
    while !reader.is_finished() {
        thread::yield_now();
    }

    let error = finished_bytes(reader, "x").expect_err("the read failed");

    let chain = text(&error);
    assert!(chain.contains("read x output"), "message: {chain}");
    assert!(chain.contains("pipe broke"), "message: {chain}");
    assert!(
        error.downcast_ref::<io::Error>().is_some(),
        "the OS error is a source: {chain}"
    );
}

#[test]
fn a_panicking_reader_is_an_error_naming_the_program() {
    let reader = drain(PanickingReader);
    while !reader.is_finished() {
        thread::yield_now();
    }

    let error = finished_bytes(reader, "x").expect_err("the reader panicked");

    assert!(
        text(&error).contains("reader thread of x panicked"),
        "message: {error:#}"
    );
}

#[test]
fn query_lines_become_paths_and_empty_lines_are_dropped() {
    let paths = query_command(
        &mut sh(r"printf '/Applications/A.app\n\n/Applications/B.app\n'"),
        Duration::from_secs(10),
    )
    .expect("the command succeeds");

    assert_eq!(
        paths,
        [
            PathBuf::from("/Applications/A.app"),
            PathBuf::from("/Applications/B.app")
        ]
    );
}

#[test]
fn a_failing_query_carries_its_stderr() {
    let error = query_command(
        &mut sh("echo no index >&2; exit 1"),
        Duration::from_secs(10),
    )
    .expect_err("the command fails");

    let chain = text(&error);
    assert!(chain.contains("sh exited with"), "message: {chain}");
    assert!(chain.contains("no index"), "message: {chain}");
}

#[test]
fn query_output_that_is_not_utf8_is_an_error() {
    let error = query_command(&mut sh(r"printf '\377'"), Duration::from_secs(10))
        .expect_err("0xff is not UTF-8");

    assert!(
        text(&error).contains("decode sh output as UTF-8"),
        "message: {error:#}"
    );
    assert!(
        error.downcast_ref::<std::string::FromUtf8Error>().is_some(),
        "the decode error is a source: {error:#}"
    );
}

#[test]
fn a_query_past_the_limit_is_an_error() {
    let error = query_command(&mut sh("sleep 5"), Duration::from_millis(100))
        .expect_err("the run outlasts the limit");

    assert!(
        text(&error).contains("did not finish within"),
        "message: {error:#}"
    );
}
