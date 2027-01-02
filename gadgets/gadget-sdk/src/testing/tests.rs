// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::{Path, PathBuf};

use super::state;
use super::*;
use crate::assets::AssetsError;
use crate::blobs::Blob;
use crate::clipboard::ClipboardError;
use crate::filesystem::FsError;
use crate::limits;
use crate::opener::OpenerError;
use crate::path_resolver::ResolveError;
use crate::platform::{Arch, Os};
use crate::sql_storage::{BeginMode, SqlError};
use crate::torchsnap::host::command::CommandOptions;
use crate::torchsnap::host::http::{HttpError, HttpMethod, HttpRequest, HttpResponse};
use crate::torchsnap::host::requests::StartError;
use crate::torchsnap::host::website_metadata::{LookupResult, WebsiteMetadataError};
use crate::website_metadata::{CacheEntry, Metadata};
use crate::{
    assets, clipboard, filesystem, frecency, opener, path_resolver, platform, settings, sql_storage,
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
        max_body_bytes: None,
        insecure_tls: false,
    }
}

fn command_options() -> CommandOptions {
    CommandOptions {
        args: Vec::new(),
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: None,
        max_output_bytes: None,
    }
}

// ---- clipboard and opener ---------------------------------

#[test]
fn clipboard_writes_are_recorded_in_order() {
    let fakes = fakes();
    clipboard::write(
        &[clipboard::ClipItem::text("one")],
        clipboard::WriteMarks::default(),
    )
    .expect("the fake takes the write");
    clipboard::write(
        &[clipboard::ClipItem::text("two")],
        clipboard::WriteMarks::default(),
    )
    .expect("the fake takes the write");
    assert_eq!(fakes.clipboard_text().as_deref(), Some("two"));
    let written: Vec<_> = fakes
        .clipboard_writes()
        .into_iter()
        .map(|write| write.contents)
        .collect();
    assert_eq!(
        written,
        [
            [(clipboard::ClipFormat::Text, b"one".to_vec())],
            [(clipboard::ClipFormat::Text, b"two".to_vec())],
        ]
    );
}

#[test]
fn a_stored_blob_is_written_to_the_clipboard() {
    let fakes = fakes();
    let database = sql_storage::connection();
    let transaction = database.begin(BeginMode::Immediate).expect("begins");
    transaction
        .put_blob("note", &Blob::from_bytes(b"hello"))
        .expect("stores");
    transaction.commit().expect("commits");
    let stored = database.open_blob("note").expect("opens").expect("stored");

    clipboard::write(
        &[clipboard::ClipItem::new(
            clipboard::ClipFormat::Text,
            stored,
        )],
        clipboard::WriteMarks::default(),
    )
    .expect("the fake takes the write");

    assert_eq!(fakes.clipboard_text().as_deref(), Some("hello"));
}

#[test]
fn a_failing_clipboard_refuses_the_write_and_keeps_nothing() {
    let fakes = fakes();
    fakes.fail_clipboard(true);
    let error = clipboard::write(
        &[clipboard::ClipItem::text("x")],
        clipboard::WriteMarks::default(),
    )
    .expect_err("the switch makes the write fail");
    assert!(matches!(error, ClipboardError::Other(_)), "{error:?}");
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
        Err(OpenerError::Other(_))
    ));
    assert!(opener::open_path("/tmp/a").is_err());
    assert!(opener::reveal_path("/tmp/a").is_err());
    assert!(fakes.opened().is_empty());
}

// ---- settings, frecency, platform -------------------------

#[test]
fn a_setting_reads_back_as_the_json_that_was_stored() {
    let fakes = fakes();
    assert_eq!(settings::get::<u32>("retention_days"), None);
    fakes.set_setting("retention_days", "30");
    assert_eq!(settings::get::<u32>("retention_days"), Some(30));
    assert_eq!(settings::get_or("missing", 7_u32), 7);
}

#[test]
fn frecency_is_on_and_empty_until_the_test_says_otherwise() {
    let fakes = fakes();
    assert!(frecency::is_enabled());
    assert!(frecency::top_items(None, 5).is_empty());
    fakes.set_frecency(
        true,
        vec![
            frecency_item("a", 9),
            frecency_item("b", 5),
            frecency_item("c", 1),
        ],
    );
    let top = frecency::top_items(None, 2);
    assert_eq!(top.len(), 2);
    assert_eq!(top[0].key, "a");
    fakes.set_frecency(false, Vec::new());
    assert!(!frecency::is_enabled());
}

fn frecency_item(id: &str, score: u32) -> crate::frecency::FrecencyItem {
    crate::frecency::FrecencyItem::new(id, score)
}

#[test]
fn the_platform_is_macos_on_apple_silicon_unless_set() {
    let fakes = fakes();
    assert!(matches!(platform::current_os(), Os::Macos));
    assert!(matches!(platform::current_arch(), Arch::Aarch64));
    fakes.set_platform(Os::Linux, Arch::X86_64);
    assert!(matches!(platform::current_os(), Os::Linux));
    assert!(matches!(platform::current_arch(), Arch::X86_64));
}

#[test]
fn the_local_time_is_the_epoch_in_utc_unless_set() {
    use crate::time::{LocalTime, local_now};

    let fakes = fakes();
    assert_eq!(
        local_now(),
        LocalTime {
            unix_seconds: 0,
            utc_offset_seconds: 0,
        }
    );
    fakes.set_local_now(1_796_774_400, 3600);
    assert_eq!(
        local_now(),
        LocalTime {
            unix_seconds: 1_796_774_400,
            utc_offset_seconds: 3600,
        }
    );
}

// ---- files, assets, path templates ------------------------

#[test]
fn a_file_the_test_put_there_can_be_read_and_measured() {
    let fakes = fakes();
    assert!(!filesystem::exists("/etc/token"));
    assert!(matches!(
        filesystem::read("/etc/token"),
        Err(FsError::NotFound)
    ));
    fakes.put_file("/etc/token", b"abc");
    assert!(filesystem::exists("/etc/token"));
    assert_eq!(filesystem::read("/etc/token").expect("present"), b"abc");
    assert_eq!(
        filesystem::metadata("/etc/token")
            .expect("present")
            .size_bytes,
        3
    );
    assert!(matches!(
        filesystem::metadata("/etc/other"),
        Err(FsError::NotFound)
    ));
}

#[test]
fn a_file_over_the_hosts_read_cap_is_refused_on_read_and_still_measured() {
    let fakes = fakes();
    fakes.put_file("/at-cap", &vec![0; limits::MAX_READ_BYTES as usize]);
    fakes.put_file("/over-cap", &vec![0; limits::MAX_READ_BYTES as usize + 1]);

    assert_eq!(
        filesystem::read("/at-cap").expect("at the cap").len(),
        limits::MAX_READ_BYTES as usize
    );
    match filesystem::read("/over-cap") {
        Err(FsError::TooLarge(limit)) => assert_eq!(limit, limits::MAX_READ_BYTES),
        other => panic!("expected the host's too-large refusal, got {other:?}"),
    }
    // The host refuses the read only; it looks the file up without reading.
    assert!(filesystem::exists("/over-cap"));
    assert_eq!(
        filesystem::metadata("/over-cap")
            .expect("measured")
            .size_bytes,
        limits::MAX_READ_BYTES + 1
    );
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

#[test]
fn an_unterminated_variable_reports_the_rest_from_its_dollar_sign_as_the_host_does() {
    fakes();
    match path_resolver::resolve("a/${open") {
        Err(ResolveError::Unterminated(rest)) => assert_eq!(rest, "${open"),
        other => panic!("expected an unterminated variable, got {other:?}"),
    }
}

#[test]
fn a_dollar_sign_without_a_brace_is_plain_text() {
    let fakes = fakes();
    fakes.set_path_variable("home", "/home/u");
    assert_eq!(
        path_resolver::resolve("$home/${home}/a$").expect("resolves"),
        "$home//home/u/a$"
    );
}

// ---- the services nobody can answer natively --------------

#[test]
fn a_started_http_request_is_recorded_whole() {
    let fakes = fakes();
    let mut sent = request("http://localhost:9993/network/abc");
    sent.method = HttpMethod::Delete;
    sent.headers = vec![("X-ZT1-Auth".to_owned(), "secret".to_owned())];
    sent.body = Some(b"{}".to_vec());
    crate::imports::http::start(&sent).expect("started");
    let [seen] = fakes.http_requests().try_into().expect("one request");
    assert!(matches!(seen.method, crate::http::HttpMethod::Delete));
    assert_eq!(seen.headers, sent.headers);
    assert_eq!(seen.body.as_deref(), Some(b"{}".as_slice()));
}

/// Start a request with `max_body_bytes`, finish it with a body of `len`
/// bytes and take what the gadget reads.
fn body_through_the_fake(
    max_body_bytes: Option<u64>,
    len: usize,
) -> Option<Result<HttpResponse, HttpError>> {
    let fakes = fakes();
    let mut sent = request("https://example.com/body");
    sent.max_body_bytes = max_body_bytes;
    let id = crate::imports::http::start(&sent).expect("started");
    fakes.finish_http(id, Ok(crate::http::HttpResponse::new(200, vec![b'x'; len])));
    crate::imports::http::take(id)
}

#[test]
fn a_body_over_the_hosts_cap_reaches_the_gadget_as_the_hosts_error() {
    let delivered =
        body_through_the_fake(None, limits::MAX_HTTP_BODY_BYTES as usize).expect("held");
    assert_eq!(
        delivered.expect("at the cap").body.len(),
        limits::MAX_HTTP_BODY_BYTES as usize
    );

    for max_body_bytes in [None, Some(u64::MAX)] {
        match body_through_the_fake(max_body_bytes, limits::MAX_HTTP_BODY_BYTES as usize + 1)
            .expect("held")
        {
            Err(HttpError::Other(text)) => assert_eq!(
                text,
                "response Content-Length (16777217 bytes) exceeds max size limit (16777216 bytes)",
                "{max_body_bytes:?}"
            ),
            other => panic!("{max_body_bytes:?}: expected the host's error, got {other:?}"),
        }
    }
}

#[test]
fn a_body_over_the_requests_own_limit_reaches_the_gadget_as_the_hosts_error() {
    let delivered = body_through_the_fake(Some(100), 100).expect("held");
    assert_eq!(delivered.expect("at the limit").body.len(), 100);

    match body_through_the_fake(Some(100), 101).expect("held") {
        Err(HttpError::Other(text)) => assert_eq!(
            text,
            "response Content-Length (101 bytes) exceeds max size limit (100 bytes)"
        ),
        other => panic!("expected the host's error, got {other:?}"),
    }
}

#[test]
fn a_website_lookup_answers_what_the_test_set_and_is_not_faked_otherwise() {
    let fakes = fakes();
    match crate::imports::website_metadata::lookup("example.com") {
        Err(WebsiteMetadataError::Other(text)) => {
            assert!(text.starts_with("not faked in this test"), "{text}");
        }
        other => panic!("expected the not-faked error, got {other:?}"),
    }
    fakes.set_website(
        "example.com",
        Metadata::Found(CacheEntry::new(Some("Example"), None, None)),
    );
    fakes.set_website("quiet.example", Metadata::NoData);
    let hit = crate::imports::website_metadata::lookup("example.com").expect("set by the test");
    assert!(matches!(hit, LookupResult::Hit(e) if e.title.as_deref() == Some("Example")));
    let none = crate::imports::website_metadata::lookup("quiet.example").expect("set by the test");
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
fn taking_the_messages_of_a_level_takes_every_record() {
    use crate::logging::Level;

    let fakes = fakes();
    crate::warn!("first");
    crate::error!("other");
    crate::warn!("second");

    assert_eq!(fakes.take_messages(Level::Warn), ["first", "second"]);
    assert!(fakes.take_logs().is_empty(), "the error record is gone too");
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
    let row = db
        .query_one("SELECT a, b, c, d, e FROM t", &[])
        .expect("selects")
        .expect("one row");
    assert_eq!(row.integer(0), Some(1));
    assert_eq!(row.text(1), Some("two"));
    assert_eq!(row.real(2), Some(3.5));
    assert_eq!(row.blob(3), Some([4_u8].as_slice()));
    assert!(row.is_null(4));
}

/// Filling 256 MiB would make a slow test, so the bound is read instead,
/// past the allowlists, which refuse `max_page_count` to a gadget.
#[test]
fn the_database_and_its_temporary_tables_have_the_host_s_size_bound() {
    fakes();
    let connection = host::sql_storage::shared_connection();
    let pages = |schema: &str| -> i64 {
        torchsnap_gadget_sql::size::as_host(&mut connection.borrow_mut(), |connection| {
            Ok(connection.pragma_query_value(Some(schema), "max_page_count", |row| row.get(0))?)
        })
        .expect("reads the bound")
    };
    let expected = i64::try_from(torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES / 4096)
        .expect("fits an i64");

    assert_eq!(pages("main"), expected);
    assert_eq!(pages("temp"), expected);
    assert_not_authorized("PRAGMA main.max_page_count");
}

/// Immediate, so that a lock another connection holds fails the begin and
/// not a write halfway through the closure.
#[test]
fn a_transaction_of_a_closure_takes_the_write_lock_at_its_begin() {
    fakes();
    let connection = host::sql_storage::shared_connection();

    let state = sql_storage::connection().transaction(|_| -> Result<_, SqlError> {
        Ok(connection
            .borrow()
            .transaction_state(None::<&str>)
            .expect("reads the state"))
    });

    assert_eq!(state, Ok(rusqlite::TransactionState::Write));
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
    let rows = second.query("SELECT a FROM t", &[]).expect("selects");
    assert_eq!(rows.len(), 1);
}

/// The words of an error a gadget reads, for the tests that look at what
/// the host says rather than at the case.
trait ErrorText {
    fn contains(&self, needle: &str) -> bool;
    fn starts_with(&self, prefix: &str) -> bool;
    fn is_empty(&self) -> bool;
}

impl ErrorText for sql_storage::SqlError {
    fn contains(&self, needle: &str) -> bool {
        self.to_string().contains(needle)
    }

    fn starts_with(&self, prefix: &str) -> bool {
        self.to_string().starts_with(prefix)
    }

    fn is_empty(&self) -> bool {
        self.to_string().is_empty()
    }
}

/// Asserts that `error` is `TooLarge` and its text starts with `prefix`,
/// which names the call.
#[track_caller]
fn assert_too_large(error: &sql_storage::SqlError, prefix: &str) {
    assert!(
        matches!(error, sql_storage::SqlError::TooLarge(text) if text.starts_with(prefix)),
        "{error:?}"
    );
}

/// The error of a query the fake must refuse.
fn refused(result: Result<Vec<sql_storage::Row>, sql_storage::SqlError>) -> sql_storage::SqlError {
    match result {
        Ok(rows) => panic!("expected a refusal, got {} rows", rows.len()),
        Err(error) => error,
    }
}

#[test]
fn a_result_over_the_hosts_cap_is_too_large() {
    let fakes = fakes();
    let db = sql_storage::connection();
    assert_eq!(
        state::with(|s| s.sql_result_bytes),
        limits::MAX_SQL_RESULT_BYTES,
        "a test that sets no bound gets the host's"
    );
    fakes.limit_sql_results(1_000);
    let rows = |count: usize| {
        db.query(
            &format!(
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c LIMIT {count}) \
                 SELECT zeroblob(100) FROM c"
            ),
            &[],
        )
    };

    assert_eq!(
        rows(3)
            .expect("300 bytes of rows are within the bound")
            .len(),
        3
    );
    assert_too_large(&refused(rows(20)), "query: ");
}

#[test]
fn a_value_over_the_hosts_cap_is_refused() {
    fakes();
    let db = sql_storage::connection();
    let error = refused(db.query(
        &format!("SELECT zeroblob({})", limits::MAX_SQL_VALUE_BYTES + 1),
        &[],
    ));
    assert_too_large(&error, "query: ");
    db.execute("CREATE TABLE t (b BLOB)", &[]).expect("creates");
    let error = db
        .execute(
            &format!(
                "INSERT INTO t VALUES (zeroblob({}))",
                limits::MAX_SQL_VALUE_BYTES + 1
            ),
            &[],
        )
        .expect_err("a stored value over the cap");
    assert_too_large(&error, "execute: ");
}

#[test]
fn a_statement_of_more_than_2000_columns_is_refused() {
    fakes();
    let db = sql_storage::connection();
    let columns = |count: usize| {
        (0..count)
            .map(|index| index.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    };
    db.query(&format!("SELECT {}", columns(2_000)), &[])
        .expect("2 000 columns");
    let error = refused(db.query(&format!("SELECT {}", columns(2_001)), &[]));
    assert!(error.contains("too many columns"), "{error}");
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

// ---- the host's SQL rules ---------------------------------

/// The fake refuses what the host's allowlists refuse, with SQLite's
/// "not authorized" as on the host.
#[track_caller]
fn assert_not_authorized(sql: &str) {
    let error = refused(sql_storage::connection().query(sql, &[]));
    assert!(error.contains("not authorized"), "{sql}: {error}");
}

#[test]
fn a_pragma_the_host_refuses_is_refused() {
    fakes();
    assert_not_authorized("PRAGMA temp_store = MEMORY");
    assert_not_authorized("PRAGMA cache_size = 100000");
    assert_not_authorized("PRAGMA journal_mode = OFF");
}

#[test]
fn recursive_triggers_can_be_turned_on() {
    fakes();
    let db = sql_storage::connection();
    let row = db
        .query_one("PRAGMA recursive_triggers", &[])
        .expect("reads the setting")
        .expect("one row");
    assert_eq!(row.integer(0), Some(0));
    db.execute("PRAGMA recursive_triggers = ON", &[])
        .expect("turns them on");
    db.execute("CREATE TABLE t (n)", &[]).expect("creates");
    db.execute(
        "CREATE TRIGGER t_fires AFTER INSERT ON t WHEN new.n < 3 \
         BEGIN INSERT INTO t VALUES (new.n + 1); END",
        &[],
    )
    .expect("creates the trigger");
    db.execute("INSERT INTO t VALUES (0)", &[])
        .expect("the trigger fires itself");
    let row = db
        .query_one("SELECT count(*) FROM t", &[])
        .expect("counts")
        .expect("one row");
    assert_eq!(row.integer(0), Some(4));
}

#[test]
fn a_process_wide_pragma_is_refused() {
    fakes();
    assert_not_authorized("PRAGMA hard_heap_limit");
}

#[test]
fn a_function_the_host_refuses_is_refused() {
    fakes();
    assert_not_authorized("SELECT rtreenode(1, NULL)");
    assert_not_authorized("SELECT sqlite_compileoption_get(0)");
}

#[test]
fn alter_table_adds_a_check_and_sets_not_null() {
    fakes();
    let db = sql_storage::connection();
    db.execute("CREATE TABLE h (a, b)", &[]).expect("creates");
    db.execute("INSERT INTO h VALUES ('short', 1)", &[])
        .expect("inserts");

    db.execute("ALTER TABLE h ADD CHECK (length(a) < 10)", &[])
        .expect("adds the check");
    db.execute("ALTER TABLE h ALTER COLUMN b SET NOT NULL", &[])
        .expect("sets NOT NULL");

    let error = db
        .execute("INSERT INTO h VALUES ('far too long', 2)", &[])
        .expect_err("the check holds");
    assert!(error.contains("CHECK constraint failed"), "{error}");
}

/// The host refuses a gadget's SQL that names SQLite's internal functions
/// for `ALTER TABLE`, which an added CHECK would otherwise run.
#[test]
fn a_statement_that_names_an_alter_function_is_refused() {
    fakes();
    for sql in [
        "SELECT sqlite_fail('x', 1)",
        "SELECT sqlite_add_constraint(NULL, NULL, NULL)",
        "SELECT sqlite_find_constraint(NULL, NULL)",
    ] {
        let error = refused(sql_storage::connection().query(sql, &[]));
        assert!(
            error.contains("a gadget's SQL may not name SQLite's internal function"),
            "{sql}: {error}"
        );
    }
}

/// The host runs the VACUUM a gadget asks for; its own `VACUUM` stays
/// refused.
/// The fake meets the host's rule on a full-text table's internal tables,
/// for a statement that indexes one and for one that makes a table one.
#[test]
fn the_fake_refuses_an_index_on_an_internal_table_of_a_full_text_table() {
    fakes();
    let db = sql_storage::connection();
    db.execute("CREATE VIRTUAL TABLE notes USING fts5(body)", &[])
        .expect("creates");

    let refused = db
        .execute("CREATE INDEX burn ON notes_data(length(hex(block)))", &[])
        .expect_err("the host refuses it");

    assert!(
        refused.contains("the index burn on notes_data is not allowed"),
        "{refused}"
    );
}

/// The name of the index is the gadget's own text, so the refusal that
/// quotes it after a rename is cut as every other SQL error text is.
#[test]
fn the_fake_cuts_the_refusal_that_quotes_a_huge_index_name() {
    use torchsnap_gadget_sql::failure::MAX_TEXT_BYTES;
    fakes();
    let db = sql_storage::connection();
    db.execute("CREATE VIRTUAL TABLE bar USING fts3(body)", &[])
        .expect("creates");
    db.execute(
        "CREATE TABLE foo_stat (id INTEGER PRIMARY KEY, value BLOB)",
        &[],
    )
    .expect("creates");
    // Far past the cap, and small enough for the schema row SQLite writes
    // for the index.
    let name = "x".repeat(100_000);
    db.execute(
        &format!("CREATE INDEX \"{name}\" ON foo_stat(length(hex(value)))"),
        &[],
    )
    .expect("no full-text table named foo exists yet");

    let refused = db
        .execute("ALTER TABLE bar RENAME TO foo", &[])
        .expect_err("the host refuses it after it ran")
        .to_string();

    assert!(
        refused.contains("is not allowed"),
        "the refusal is the host's: {refused:.200}"
    );
    assert!(
        refused.len() <= MAX_TEXT_BYTES,
        "the text is {} bytes",
        refused.len()
    );
}

#[test]
fn the_fake_refuses_a_rename_that_makes_an_indexed_table_an_internal_one() {
    fakes();
    let db = sql_storage::connection();
    db.execute("CREATE VIRTUAL TABLE bar USING fts3(body)", &[])
        .expect("creates");
    db.execute(
        "CREATE TABLE foo_stat (id INTEGER PRIMARY KEY, value BLOB)",
        &[],
    )
    .expect("creates");
    db.execute("CREATE INDEX burn ON foo_stat(length(hex(value)))", &[])
        .expect("no full-text table named foo exists yet");

    let refused = db
        .execute("ALTER TABLE bar RENAME TO foo", &[])
        .expect_err("the host refuses it after it ran");

    assert!(
        refused.contains("the index burn on foo_stat is not allowed"),
        "{refused}"
    );
}

/// The fake's database is in memory, so the test reads the setting that
/// overwrites deleted content, not the content.
#[test]
fn the_fake_overwrites_deleted_content() {
    fakes();
    let connection = host::sql_storage::shared_connection();

    let secure_delete = torchsnap_gadget_sql::size::as_host(&mut connection.borrow_mut(), |conn| {
        Ok(conn.query_row("PRAGMA secure_delete", [], |row| row.get::<_, i64>(0))?)
    })
    .expect("the host reads the pragma");

    assert_eq!(secure_delete, 1);
}

#[test]
fn a_vacuum_drops_the_free_pages() {
    fakes();
    let db = sql_storage::connection();
    db.execute("CREATE TABLE notes (body TEXT)", &[])
        .expect("creates");
    db.execute(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 500) \
         INSERT INTO notes SELECT printf('%.*c', 1024, 'x') FROM n",
        &[],
    )
    .expect("fills");
    db.execute("DELETE FROM notes", &[]).expect("empties");
    let free = |db: &sql_storage::SqlHandle| {
        db.query_one("PRAGMA freelist_count", &[])
            .expect("reads")
            .expect("one row")
            .integer(0)
    };
    assert!(free(&db) > Some(0));

    db.vacuum().expect("the host's VACUUM runs");

    assert_eq!(free(&db), Some(0));
    let refused = db.execute("VACUUM", &[]).expect_err("the gadget's own");
    assert!(refused.contains("authorization denied"), "{refused}");
}

#[test]
fn the_dbstat_table_is_refused() {
    fakes();
    assert_not_authorized("SELECT count(*) FROM dbstat");
}

#[test]
fn a_default_that_calls_a_refused_function_is_not_authorized() {
    fakes();
    let error = sql_storage::connection()
        .execute(
            "CREATE TABLE defaults (a, b DEFAULT (sqlite_compileoption_get(0)))",
            &[],
        )
        .expect_err("the default names sqlite_compileoption_get");
    assert!(
        error.contains("not authorized to use function: sqlite_compileoption_get"),
        "{error}"
    );
}

/// The connection replaces the function too, for the places where SQLite
/// calls one without asking the authorizer. Called here with the host's
/// authorizer in place of the gadget's.
#[test]
fn a_refused_function_that_reaches_sqlite_fails_with_the_hosts_text() {
    fakes();
    let connection = host::sql_storage::shared_connection();
    let ran = torchsnap_gadget_sql::size::as_host(&mut connection.borrow_mut(), |connection| {
        Ok(connection.execute_batch("SELECT sqlite_compileoption_get(0)")?)
    });

    let error = format!("{:#}", ran.expect_err("the replacement refuses the call"));
    assert!(
        error.contains("sqlite_compileoption_get() is not allowed in a gadget's SQL"),
        "{error}"
    );
}

#[test]
fn json_patch_json_pretty_and_unhex_run() {
    fakes();
    let row = sql_storage::connection()
        .query_one(
            "SELECT json_patch('{\"a\": 1}', '{\"b\": 2}'), json_pretty('[1]', '-'), \
         unhex('6869')",
            &[],
        )
        .expect("the functions run")
        .expect("one row");
    assert_eq!(row.text(0), Some("{\"a\":1,\"b\":2}"));
    assert_eq!(row.text(1), Some("[\n-1\n]"));
    assert_eq!(row.blob(2), Some(&b"hi"[..]));
}

#[test]
fn attach_is_refused() {
    fakes();
    let error = sql_storage::connection()
        .execute("ATTACH ':memory:' AS other", &[])
        .expect_err("the host refuses attaches");
    assert!(error.contains("not authorized"), "{error}");
}

/// A call with `count` arguments.
fn coalesce_of(count: usize) -> String {
    format!("SELECT coalesce({})", vec!["1"; count].join(", "))
}

#[test]
fn a_function_takes_at_most_127_arguments() {
    fakes();
    let db = sql_storage::connection();
    db.query(&coalesce_of(127), &[]).expect("127 arguments");
    let error = refused(db.query(&coalesce_of(128), &[]));
    assert!(error.contains("too many arguments"), "{error}");
}

#[test]
fn a_statement_takes_at_most_one_mib_of_sql() {
    fakes();
    let padding = " ".repeat(1024 * 1024);
    let error = refused(sql_storage::connection().query(&format!("SELECT 1{padding}"), &[]));
    assert_too_large(&error, "query: ");
}

/// A VALUES clause of `rows` rows, which SQLite compiles to two
/// instructions a row.
fn values(rows: usize) -> String {
    let rows = (0..rows)
        .map(|row| format!("({row})"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("VALUES {rows}")
}

/// The largest program SQLite compiles under the limit depends on its
/// allocator, so the rows keep a margin on both sides: 6 000 rows compile
/// to about 12 000 instructions, 20 000 rows to about 40 000.
#[test]
fn a_statement_of_more_than_16_384_instructions_is_too_large() {
    fakes();
    let db = sql_storage::connection();
    let count = |rows| format!("SELECT count(*) FROM ({})", values(rows));
    db.query(&count(6000), &[]).expect("below the limit");
    let error = refused(db.query(&count(20_000), &[]));
    assert_too_large(
        &error,
        &format!("query: {}", torchsnap_gadget_sql::limits::TOO_LARGE),
    );
}

/// SQLite's LIKE optimization applies only to its own `like` and `glob`,
/// and a LIKE that ignores case needs an index that ignores it too.
#[test]
fn a_like_or_glob_of_a_prefix_searches_an_index() {
    for (column, condition) in [("COLLATE NOCASE", "LIKE 'abc%'"), ("", "GLOB 'abc*'")] {
        fakes();
        let db = sql_storage::connection();
        db.execute(&format!("CREATE TABLE named (name TEXT {column})"), &[])
            .expect("creates the table");
        db.execute("CREATE INDEX named_name ON named (name)", &[])
            .expect("creates the index");
        let plan = db
            .query(
                &format!("EXPLAIN QUERY PLAN SELECT name FROM named WHERE name {condition}"),
                &[],
            )
            .expect("the plan");
        assert!(
            plan.iter()
                .any(|step| step
                    .text(3)
                    .is_some_and(|detail| detail.starts_with("SEARCH named")
                        && detail.contains("named_name"))),
            "{condition}: {:?}",
            plan.iter()
                .map(|step| step.text(3).map(str::to_owned))
                .collect::<Vec<_>>()
        );
    }
}

/// The host refuses it: SQLite re-registers its own `like` for it, and
/// when that fails it changes the `like` every connection shares.
#[test]
fn case_sensitive_like_is_refused() {
    fakes();
    let error = sql_storage::connection()
        .execute("PRAGMA case_sensitive_like = 1", &[])
        .expect_err("refused");
    assert!(error.contains("not authorized"), "{error}");
}

#[test]
fn rtreecheck_runs() {
    fakes();
    let db = sql_storage::connection();
    db.execute("CREATE VIRTUAL TABLE boxes USING rtree(id, x0, x1)", &[])
        .expect("creates the index");
    db.execute("INSERT INTO boxes VALUES (1, 0, 1)", &[])
        .expect("inserts a box");
    let row = db
        .query_one("SELECT rtreecheck('boxes')", &[])
        .expect("allowed")
        .expect("one row");
    assert_eq!(row.text(0), Some("ok"));
}

/// The checks of the database take time in proportion to it, and a
/// deadline stops them as any statement.
#[test]
fn quick_check_and_integrity_check_run() {
    fakes();
    let db = sql_storage::connection();
    db.execute("CREATE TABLE items (name TEXT)", &[])
        .expect("creates the table");
    for sql in [
        "PRAGMA quick_check",
        "PRAGMA integrity_check(1)",
        "SELECT * FROM pragma_integrity_check('items')",
    ] {
        let row = db
            .query_one(sql, &[])
            .unwrap_or_else(|error| panic!("{sql}: {error}"))
            .expect("one row");
        assert_eq!(row.text(0), Some("ok"), "{sql}");
    }
}

/// A call sends one statement; 100 000 of them fit its 1 MiB of SQL and
/// are refused without a stack frame for each.
#[test]
fn many_statements_in_one_call_are_refused_and_the_connection_goes_on() {
    fakes();
    let db = sql_storage::connection();
    let many = "SELECT(1);".repeat(100_000);

    let executed = db.execute(&many, &[]).expect_err("refused");
    let queried = refused(db.query(&many, &[]));

    assert!(
        executed.contains("Multiple statements provided"),
        "{executed}"
    );
    assert!(
        queried.contains("Multiple statements provided"),
        "{queried}"
    );
    let row = db
        .query_one("SELECT 7", &[])
        .expect("the connection goes on")
        .expect("one row");
    assert_eq!(row.integer(0), Some(7));
}

/// Tables `chain_0` to `chain_<links>`, each insert firing the next.
fn trigger_chain(links: usize) {
    let db = sql_storage::connection();
    for link in 0..=links {
        db.execute(&format!("CREATE TABLE chain_{link} (n)"), &[])
            .expect("creates a link");
    }
    for link in 0..links {
        db.execute(
            &format!(
                "CREATE TRIGGER chain_{link}_fires AFTER INSERT ON chain_{link} \
                 BEGIN INSERT INTO chain_{next} VALUES (1); END",
                next = link + 1
            ),
            &[],
        )
        .expect("creates a trigger");
    }
}

#[test]
fn triggers_fire_each_other_at_most_16_deep() {
    fakes();
    trigger_chain(16);
    sql_storage::connection()
        .execute("INSERT INTO chain_0 VALUES (1)", &[])
        .expect("16 levels");

    fakes();
    trigger_chain(17);
    let error = sql_storage::connection()
        .execute("INSERT INTO chain_0 VALUES (1)", &[])
        .expect_err("17 levels");
    assert!(error.contains("triggers nested too deep"), "{error}");
}

/// A gadget directory under the system's temporary directory whose one
/// migration is `sql`, for a migration too large to keep as a fixture.
fn gadget_with_migration(name: &str, sql: &str) -> PathBuf {
    gadget_with_migrations(name, &[sql])
}

/// A gadget directory under the system's temporary directory whose
/// migrations are `migrations`, in order.
fn gadget_with_migrations(name: &str, migrations: &[&str]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("torchsnap-sdk-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("migrations")).expect("creates the gadget directory");
    let files: Vec<String> = (1..=migrations.len())
        .map(|n| format!("migrations/{n:03}.sql"))
        .collect();
    let listed = files
        .iter()
        .map(|file| format!("\"{file}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        dir.join("manifest.toml"),
        format!(
            "[gadget]\nid = \"fixture\"\nname = \"Fixture\"\n\
             description = \"A gadget of the SDK harness tests\"\nversion = \"0.1.0\"\n\
             wasm = \"fixture.wasm\"\nicon = \"heroicons:beaker\"\napi = \"{}\"\n\n\
             [storage.sql]\nmigrations = [{listed}]\n",
            torchsnap_gadget_manifest::api::GADGET_PACKAGE_API.track()
        ),
    )
    .expect("writes the manifest");
    for (file, sql) in files.iter().zip(migrations) {
        std::fs::write(dir.join(file), sql).expect("writes the migration");
    }
    dir
}

/// A manifest's `[storage.sql] max-size` bounds the fake's database as
/// it bounds the host's.
#[test]
fn a_manifests_max_size_bounds_the_database() {
    fakes()
        .load_manifest(&fixture("sql-small-bound"))
        .expect("the manifest loads");
    let db = sql_storage::connection();

    let refused = db
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2048) \
             INSERT INTO notes SELECT randomblob(1024) FROM n",
            &[],
        )
        .expect_err("2 MiB do not fit 1 MiB");

    assert!(
        matches!(&refused, sql_storage::SqlError::Full(text)
            if text.starts_with("execute: ") && text.contains("database or disk is full")),
        "{refused:?}"
    );
}

/// A single-row write past the bound makes SQLite roll back the
/// transaction it ran in. The full error carries SQLite's text and says
/// so, as the host's does, and the next write is refused.
#[test]
fn a_full_write_that_ended_the_transaction_says_so() {
    fakes()
        .load_manifest(&fixture("sql-small-bound"))
        .expect("the manifest loads");
    let db = sql_storage::connection();
    db.execute("BEGIN", &[]).expect("begins");

    let full = (0..64)
        .find_map(|_| {
            db.execute("INSERT INTO notes VALUES (randomblob(65536))", &[])
                .err()
        })
        .expect("4 MiB do not fit 1 MiB");
    let next = db
        .execute("INSERT INTO notes VALUES (x'01')", &[])
        .expect_err("refused until the rollback");

    assert!(
        full.starts_with("execute: the statement failed and SQLite rolled the transaction back: ")
            && full.contains("database or disk is full"),
        "{full:?}"
    );
    assert!(next.contains("end it with ROLLBACK"), "{next:?}");
}

/// A statement can make SQLite roll the transaction back, and the host then
/// refuses every write of a blob too.
#[test]
fn blob_writes_are_refused_after_sqlite_rolled_the_transaction_back() {
    use std::io::Write;

    let db = sql_storage::connection();
    db.execute("CREATE TABLE names (name TEXT UNIQUE)", &[])
        .expect("creates the table");
    db.execute("INSERT INTO names VALUES ('a')", &[])
        .expect("inserts");
    let transaction = db.begin(BeginMode::Immediate).expect("begins");
    let mut writer = transaction.create_blob("open").expect("creates");
    transaction
        .execute("INSERT OR ROLLBACK INTO names VALUES ('a')", &[])
        .expect_err("the name is taken");

    // The writer collects a small write, so the flush sends it.
    let appended = writer
        .write_all(b"x")
        .and_then(|()| writer.flush())
        .expect_err("append is refused");
    let repeated = writer.finish().expect_err("the writer stays failed");
    transaction.rollback().expect("rolls back");

    // A writer that holds nothing reaches the host with its `finish`.
    let transaction = db.begin(BeginMode::Immediate).expect("begins");
    let writer = transaction.create_blob("open").expect("creates");
    transaction
        .execute("INSERT OR ROLLBACK INTO names VALUES ('a')", &[])
        .expect_err("the name is taken");
    let finished = writer.finish().expect_err("finish is refused");
    let put = transaction
        .put_blob("a", &Blob::from_bytes(b"x"))
        .expect_err("put is refused");
    let created = transaction
        .create_blob("b")
        .map(drop)
        .expect_err("create is refused");
    let listed = db.blob_keys(None).expect_err("the keys are refused");

    for error in [
        listed.to_string(),
        appended.to_string(),
        repeated.to_string(),
        finished.to_string(),
        put.to_string(),
        created.to_string(),
    ] {
        assert!(error.contains("SQLite rolled"), "{error}");
    }
}

// Over 1 MiB, the host's chunk, so that the blob has two.
#[test]
fn a_blob_of_several_chunks_is_stored_and_read_back() {
    let content: Vec<u8> = (0..1024 * 1024 + 1_u32)
        .map(|byte| (byte / 7) as u8)
        .collect();
    let db = sql_storage::connection();
    let transaction = db.begin(BeginMode::Immediate).expect("begins");

    transaction
        .put_blob("a", &Blob::from_bytes(&content))
        .expect("puts");
    transaction.commit().expect("commits");

    let stored = db.open_blob("a").expect("opens").expect("stored");
    let mut read = Vec::new();
    std::io::Read::read_to_end(&mut stored.reader(), &mut read).expect("reads");
    assert_eq!(read, content);
}

/// Loads the manifest of a gadget with `migrations` and removes its
/// directory again.
fn load_migrations(name: &str, migrations: &[&str]) -> Result<(), String> {
    let dir = gadget_with_migrations(name, migrations);
    let loaded = fakes().load_manifest(&dir);
    std::fs::remove_dir_all(&dir).expect("removes the gadget directory");
    loaded
}

/// The tables of the host, which every database has.
const BLOB_TABLES: [&str; 2] = ["torchsnap_blob", "torchsnap_blob_chunk"];

/// The tables the fake's database holds.
fn table_names() -> Vec<String> {
    let db = sql_storage::connection();
    db.query(
        "SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name",
        &[],
    )
    .expect("reads the schema")
    .iter()
    .map(|row| row.text(0).expect("a name").to_owned())
    .collect()
}

/// 20 000 rows compile to about 40 000 instructions, two per row.
#[test]
fn a_migration_statement_past_the_migration_instruction_limit_is_refused() {
    let error = load_migrations(
        "huge-seed",
        &[&format!(
            "CREATE TABLE log (n INTEGER);\nINSERT INTO log (n) {};\n",
            values(20_000)
        )],
    )
    .expect_err("the seed is too large");

    assert!(
        error.contains(
            "the migration statement compiles to more than 32 768 instructions \
             or needs more memory than SQLite could get"
        ),
        "{error}"
    );
    assert_eq!(table_names(), BLOB_TABLES);
}

/// The limit of a migration's statement itself is tested in
/// `torchsnap-gadget-sql`, whose code runs the fake's migrations.
#[test]
fn a_migration_statement_may_be_longer_than_a_call_s_statement() {
    let padding = " ".repeat(torchsnap_gadget_sql::limits::MAX_GUEST_SQL_BYTES as usize);

    load_migrations(
        "long-statement",
        &[&format!("{padding}CREATE TABLE fits (x);")],
    )
    .expect("a migration has a limit of its own");

    let [blob, chunk] = BLOB_TABLES;
    assert_eq!(table_names(), ["fits", blob, chunk]);
}

/// SQLite ends a text at a NUL byte; the host refuses such a text rather
/// than drop what follows it.
#[test]
fn a_nul_byte_in_a_migration_or_a_statement_is_refused() {
    let error = load_migrations("nul", &["CREATE TABLE early (x);\0CREATE TABLE late (y);"])
        .expect_err("the migration is refused");
    assert!(
        error.contains("migration migrations/001.sql holds a NUL byte at byte 23"),
        "{error}"
    );
    assert_eq!(table_names(), BLOB_TABLES);

    let db = sql_storage::connection();
    let refused = db
        .execute("CREATE TABLE named (x)\0; DROP TABLE named", &[])
        .expect_err("the statement is refused");
    assert!(refused.contains("nul byte found"), "{refused}");
}

/// The host runs a gadget's migrations in a transaction of its own, which
/// a migration may not end.
#[test]
fn a_migration_that_commits_is_refused_and_keeps_nothing() {
    let error = load_migrations(
        "commits",
        &["CREATE TABLE early (x); COMMIT; CREATE TABLE late (y);"],
    )
    .expect_err("the COMMIT is refused");

    assert!(error.contains("not authorized"), "{error}");
    assert!(error.contains("migrations/001.sql"), "{error}");
    assert_eq!(table_names(), BLOB_TABLES);
}

/// SQLite checks the existing rows against a new column with a CHECK
/// constraint, and against any new column of a STRICT table, through a
/// nested `pragma_quick_check` of the table.
#[test]
fn a_migration_adds_a_checked_column_and_a_column_of_a_strict_table() {
    load_migrations(
        "add-column",
        &[
            "CREATE TABLE plain (n INTEGER); \
             CREATE TABLE strict_kept (n INTEGER) STRICT; \
             INSERT INTO plain VALUES (1); INSERT INTO strict_kept VALUES (1);",
            "ALTER TABLE plain ADD COLUMN label TEXT CHECK (length(label) < 10); \
             ALTER TABLE strict_kept ADD COLUMN label TEXT;",
        ],
    )
    .expect("both columns are added");

    let [blob, chunk] = BLOB_TABLES;
    assert_eq!(table_names(), ["plain", "strict_kept", blob, chunk]);
}

#[test]
fn a_failing_migration_rolls_back_the_files_before_it() {
    let error = load_migrations(
        "fails-second",
        &["CREATE TABLE early (x);", "SELECT no_such_function();"],
    )
    .expect_err("the second file fails");

    assert!(error.contains("migrations/002.sql"), "{error}");
    assert_eq!(table_names(), BLOB_TABLES);
}

#[test]
fn migrations_that_ran_are_counted_in_user_version() {
    load_migrations("counted", &["CREATE TABLE a (x);", "CREATE TABLE b (y);"])
        .expect("both apply");

    let db = sql_storage::connection();
    let version = db
        .query_one("PRAGMA user_version", &[])
        .expect("reads user_version")
        .expect("one row");
    assert_eq!(version.integer(0), Some(2));
}

/// A migration's statement may compile larger than a call's, so a seed
/// that a call could not send still applies: 10 000 rows compile to about
/// 20 000 instructions.
#[test]
fn a_migration_compiles_past_the_instruction_limit_of_a_call() {
    let seed = format!("INSERT INTO log (n) {}", values(10_000));
    let dir = gadget_with_migration(
        "large-seed",
        &format!("CREATE TABLE log (n INTEGER);\n{seed};\n"),
    );

    let loaded = fakes().load_manifest(&dir);
    std::fs::remove_dir_all(&dir).expect("removes the gadget directory");

    loaded.expect("the seed applies");
    let db = sql_storage::connection();
    let row = db
        .query_one("SELECT count(*) FROM log", &[])
        .expect("counts")
        .expect("one row");
    assert_eq!(row.integer(0), Some(10_000));
    let error = db.execute(&seed, &[]).expect_err("too large for a call");
    assert_too_large(
        &error,
        &format!("execute: {}", torchsnap_gadget_sql::limits::TOO_LARGE),
    );
}

#[test]
fn the_pragmas_and_functions_the_host_allows_still_work() {
    fakes();
    let db = sql_storage::connection();
    db.execute("PRAGMA user_version = 3", &[])
        .expect("sets user_version");
    let version = db
        .query_one("PRAGMA user_version", &[])
        .expect("reads user_version")
        .expect("one row");
    assert_eq!(version.integer(0), Some(3));
    db.query("PRAGMA journal_mode = wal", &[])
        .expect("asks for WAL");
    db.query("PRAGMA table_info(sqlite_master)", &[])
        .expect("reads the schema");
    let row = db
        .query_one(
            "SELECT json_extract('{\"a\": 2}', '$.a'), \
         row_number() OVER (ORDER BY 1), upper('x') LIKE 'X'",
            &[],
        )
        .expect("calls allowed functions")
        .expect("one row");
    assert_eq!(row.integer(0), Some(2));
    assert_eq!(row.integer(1), Some(1));
    assert_eq!(row.integer(2), Some(1));
}

// ---- the manifest -----------------------------------------

#[test]
fn migrations_run_in_order_and_each_file_may_hold_several_statements() {
    fakes()
        .load_manifest(&fixture("sql-two-statements"))
        .expect("both files apply");
    let db = sql_storage::connection();
    let rows = db.query("SELECT body FROM notes", &[]).expect("selects");
    assert_eq!(
        rows[0].text(0),
        Some("seeded"),
        "the second file saw the first"
    );
    db.query("SELECT tag FROM tags", &[])
        .expect("the second file's table");
    let index = db
        .query(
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
    assert_eq!(settings::get::<u32>("retention_days"), Some(30));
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
    clipboard::write(
        &[clipboard::ClipItem::text("mine")],
        clipboard::WriteMarks::default(),
    )
    .expect("recorded");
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
    clipboard::write(
        &[clipboard::ClipItem::text("mine")],
        clipboard::WriteMarks::default(),
    )
    .expect("recorded");
    fakes.put_file("/f", b"x");
    let fakes = super::fakes();
    assert_eq!(fakes.clipboard_text(), None);
    assert_eq!(settings::get::<u32>("k"), None);
    assert!(!filesystem::exists("/f"));
}

// ---- the manifest's permissions ---------------------------

fn narrow() -> Fakes {
    let fakes = fakes();
    fakes
        .load_manifest(&fixture("grants-narrow"))
        .expect("loads");
    fakes
}

#[test]
fn the_opener_takes_only_the_schemes_the_manifest_lists() {
    let fakes = narrow();
    opener::open_url("https://example.com").expect("https is granted");
    match opener::open_url("http://example.com") {
        Err(OpenerError::Denied(text)) => {
            assert_eq!(text, "scheme not permitted: http");
        }
        other => panic!("expected the scheme refusal, got {other:?}"),
    }
    match opener::open_url("not a url") {
        Err(OpenerError::InvalidUrl(url)) => assert_eq!(url, "not a url"),
        other => panic!("expected an invalid URL, got {other:?}"),
    }
    match opener::open_url("/Applications/Foo.app") {
        Err(OpenerError::InvalidUrl(url)) => assert_eq!(url, "/Applications/Foo.app"),
        other => panic!("expected an invalid URL, got {other:?}"),
    }
    assert_eq!(fakes.opened(), [Opened::Url("https://example.com".into())]);
}

#[test]
fn the_opener_path_calls_need_their_own_grant_and_an_absolute_path() {
    narrow();
    match opener::open_path("/tmp/x") {
        Err(OpenerError::Denied(text)) => assert_eq!(text, "open-path not granted"),
        other => panic!("expected the open-path refusal, got {other:?}"),
    }
    match opener::reveal_path("/tmp/x") {
        Err(OpenerError::Denied(text)) => assert_eq!(text, "reveal-path not granted"),
        other => panic!("expected the reveal-path refusal, got {other:?}"),
    }
    let fakes = fakes();
    fakes
        .load_manifest(&fixture("grants-paths"))
        .expect("loads");
    match opener::open_path("relative/x") {
        Err(OpenerError::InvalidPath(text)) => assert_eq!(text, "relative path"),
        other => panic!("expected the relative path refusal, got {other:?}"),
    }
    opener::open_path("/tmp/x").expect("granted");
    opener::reveal_path("/tmp/x").expect("granted");
}

#[test]
fn http_reaches_only_the_origins_the_manifest_lists() {
    let fakes = narrow();
    crate::imports::http::start(&request("https://duckduckgo.com/bang.js"))
        .expect("the origin is granted");
    let refused = crate::imports::http::start(&request("https://example.com/x"))
        .expect_err("the origin is not listed");
    // The refusals carry the text of the host (`runtime/host/requests.rs`
    // in `torchsnap-gadget-runtime`), which a gadget shows or matches on.
    assert!(
        matches!(&refused, StartError::Denied(origin) if origin == "https://example.com"),
        "{refused:?}"
    );
    let other_scheme = crate::imports::http::start(&request("http://duckduckgo.com/"))
        .expect_err("another scheme is another origin");
    assert!(
        matches!(&other_scheme, StartError::Denied(origin) if origin == "http://duckduckgo.com"),
        "{other_scheme:?}"
    );
    let invalid = crate::imports::http::start(&request("::")).expect_err("not a URL");
    assert!(
        matches!(&invalid, StartError::InvalidArgument(text) if text == "could not parse URL: relative URL without a base"),
        "{invalid:?}"
    );
    assert_eq!(
        fakes.http_urls(),
        ["https://duckduckgo.com/bang.js"],
        "a refused request never reaches the network"
    );
}

#[test]
fn a_read_outside_the_granted_paths_is_refused() {
    let fakes = narrow();
    fakes.set_path_variable("xdg-config", "/home/u/.config");
    for path in [
        "/allowed/info.plist",
        "/tree/a/b/c",
        "/flat/a.txt",
        "/home/u/.config/app/token",
        "/elsewhere/secret",
        "/flat/deeper/a.txt",
        "/allowed/info.plist.bak",
    ] {
        fakes.put_file(path, b"x");
    }
    for path in [
        "/allowed/info.plist",
        "/tree/a/b/c",
        "/flat/a.txt",
        "/home/u/.config/app/token",
    ] {
        assert_eq!(filesystem::read(path).expect(path), b"x", "{path}");
        assert!(filesystem::exists(path), "{path}");
        assert!(filesystem::metadata(path).is_ok(), "{path}");
    }
    for path in [
        "/elsewhere/secret",
        "/flat/deeper/a.txt",
        "/allowed/info.plist.bak",
    ] {
        match filesystem::read(path) {
            Err(FsError::Denied(text)) => {
                assert_eq!(text, "the path is outside the paths the gadget may use");
            }
            other => panic!("{path}: expected the refusal, got {other:?}"),
        }
        assert!(!filesystem::exists(path), "{path}");
        assert!(matches!(
            filesystem::metadata(path),
            Err(FsError::Denied(_))
        ));
    }
}

#[test]
fn a_granted_path_that_does_not_exist_is_not_found_and_a_bad_path_is_invalid() {
    narrow();
    assert!(matches!(
        filesystem::read("/tree/missing"),
        Err(FsError::NotFound)
    ));
    assert!(matches!(
        filesystem::read("/elsewhere/missing"),
        Err(FsError::NotFound)
    ));
    for path in ["", "relative", "/tree/../etc", "/tree//x", "/tree/./x"] {
        assert!(
            matches!(filesystem::read(path), Err(FsError::InvalidPath(_))),
            "{path}"
        );
    }
}

#[test]
fn a_manifest_without_permissions_denies_every_service() {
    let fakes = fakes();
    fakes.load_manifest(&fixture("grants-none")).expect("loads");
    fakes.put_file("/tree/a", b"x");
    fakes.set_setting("k", "1");
    fakes.set_frecency(true, vec![frecency_item("a", 1)]);

    assert!(matches!(
        clipboard::write(
            &[clipboard::ClipItem::text("x")],
            clipboard::WriteMarks::default()
        ),
        Err(ClipboardError::Other(_))
    ));
    assert!(matches!(
        opener::open_url("https://example.com"),
        Err(OpenerError::Denied(_))
    ));
    assert!(matches!(
        filesystem::read("/tree/a"),
        Err(FsError::Denied(_))
    ));
    assert!(!filesystem::exists("/tree/a"));
    assert!(matches!(
        crate::imports::website_metadata::lookup("example.com"),
        Err(WebsiteMetadataError::Other(text))
            if text == "gadget manifest does not declare permissions.website-metadata = true"
    ));
    let sql = sql_storage::connection();
    assert!(sql.execute("CREATE TABLE t (a INTEGER)", &[]).is_err());
    assert!(sql.query("SELECT 1", &[]).is_err());
}

// A gadget that imports `http`, `command` or `website-metadata` without the
// grant never loads on the host: the load names the interface and the
// manifest key. The fake fails the test in the same words instead of
// answering a refusal the gadget could never have seen.

#[test]
#[should_panic(expected = "refuses this gadget at load: it imports `http`")]
fn an_http_start_without_origins_fails_the_test_with_the_load_refusal() {
    let fakes = fakes();
    fakes.load_manifest(&fixture("grants-none")).expect("loads");
    let _ = crate::imports::http::start(&request("https://example.com"));
}

#[test]
#[should_panic(expected = "refuses this gadget at load: it imports `command`")]
fn a_command_start_without_rules_fails_the_test_with_the_load_refusal() {
    let fakes = fakes();
    fakes.load_manifest(&fixture("grants-none")).expect("loads");
    let _ = crate::imports::command::start("osascript", &command_options());
}

#[test]
#[should_panic(expected = "refuses this gadget at load: it imports `website-metadata`")]
fn a_fetch_without_the_grant_fails_the_test_with_the_load_refusal() {
    let fakes = fakes();
    fakes.load_manifest(&fixture("grants-none")).expect("loads");
    let _ = crate::imports::website_metadata::start_fetch("example.com");
}

#[test]
fn a_test_can_make_the_next_start_of_a_kind_fail_with_any_start_error() {
    let fakes = fakes();
    fakes.refuse_next_start(
        RequestKind::Http,
        crate::StartError::Busy("too many".into()),
    );
    fakes.refuse_next_start(RequestKind::Command, crate::StartError::NotInCall);
    fakes.refuse_next_start(
        RequestKind::Metadata,
        crate::StartError::Other("gone".into()),
    );
    fakes.refuse_next_start(
        RequestKind::Sleep,
        crate::StartError::InvalidArgument("x".into()),
    );

    assert!(matches!(
        crate::imports::http::start(&request("https://example.com")),
        Err(StartError::Busy(text)) if text == "too many"
    ));
    assert!(matches!(
        crate::imports::command::start("osascript", &command_options()),
        Err(StartError::NotInCall)
    ));
    assert!(matches!(
        crate::imports::website_metadata::start_fetch("example.com"),
        Err(StartError::Other(text)) if text == "gone"
    ));
    assert!(matches!(
        crate::imports::requests::start_sleep(100),
        Err(StartError::InvalidArgument(_))
    ));
    // Each refusal is for one start, and a refused start started nothing.
    assert!(fakes.started_requests().is_empty());
    assert!(crate::imports::http::start(&request("https://example.com")).is_ok());
    assert_eq!(fakes.started_requests().len(), 1);
}

#[test]
fn a_refusal_waits_for_the_kind_it_names() {
    let fakes = fakes();
    fakes.refuse_next_start(RequestKind::Command, crate::StartError::NotInCall);
    assert!(crate::imports::http::start(&request("https://example.com")).is_ok());
    assert!(matches!(
        crate::imports::command::start("osascript", &command_options()),
        Err(StartError::NotInCall)
    ));
}

#[test]
fn a_fetch_of_a_domain_the_host_would_not_take_is_an_invalid_argument() {
    fakes();
    for domain in ["", "https://example.com", "a/b", "a:80", " a", "a.", ".a"] {
        assert!(
            matches!(
                crate::imports::website_metadata::start_fetch(domain),
                Err(StartError::InvalidArgument(text)) if text.starts_with("invalid domain: ")
            ),
            "{domain:?}"
        );
    }
    let too_long = "a".repeat(254);
    assert!(crate::imports::website_metadata::start_fetch(&too_long).is_err());
    assert!(crate::imports::website_metadata::start_fetch("example.com").is_ok());
}

/// Settings and usage history are scoped to the gadget's own id, so every
/// gadget reads them without a grant.
#[test]
fn a_manifest_without_permissions_still_reads_its_own_settings_and_usage() {
    let fakes = fakes();
    fakes.load_manifest(&fixture("grants-none")).expect("loads");
    fakes.set_setting("k", "\"v\"");
    fakes.set_frecency(true, vec![frecency_item("a", 1)]);

    assert_eq!(settings::get::<String>("k").as_deref(), Some("v"));
    assert!(frecency::is_enabled());
    assert_eq!(frecency::top_items(None, 5).len(), 1);
}

#[test]
fn a_gadget_without_a_loaded_manifest_is_not_limited() {
    fakes();
    opener::open_url("http://example.com").expect("no manifest, no limit");
    assert!(settings::get::<String>("k").is_none());
    sql_storage::connection()
        .execute("CREATE TABLE t (a INTEGER)", &[])
        .expect("no manifest, no limit");
}

// ---- what the host answers the way the host words it ------

#[test]
fn a_failing_statement_carries_the_text_the_host_adds() {
    fakes();
    let db = sql_storage::connection();
    let error = db
        .execute("INSERT INTO missing VALUES (1)", &[])
        .expect_err("no such table");
    assert!(
        error.starts_with("execute: execute SQL statement: ") && error.contains("no such table"),
        "{error}"
    );
    let error = db
        .query("SELECT * FROM missing", &[])
        .expect_err("no such table");
    assert!(
        error.starts_with("query: prepare SQL query: ") && error.contains("no such table"),
        "{error}"
    );
}

#[test]
fn the_top_frecency_items_read_the_result_list_or_one_view() {
    // The same rows as the host's store test: the fake files an item under
    // the id the store would, and answers each by its key.
    let fakes = fakes();
    fakes.set_frecency(
        true,
        vec![
            frecency_item("x", 5),
            frecency_item("view:picker:a", 4),
            frecency_item("view:other:b", 3),
            frecency_item("VIEW:picker:z", 2),
            frecency_item("View:x", 1),
            // Scores above every row asked for, so a limit applied before
            // the scope is chosen would cut the asked rows away.
            frecency_item("view:other:big", 99),
            frecency_item("view:picker:big", 98),
        ],
    );
    let keys = |view: Option<&str>, limit| -> Vec<String> {
        frecency::top_items(view, limit)
            .into_iter()
            .map(|item| item.key)
            .collect()
    };
    assert_eq!(keys(None, 10), ["x", "VIEW:picker:z", "View:x"]);
    assert_eq!(keys(Some("picker"), 10), ["big", "a"]);
    assert!(keys(Some("pi_ker"), 10).is_empty());
    assert!(keys(Some("pi%"), 10).is_empty());
    assert!(keys(Some("PICKER"), 10).is_empty());
    // The limit counts after the filter.
    assert_eq!(keys(None, 1), ["x"]);
    assert_eq!(keys(Some("other"), 1), ["big"]);
    assert_eq!(keys(Some("picker"), 1), ["big"]);
    assert_eq!(keys(Some("other"), 5), ["big", "b"]);
}

#[test]
fn the_top_frecency_items_are_the_highest_scores_first() {
    let fakes = fakes();
    fakes.set_frecency(
        true,
        vec![
            frecency_item("low", 5),
            frecency_item("high", 90),
            frecency_item("zero", 0),
            frecency_item("mid", 40),
        ],
    );
    let ids: Vec<String> = frecency::top_items(None, 2)
        .into_iter()
        .map(|item| item.key)
        .collect();
    assert_eq!(ids, ["high", "mid"]);
    let all: Vec<String> = frecency::top_items(None, 10)
        .into_iter()
        .map(|item| item.key)
        .collect();
    assert_eq!(
        all,
        ["high", "mid", "low"],
        "an item without score is not listed"
    );
}

#[test]
fn a_declared_shortcut_starts_with_its_default_combo() {
    fakes()
        .load_manifest(&fixture("shortcuts-seed"))
        .expect("loads");
    assert_eq!(
        settings::get::<String>("shortcut.open-history").as_deref(),
        Some("CmdOrCtrl+Shift+H")
    );
}

// ---- text without a statement -----------------------------

/// The fake fails such a text with the case and the text of the host.
#[test]
fn a_text_without_a_statement_fails_as_on_the_host() {
    fakes();
    let db = sql_storage::connection();
    let wrong = "Wrong number of parameters passed to query. Got 1, needed 0";
    let misuse = "bad parameter or other API misuse";

    for sql in ["", "   ", "-- nothing\n", "/* nothing */", ";;;"] {
        let cases = [
            (
                db.execute(sql, &[]).map(drop),
                SqlError::Other(format!("execute: execute SQL statement: {misuse}")),
            ),
            (
                db.query(sql, &[]).map(drop),
                SqlError::Other(format!("query: read result row: {misuse}")),
            ),
            (
                db.execute(sql, &["x".into()]).map(drop),
                SqlError::InvalidStatement(format!("execute: execute SQL statement: {wrong}")),
            ),
            (
                db.query(sql, &["x".into()]).map(drop),
                SqlError::InvalidStatement(format!("query: execute SQL query: {wrong}")),
            ),
        ];
        for (result, expected) in cases {
            let error = result.expect_err(sql);
            assert_eq!(format!("{error:?}"), format!("{expected:?}"), "{sql:?}");
        }
    }
}
