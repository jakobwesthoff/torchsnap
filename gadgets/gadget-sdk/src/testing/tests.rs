// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::{Path, PathBuf};

use super::*;
use crate::torchsnap::host::assets::AssetsError;
use crate::torchsnap::host::clipboard::ClipboardError;
use crate::torchsnap::host::command_types::CommandError;
use crate::torchsnap::host::filesystem::FsError;
use crate::torchsnap::host::http_types::{HttpError, HttpMethod, HttpRequest};
use crate::torchsnap::host::opener::OpenerError;
use crate::torchsnap::host::path_resolver::ResolveError;
use crate::torchsnap::host::website_metadata::{CacheEntry, WebsiteMetadataError};
use crate::{
    assets, clipboard, command, filesystem, frecency, http, opener, path_resolver, platform,
    settings, sql_storage, website_metadata_host,
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn request(url: &str) -> HttpRequest {
    HttpRequest {
        url: url.to_owned(),
        method: HttpMethod::Get,
        headers: Vec::new(),
        body: None,
        timeout_ms: None,
        max_body_size: None,
        insecure_tls: false,
    }
}

fn response(status: u16, body: &str) -> HttpResponse {
    HttpResponse {
        status,
        headers: Vec::new(),
        body: body.as_bytes().to_vec(),
    }
}

// ---- clipboard and opener ---------------------------------

#[test]
fn clipboard_writes_are_recorded_in_order() {
    let fakes = fakes();
    clipboard::write_text("one").expect("the fake takes the write");
    clipboard::write_text("two").expect("the fake takes the write");
    assert_eq!(fakes.clipboard_text().as_deref(), Some("two"));
    assert_eq!(fakes.clipboard_writes(), ["one", "two"]);
}

#[test]
fn a_failing_clipboard_refuses_the_write_and_keeps_nothing() {
    let fakes = fakes();
    fakes.fail_clipboard(true);
    let error = clipboard::write_text("x").expect_err("the switch makes the write fail");
    assert!(
        matches!(error, ClipboardError::BackendFailure(_)),
        "{error:?}"
    );
    assert_eq!(fakes.clipboard_text(), None);
}

#[test]
fn the_opener_records_each_kind_of_call() {
    let fakes = fakes();
    opener::open_url("https://example.com").expect("recorded");
    opener::open_path("/tmp/a").expect("recorded");
    opener::reveal_path("/tmp/b").expect("recorded");
    assert_eq!(
        fakes.opened(),
        [
            Opened::Url("https://example.com".into()),
            Opened::Path("/tmp/a".into()),
            Opened::Reveal("/tmp/b".into()),
        ]
    );
}

#[test]
fn a_failing_opener_refuses_every_call() {
    let fakes = fakes();
    fakes.fail_opener(true);
    assert!(matches!(
        opener::open_url("https://example.com"),
        Err(OpenerError::BackendFailure(_))
    ));
    assert!(opener::open_path("/tmp/a").is_err());
    assert!(opener::reveal_path("/tmp/a").is_err());
    assert!(fakes.opened().is_empty());
}

// ---- settings, frecency, platform -------------------------

#[test]
fn a_setting_reads_back_as_the_json_that_was_stored() {
    let fakes = fakes();
    assert_eq!(settings::get::<u32>("retentionDays"), None);
    fakes.set_setting("retentionDays", "30");
    assert_eq!(settings::get::<u32>("retentionDays"), Some(30));
    assert_eq!(settings::get_or("missing", 7_u32), 7);
}

#[test]
fn frecency_is_on_and_empty_until_the_test_says_otherwise() {
    let fakes = fakes();
    assert!(frecency::is_enabled());
    assert!(frecency::top_items(5).is_empty());
    fakes.set_frecency(
        true,
        vec![
            frecency_item("a", 9),
            frecency_item("b", 5),
            frecency_item("c", 1),
        ],
    );
    let top = frecency::top_items(2);
    assert_eq!(top.len(), 2);
    assert_eq!(top[0].item_id, "a");
    fakes.set_frecency(false, Vec::new());
    assert!(!frecency::is_enabled());
}

fn frecency_item(id: &str, score: u32) -> FrecencyItem {
    FrecencyItem {
        item_id: id.to_owned(),
        score,
    }
}

#[test]
fn the_platform_is_macos_on_apple_silicon_unless_set() {
    let fakes = fakes();
    assert!(matches!(platform::current_os(), Os::Macos));
    assert!(matches!(platform::current_arch(), Arch::Aarch64));
    fakes.set_platform(Os::Linux, Arch::X8664);
    assert!(matches!(platform::current_os(), Os::Linux));
    assert!(matches!(platform::current_arch(), Arch::X8664));
}

// ---- files, assets, path templates ------------------------

#[test]
fn a_file_the_test_put_there_can_be_read_and_measured() {
    let fakes = fakes();
    assert!(!filesystem::file_exists("/etc/token"));
    assert!(matches!(
        filesystem::read_file("/etc/token"),
        Err(FsError::NotFound)
    ));
    fakes.put_file("/etc/token", b"abc");
    assert!(filesystem::file_exists("/etc/token"));
    assert_eq!(
        filesystem::read_file("/etc/token").expect("present"),
        b"abc"
    );
    assert_eq!(filesystem::metadata("/etc/token").expect("present").size, 3);
    assert!(matches!(
        filesystem::metadata("/etc/other"),
        Err(FsError::NotFound)
    ));
}

#[test]
fn an_asset_read_is_recorded_and_a_missing_one_is_not_found() {
    let fakes = fakes();
    assert!(!assets::exists("assets/bang.json").expect("answers"));
    assert!(matches!(
        assets::read("assets/bang.json"),
        Err(AssetsError::NotFound)
    ));
    fakes.put_asset("assets/bang.json", b"[]");
    assert!(assets::exists("assets/bang.json").expect("answers"));
    assert_eq!(assets::read("assets/bang.json").expect("present"), b"[]");
    assert_eq!(
        fakes.assets_read(),
        ["assets/bang.json", "assets/bang.json"],
        "the miss and the hit are both reads"
    );
}

#[test]
fn a_path_template_resolves_its_variables() {
    let fakes = fakes();
    fakes.set_path_variable("xdg-config", "/home/me/.config");
    assert_eq!(
        path_resolver::resolve("${xdg-config}/ZeroTier/token").expect("known variable"),
        "/home/me/.config/ZeroTier/token"
    );
    assert_eq!(
        path_resolver::resolve("/plain").expect("no variable"),
        "/plain"
    );
}

#[test]
fn an_unknown_or_unterminated_variable_is_an_error_naming_it() {
    fakes();
    match path_resolver::resolve("${nope}/x") {
        Err(ResolveError::UnknownVariable(name)) => assert_eq!(name, "nope"),
        other => panic!("expected an unknown variable, got {other:?}"),
    }
    assert!(matches!(
        path_resolver::resolve("${open"),
        Err(ResolveError::Unterminated(_))
    ));
}

// ---- the services nobody can answer natively --------------

#[test]
fn an_http_request_without_a_canned_answer_is_not_faked() {
    let fakes = fakes();
    match http::fetch(&request("https://example.com/a")) {
        Err(HttpError::Other(text)) => {
            assert!(text.starts_with("not faked in this test"), "{text}");
        }
        other => panic!("expected the not-faked error, got {other:?}"),
    }
    assert_eq!(fakes.http_urls(), ["https://example.com/a"]);
}

#[test]
fn the_first_canned_http_answer_that_matches_the_url_wins() {
    let fakes = fakes();
    fakes.respond_http("http://localhost:9993/status", response(200, "ok"));
    fakes.respond_http("http://localhost:9993/", response(500, "later"));
    let first = http::fetch(&request("http://localhost:9993/status")).expect("canned");
    assert_eq!(
        (first.status, first.body.as_slice()),
        (200, b"ok".as_slice())
    );
    let second = http::fetch(&request("http://localhost:9993/network")).expect("canned");
    assert_eq!(second.status, 500);
}

#[test]
fn an_exact_http_answer_beats_an_earlier_prefix_answer() {
    let fakes = fakes();
    fakes.respond_http("http://localhost:9993/network", response(200, "list"));
    fakes.respond_http("http://localhost:9993/network/abc", response(200, "one"));
    let one = http::fetch(&request("http://localhost:9993/network/abc")).expect("canned");
    assert_eq!(one.body, b"one");
    let list = http::fetch(&request("http://localhost:9993/network")).expect("canned");
    assert_eq!(list.body, b"list");
}

#[test]
fn a_fetched_request_is_recorded_whole() {
    let fakes = fakes();
    fakes.respond_http("http://localhost:9993/", response(200, "ok"));
    let mut sent = request("http://localhost:9993/network/abc");
    sent.method = HttpMethod::Delete;
    sent.headers = vec![("X-ZT1-Auth".to_owned(), "secret".to_owned())];
    sent.body = Some(b"{}".to_vec());
    http::fetch(&sent).expect("canned");
    let [seen] = fakes.http_requests().try_into().expect("one request");
    assert!(matches!(seen.method, HttpMethod::Delete));
    assert_eq!(seen.headers, sent.headers);
    assert_eq!(seen.body.as_deref(), Some(b"{}".as_slice()));
}

#[test]
fn a_command_is_never_faked() {
    fakes();
    match command::run("osascript").invoke() {
        Err(CommandError::SpawnFailed(text)) => {
            assert!(text.starts_with("not faked in this test"), "{text}");
        }
        other => panic!("expected the not-faked error, got {other:?}"),
    }
}

#[test]
fn a_website_lookup_answers_what_the_test_set_and_is_not_faked_otherwise() {
    let fakes = fakes();
    match website_metadata_host::lookup("example.com", website_metadata_host::LookupMode::Blocking)
    {
        Err(WebsiteMetadataError::PermissionDenied(text)) => {
            assert!(text.starts_with("not faked in this test"), "{text}");
        }
        other => panic!("expected the not-faked error, got {other:?}"),
    }
    fakes.set_website(
        "example.com",
        LookupResult::Hit(CacheEntry {
            title: Some("Example".into()),
            description: None,
            favicon: None,
        }),
    );
    fakes.set_website("quiet.example", LookupResult::ReachableNoData);
    let hit =
        website_metadata_host::lookup("example.com", website_metadata_host::LookupMode::Cached)
            .expect("set by the test");
    assert!(matches!(hit, LookupResult::Hit(e) if e.title.as_deref() == Some("Example")));
    let none =
        website_metadata_host::lookup("quiet.example", website_metadata_host::LookupMode::Cached)
            .expect("set by the test");
    assert!(matches!(none, LookupResult::ReachableNoData));
}

// ---- logging ----------------------------------------------

#[test]
fn a_record_keeps_its_level_message_fields_and_duration() {
    let fakes = fakes();
    crate::logging::log(
        crate::logging::Level::Warn,
        "careful",
        &[crate::logging::field("n", &3_i64)],
        Some(12),
    );
    let records = fakes.take_logs();
    assert_eq!(records.len(), 1);
    assert!(matches!(records[0].level, crate::logging::Level::Warn));
    assert_eq!(records[0].message, "careful");
    assert_eq!(records[0].fields.len(), 1);
    assert_eq!(records[0].duration, Some(12));
    assert!(fakes.take_logs().is_empty(), "taking empties the list");
}

#[test]
fn the_host_takes_only_the_levels_the_test_allows() {
    let fakes = fakes();
    fakes.set_log_level(Some(crate::logging::Level::Warn));
    assert!(!crate::logging::enabled(crate::logging::Level::Info));
    assert!(crate::logging::enabled(crate::logging::Level::Error));
    fakes.set_log_level(None);
    assert!(!crate::logging::enabled(crate::logging::Level::Error));
}

// ---- sql storage ------------------------------------------

#[test]
fn the_sql_fake_runs_statements_and_hands_back_typed_rows() {
    fakes();
    let db = sql_storage::connection();
    db.execute(
        "CREATE TABLE t (a INTEGER, b TEXT, c REAL, d BLOB, e TEXT)",
        &[],
    )
    .expect("creates");
    let changed = db
        .execute(
            "INSERT INTO t VALUES (?1, ?2, ?3, ?4, NULL)",
            &[
                1_i64.into(),
                "two".into(),
                3.5_f64.into(),
                vec![4_u8].into(),
            ],
        )
        .expect("inserts");
    assert_eq!(changed, 1);
    let row = sql_storage::query_one(&db, "SELECT a, b, c, d, e FROM t", &[])
        .expect("selects")
        .expect("one row");
    assert_eq!(row.integer(0), Some(1));
    assert_eq!(row.text(1), Some("two"));
    assert_eq!(row.real(2), Some(3.5));
    assert_eq!(row.blob(3), Some([4_u8].as_slice()));
    assert!(row.is_null(4));
}

#[test]
fn a_bad_statement_is_an_error_text_not_a_panic() {
    fakes();
    let error = sql_storage::connection()
        .execute("SELEKT 1", &[])
        .expect_err("not SQL");
    assert!(!error.is_empty());
}

#[test]
fn two_connections_see_the_same_database() {
    fakes();
    let first = sql_storage::connection();
    first
        .execute("CREATE TABLE t (a INTEGER)", &[])
        .expect("creates");
    first
        .execute("INSERT INTO t VALUES (1)", &[])
        .expect("inserts");
    let second = sql_storage::connection();
    let rows = sql_storage::query_all(&second, "SELECT a FROM t", &[]).expect("selects");
    assert_eq!(rows.len(), 1);
}

#[test]
fn a_fresh_state_has_an_empty_database() {
    fakes();
    sql_storage::connection()
        .execute("CREATE TABLE t (a INTEGER)", &[])
        .expect("creates");
    fakes();
    let error = sql_storage::connection()
        .execute("INSERT INTO t VALUES (1)", &[])
        .expect_err("the table is gone with the old state");
    assert!(error.contains("no such table"), "{error}");
}

// ---- the manifest -----------------------------------------

#[test]
fn migrations_run_in_order_and_each_file_may_hold_several_statements() {
    fakes()
        .load_manifest(&fixture("sql-two-statements"))
        .expect("both files apply");
    let db = sql_storage::connection();
    let rows = sql_storage::query_all(&db, "SELECT body FROM notes", &[]).expect("selects");
    assert_eq!(
        rows[0].text(0),
        Some("seeded"),
        "the second file saw the first"
    );
    sql_storage::query_all(&db, "SELECT tag FROM tags", &[]).expect("the second file's table");
    let index = sql_storage::query_all(
        &db,
        "SELECT name FROM sqlite_master WHERE type = 'index' AND name = 'notes_body'",
        &[],
    )
    .expect("selects");
    assert_eq!(index.len(), 1, "the second statement of the first file ran");
}

#[test]
fn a_foreign_key_violation_is_refused() {
    fakes()
        .load_manifest(&fixture("sql-foreign-key"))
        .expect("applies");
    let error = sql_storage::connection()
        .execute("INSERT INTO child (parent_id) VALUES (99)", &[])
        .expect_err("no such parent");
    assert!(error.contains("FOREIGN KEY"), "{error}");
}

#[test]
fn a_missing_migration_file_is_an_error_naming_its_path() {
    let error = fakes()
        .load_manifest(&fixture("sql-missing-file"))
        .expect_err("the file is not there");
    assert!(error.contains("migrations/missing.sql"), "{error}");
}

#[test]
fn the_settings_table_of_the_manifest_seeds_the_settings_fake() {
    fakes()
        .load_manifest(&fixture("settings-seed"))
        .expect("loads");
    assert_eq!(settings::get::<bool>("enabledFlag"), Some(true));
    assert_eq!(settings::get::<u32>("retentionDays"), Some(30));
    assert_eq!(
        settings::get::<String>("greeting").as_deref(),
        Some("hello")
    );
}

#[test]
fn a_manifest_without_migrations_or_settings_changes_nothing() {
    fakes()
        .load_manifest(&fixture("no-migrations"))
        .expect("loads");
    assert_eq!(settings::get::<u32>("anything"), None);
}

#[test]
fn a_directory_without_a_manifest_changes_nothing() {
    fakes()
        .load_manifest(&fixture("nowhere"))
        .expect("no manifest is no error");
}

// ---- one state per thread ---------------------------------

#[test]
fn the_state_of_one_thread_is_invisible_to_another() {
    let fakes = fakes();
    fakes.set_setting("k", "1");
    clipboard::write_text("mine").expect("recorded");
    sql_storage::connection()
        .execute("CREATE TABLE t (a INTEGER)", &[])
        .expect("creates");

    std::thread::spawn(|| {
        let other = super::fakes();
        assert_eq!(other.clipboard_text(), None);
        assert_eq!(settings::get::<u32>("k"), None);
        assert!(
            sql_storage::connection()
                .execute("INSERT INTO t VALUES (1)", &[])
                .is_err(),
            "the other thread has no table t"
        );
    })
    .join()
    .expect("the other thread's assertions hold");

    assert_eq!(fakes.clipboard_text().as_deref(), Some("mine"));
}

#[test]
fn a_fresh_state_forgets_everything_the_thread_stored() {
    let fakes = fakes();
    fakes.set_setting("k", "1");
    clipboard::write_text("mine").expect("recorded");
    fakes.put_file("/f", b"x");
    let fakes = super::fakes();
    assert_eq!(fakes.clipboard_text(), None);
    assert_eq!(settings::get::<u32>("k"), None);
    assert!(!filesystem::file_exists("/f"));
}
