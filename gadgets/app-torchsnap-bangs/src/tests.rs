// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

// ----- the gadget against the fakes ----------------------

use torchsnap_gadget_sdk::http::{HttpError, HttpResponse};
use torchsnap_gadget_sdk::logging::Level;
use torchsnap_gadget_sdk::sql_storage::SqlError;
use torchsnap_gadget_sdk::testing::{self, Fakes, Opened, RequestKind, http_ok, pending};
use torchsnap_gadget_sdk::website_metadata::{CacheEntry, Metadata};

/// Two bangs in the shape of DuckDuckGo's `bang.js`. The real file
/// is downloaded by `just asset-bang-data` and is not in a fresh
/// checkout, so no test reads it.
const BANGS: &str = r#"[
        {"t":"g","s":"Google","u":"https://www.google.com/search?q={{{s}}}","d":"www.google.com","c":"Online Services","sc":"Search","r":100},
        {"t":"yt","s":"YouTube","u":"https://www.youtube.com/results?search_query={{{s}}}","d":"www.youtube.com","r":50}
    ]"#;

const NETWORK_URL: &str = "https://duckduckgo.com/bang.js";

/// Start with the bundled file in the assets fake. The download the
/// start began stays unanswered until a test answers it.
fn started_offline() -> testing::TestGadget<BangsGadget> {
    testing::start_with::<BangsGadget>(|fakes| fakes.put_asset(BUNDLED_BANG_PATH, BANGS.as_bytes()))
        .expect("bangs starts")
}

fn stats_rows(gadget: &testing::TestGadget<BangsGadget>) -> Vec<(String, String)> {
    let reply = testing::stats(gadget, "stats").expect("the stats item answers");
    let value = serde_json::Value::from(reply);
    value["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| {
            (
                row["label"].as_str().expect("label").to_owned(),
                row["value"].as_str().expect("value").to_owned(),
            )
        })
        .collect()
}

fn row_value(rows: &[(String, String)], label: &str) -> Option<String> {
    rows.iter()
        .find(|(name, _)| name == label)
        .map(|(_, value)| value.clone())
}

#[test]
fn an_empty_database_without_network_imports_the_bundled_bangs() {
    let gadget = started_offline();
    let rows = stats_rows(&gadget);
    assert_eq!(row_value(&rows, "Total bangs").as_deref(), Some("2"));
    assert_eq!(row_value(&rows, "Unique services").as_deref(), Some("2"));
    assert_eq!(
        row_value(&rows, "Source").as_deref(),
        Some("Built-in fallback")
    );
    assert_eq!(Fakes::current().assets_read(), [BUNDLED_BANG_PATH]);
}

#[test]
fn an_import_of_the_bundled_bangs_says_so() {
    let _gadget = started_offline();
    let messages = Fakes::current().take_messages(Level::Info);
    assert_eq!(messages, ["Imported the bundled bang database"]);
}

#[test]
fn a_restart_finds_the_data_and_does_not_import_again() {
    let mut gadget = started_offline();
    testing::restart(&mut gadget).expect("restarts");
    assert_eq!(
        Fakes::current().assets_read(),
        [BUNDLED_BANG_PATH],
        "the second start read nothing"
    );
    assert_eq!(
        row_value(&stats_rows(&gadget), "Total bangs").as_deref(),
        Some("2")
    );
}

/// The bangs of a network answer: one that the bundled list lacks.
const NETWORK_BANGS: &str = r#"[{"t":"x","s":"X","u":"https://x.test/?q={{{s}}}","d":"x.test"}]"#;

/// The URLs of the HTTP requests the gadget waits on.
fn waiting_for() -> Vec<String> {
    pending()
        .into_iter()
        .filter(|request| request.kind == RequestKind::Http)
        .map(|request| request.target)
        .collect()
}

fn total_bangs(gadget: &testing::TestGadget<BangsGadget>) -> Option<String> {
    row_value(&stats_rows(gadget), "Total bangs")
}

#[test]
fn a_first_start_answers_from_the_bundled_bangs_before_the_network_does() {
    let gadget = started_offline();
    assert_eq!(waiting_for(), [NETWORK_URL]);
    let (response, _) = testing::query(&gadget, "!g rust");
    assert_eq!(response.rows().len(), 1);
    assert_eq!(total_bangs(&gadget).as_deref(), Some("2"));
}

#[test]
fn the_network_answer_replaces_the_bundled_bangs() {
    let mut gadget = started_offline();
    let cmd = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(NETWORK_BANGS));
    assert!(cmd.effects().is_empty(), "{cmd:?}");
    assert_eq!(total_bangs(&gadget).as_deref(), Some("1"));
    assert_eq!(
        row_value(&stats_rows(&gadget), "Source").as_deref(),
        Some("Downloaded from DuckDuckGo")
    );
    assert!(testing::query(&gadget, "!g rust").0.is_nothing());
    assert_eq!(testing::query(&gadget, "!x rust").0.rows().len(), 1);
}

#[test]
fn a_network_error_keeps_the_bundled_bangs_and_warns_naming_the_refresh() {
    let mut gadget = started_offline();
    let _ = Fakes::current().take_messages(Level::Warn);
    let cmd = testing::answer_http(&mut gadget, NETWORK_URL, Err(HttpError::TimedOut));
    assert!(
        cmd.effects().is_empty(),
        "a failed download at the start is no problem note: {cmd:?}"
    );
    assert_eq!(total_bangs(&gadget).as_deref(), Some("2"));
    assert_eq!(
        row_value(&stats_rows(&gadget), "Source").as_deref(),
        Some("Built-in fallback")
    );
    let warned = Fakes::current().take_messages(Level::Warn);
    assert!(
        warned
            .iter()
            .any(|message| message.contains("refresh") && message.contains("fetch bang.js")),
        "{warned:?}"
    );
}

#[test]
fn an_answer_that_is_no_text_keeps_the_bundled_bangs_and_warns() {
    let mut gadget = started_offline();
    let _ = Fakes::current().take_messages(Level::Warn);
    let _ = testing::answer_http(
        &mut gadget,
        NETWORK_URL,
        Ok(HttpResponse::new(200, vec![0xff])),
    );
    assert_eq!(total_bangs(&gadget).as_deref(), Some("2"));
    let warned = Fakes::current().take_messages(Level::Warn);
    assert!(
        warned
            .iter()
            .any(|message| message.contains("bang.js response is not UTF-8")),
        "{warned:?}"
    );
}

#[test]
fn an_http_error_status_keeps_the_bundled_bangs_and_warns() {
    let mut gadget = started_offline();
    let _ = Fakes::current().take_messages(Level::Warn);
    let cmd = testing::answer_http(
        &mut gadget,
        NETWORK_URL,
        Ok(HttpResponse::new(503, Vec::new())),
    );
    assert!(cmd.effects().is_empty(), "{cmd:?}");
    assert_eq!(total_bangs(&gadget).as_deref(), Some("2"));
    let warned = Fakes::current().take_messages(Level::Warn);
    assert!(
        warned
            .iter()
            .any(|message| message.contains("refresh") && message.contains("HTTP 503")),
        "{warned:?}"
    );
}

#[test]
fn an_answer_that_is_no_bang_list_keeps_the_bundled_bangs_and_warns() {
    let mut gadget = started_offline();
    let _ = Fakes::current().take_messages(Level::Warn);
    let _ = testing::answer_http(&mut gadget, NETWORK_URL, http_ok("<html>"));
    assert_eq!(total_bangs(&gadget).as_deref(), Some("2"));
    let warned = Fakes::current().take_messages(Level::Warn);
    assert!(
        warned.iter().any(|message| message.contains("refresh")),
        "{warned:?}"
    );
}

#[test]
fn an_import_that_fails_part_way_keeps_the_rows_of_the_earlier_one() {
    let mut gadget = started_offline();
    let _ = Fakes::current().take_messages(Level::Warn);
    // The begin and the two deletes pass, the first insert fails.
    Fakes::current().fail_sql_after(3, SqlError::Full("the disk is full".into()));

    let _ = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(NETWORK_BANGS));

    assert_eq!(total_bangs(&gadget).as_deref(), Some("2"));
    assert_eq!(testing::query(&gadget, "!g rust").0.rows().len(), 1);
    let warned = Fakes::current().take_messages(Level::Warn);
    assert!(
        warned
            .iter()
            .any(|message| message.contains("the disk is full")),
        "{warned:?}"
    );
}

#[test]
fn a_restart_with_data_asks_the_network_for_nothing() {
    let mut gadget = started_offline();
    let _ = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(NETWORK_BANGS));
    testing::restart(&mut gadget).expect("restarts");
    assert!(waiting_for().is_empty(), "{:?}", waiting_for());
    assert_eq!(total_bangs(&gadget).as_deref(), Some("1"));
}

#[test]
fn without_the_bundled_file_the_gadget_starts_empty_and_the_network_fills_it() {
    let mut gadget = testing::start::<BangsGadget>().expect("start never fails on missing data");
    let records = Fakes::current().take_logs();
    let [record] = records.as_slice() else {
        panic!("one record of the failed import, and none of a success: {records:?}");
    };
    assert_eq!(record.level, Level::Error);
    assert!(
        record
            .message
            .starts_with("Could not import the bundled bang database: "),
        "{record:?}"
    );
    assert_eq!(record.fields[0].key, "reason", "{record:?}");
    assert!(testing::query(&gadget, "!x rust").0.is_nothing());
    assert_eq!(waiting_for(), [NETWORK_URL]);
    let _ = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(NETWORK_BANGS));
    assert_eq!(testing::query(&gadget, "!x rust").0.rows().len(), 1);
}

#[test]
fn the_refresh_asks_the_one_origin_the_manifest_grants() {
    let _gadget = started_offline();
    let started = Fakes::current().http_requests();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].url, NETWORK_URL);
    assert_eq!(
        started[0].timeout,
        Some(std::time::Duration::from_millis(30_000))
    );
    assert_eq!(started[0].max_body_bytes, Some(10 * 1024 * 1024));
}

#[test]
fn without_network_and_without_the_bundled_file_the_gadget_starts_empty_and_says_so() {
    let gadget = testing::start::<BangsGadget>().expect("start never fails on missing data");
    let records = Fakes::current().take_logs();
    let [record] = records.as_slice() else {
        panic!("one record of the failed import, and none of a success: {records:?}");
    };
    assert_eq!(record.level, Level::Error);
    assert!(
        record
            .message
            .starts_with("Could not import the bundled bang database: "),
        "{record:?}"
    );
    assert_eq!(record.fields[0].key, "reason", "{record:?}");
    assert!(testing::query(&gadget, "!g rust").0.is_nothing());
}

#[test]
fn a_bang_query_answers_the_resolved_url_as_a_row() {
    let gadget = started_offline();
    let (response, _) = testing::query(&gadget, "!g rust lang");
    assert_eq!(response.rows().len(), 1);
    let scored = &response.rows()[0];
    assert_eq!(scored.score, BANG_SCORE);
    assert_eq!(scored.item.key(), "!g");
    assert_eq!(scored.item.title_text(), "Open 'rust lang' in Google");
    assert_eq!(
        scored.item.subtitle_text(),
        Some("https://www.google.com/search?q=rust%20lang")
    );
}

#[test]
fn the_service_name_is_highlighted_in_utf16_units_of_the_title() {
    let gadget = started_offline();
    // "Open '" is 6 units, the party popper 2, "' in " 5.
    let (response, _) = testing::query(&gadget, "!g 🎉");
    let item = &response.rows()[0].item;
    assert_eq!(item.title_text(), "Open '🎉' in Google");
    assert_eq!(item.title_highlight_offsets(), [13, 14, 15, 16, 17, 18]);
}

#[test]
fn a_query_that_names_the_service_leaves_its_own_text_unhighlighted() {
    let gadget = started_offline();
    let (response, _) = testing::query(&gadget, "!g Google");
    let item = &response.rows()[0].item;
    assert_eq!(item.title_text(), "Open 'Google' in Google");
    // "Open 'Google' in " is 17 units; the service name follows it.
    assert_eq!(item.title_highlight_offsets(), [17, 18, 19, 20, 21, 22]);
}

#[test]
fn a_bang_without_a_query_opens_the_service_domain() {
    let gadget = started_offline();
    let (response, _) = testing::query(&gadget, "!yt");
    let scored = &response.rows()[0];
    assert_eq!(scored.item.title_text(), "Open YouTube");
    assert_eq!(
        scored.item.subtitle_text(),
        Some("https://www.youtube.com/")
    );
}

#[test]
fn the_row_shows_the_favicon_the_host_has() {
    let gadget = started_offline();
    Fakes::current().set_website(
        "www.google.com",
        Metadata::Found(CacheEntry::new(None, None, Some("g.png"))),
    );
    let (response, _) = testing::query(&gadget, "!g x");
    assert_eq!(
        response.rows()[0].item.icon_ref(),
        Some(&Icon::Favicon(Favicon::new("g.png")))
    );
}

#[test]
fn a_row_on_a_cold_cache_asks_for_the_favicon_and_shows_it_once_it_arrives() {
    use torchsnap_gadget_sdk::testing::answer_metadata;

    let mut gadget = started_offline();
    Fakes::current().set_website("www.google.com", Metadata::Pending);

    let (response, _) = testing::query(&gadget, "!g x");

    assert_eq!(
        response.rows()[0].item.icon_ref(),
        Some(&Icon::Hero("arrow-top-right-on-square".into())),
        "the row shows the generic icon until the lookup answers"
    );
    let waiting: Vec<String> = pending()
        .into_iter()
        .filter(|request| request.kind == RequestKind::Metadata)
        .map(|request| request.target)
        .collect();
    assert_eq!(waiting, ["www.google.com"]);

    // The host's fetch fills its cache, which the fake models by
    // setting the site.
    let hit = || Metadata::Found(CacheEntry::new(None, None, Some("g.png")));
    Fakes::current().set_website("www.google.com", hit());
    let cmd = answer_metadata(&mut gadget, "www.google.com", Ok(hit()));

    assert_eq!(cmd.effects(), [Effect::RerunQuery]);
    let (response, _) = testing::query(&gadget, "!g x");
    assert_eq!(
        response.rows()[0].item.icon_ref(),
        Some(&Icon::Favicon(Favicon::new("g.png")))
    );
}

#[test]
fn a_site_the_host_found_unreachable_gets_no_lookup_and_the_generic_icon() {
    let gadget = started_offline();
    Fakes::current().set_website("www.google.com", Metadata::Unreachable);

    let (response, _) = testing::query(&gadget, "!g x");

    assert_eq!(
        response.rows()[0].item.icon_ref(),
        Some(&Icon::Hero("arrow-top-right-on-square".into()))
    );
    assert!(
        pending()
            .into_iter()
            .all(|request| request.kind != RequestKind::Metadata),
        "an answered site is not asked again"
    );
}

#[test]
fn an_unknown_bang_and_a_query_without_one_take_no_part() {
    let gadget = started_offline();
    assert!(testing::query(&gadget, "!zzz rust").0.is_nothing());
    assert!(testing::query(&gadget, "rust").0.is_nothing());
}

fn settings_action(gadget: &mut testing::TestGadget<BangsGadget>, action: &str) -> Cmd<Command> {
    testing::update(gadget, GadgetEvent::SettingsAction(action.into()))
}

#[test]
fn the_statistics_item_reads_the_database() {
    let gadget = started_offline();
    let rows = stats_rows(&gadget);
    assert_eq!(row_value(&rows, "Total bangs").as_deref(), Some("2"));
}

#[test]
fn a_statistics_item_bangs_does_not_declare_is_an_error() {
    let gadget = started_offline();
    assert_eq!(
        testing::stats(&gadget, "settings_nope").map(|_| ()),
        Err("gadget has no statistics: settings_nope".to_string())
    );
}

#[test]
fn the_refresh_action_downloads_again_and_clears_the_problem_when_it_succeeds() {
    let mut gadget = started_offline();
    let _ = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(BANGS));
    assert!(waiting_for().is_empty());
    let cmd = settings_action(&mut gadget, "refresh");
    assert!(cmd.effects().is_empty(), "{cmd:?}");
    assert_eq!(waiting_for(), [NETWORK_URL]);
    let cmd = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(NETWORK_BANGS));
    assert_eq!(cmd.effects(), [Effect::ClearProblem]);
    assert_eq!(total_bangs(&gadget).as_deref(), Some("1"));
    assert_eq!(
        row_value(&stats_rows(&gadget), "Source").as_deref(),
        Some("Downloaded from DuckDuckGo")
    );
}

#[test]
fn a_refresh_that_cannot_download_reports_a_problem_warns_and_keeps_the_data() {
    let mut gadget = started_offline();
    let _ = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(BANGS));
    let _ = settings_action(&mut gadget, "refresh");
    let _ = Fakes::current().take_messages(Level::Warn);
    let cmd = testing::answer_http(&mut gadget, NETWORK_URL, Err(HttpError::TimedOut));
    assert!(
        matches!(
            cmd.effects().as_slice(),
            [Effect::ReportProblem(text)]
                if text.starts_with("Refreshing the bang database failed: fetch bang.js")
        ),
        "{cmd:?}"
    );
    assert_eq!(total_bangs(&gadget).as_deref(), Some("2"));
    let warned = Fakes::current().take_messages(Level::Warn);
    assert!(
        warned
            .iter()
            .any(|message| message.contains("refresh") && message.contains("fetch bang.js")),
        "{warned:?}"
    );
}

#[test]
fn a_refresh_after_a_failed_one_clears_the_problem() {
    let mut gadget = started_offline();
    let _ = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(BANGS));
    let _ = settings_action(&mut gadget, "refresh");
    let failed = testing::answer_http(
        &mut gadget,
        NETWORK_URL,
        Ok(HttpResponse::new(503, Vec::new())),
    );
    assert!(
        matches!(failed.effects().as_slice(), [Effect::ReportProblem(text)] if text.contains("HTTP 503")),
        "{failed:?}"
    );

    let _ = settings_action(&mut gadget, "refresh");
    let succeeded = testing::answer_http(&mut gadget, NETWORK_URL, http_ok(NETWORK_BANGS));

    assert_eq!(succeeded.effects(), [Effect::ClearProblem]);
    assert_eq!(total_bangs(&gadget).as_deref(), Some("1"));
}

#[test]
fn a_second_refresh_replaces_the_running_one() {
    let mut gadget = started_offline();
    let running = pending()[0].id;
    let _ = settings_action(&mut gadget, "refresh");
    assert_eq!(waiting_for(), [NETWORK_URL], "one request is left");
    assert_eq!(Fakes::current().cancelled_requests(), [running]);
}

#[test]
fn an_action_bangs_does_not_declare_says_so() {
    let mut gadget = started_offline();
    let cmd = settings_action(&mut gadget, "settings_nope");
    assert_eq!(
        cmd.effects(),
        [Effect::ShowMessage(
            "unknown settings action: settings_nope".into()
        )]
    );
}

#[test]
fn opening_and_copying_a_url_dismisses() {
    let mut gadget = started_offline();
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::OpenUrl("https://a.test".into())),
    );
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::CopyUrl("https://b.test".into())),
    );
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(
        Fakes::current().opened(),
        [Opened::Url("https://a.test".into())]
    );
    assert_eq!(testing::clipboard_text().as_deref(), Some("https://b.test"));
}

#[test]
fn a_failing_opener_or_clipboard_shows_the_error_and_writes_no_record_of_its_own() {
    let mut gadget = started_offline();
    Fakes::current().take_messages(Level::Error);
    Fakes::current().fail_opener(true);
    Fakes::current().fail_clipboard(true);
    let opened = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::OpenUrl("https://a.test".into())),
    );
    let copied = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::CopyUrl("https://b.test".into())),
    );
    match (opened.effects().as_slice(), copied.effects().as_slice()) {
        ([Effect::ShowMessage(open)], [Effect::ShowMessage(copy)]) => {
            assert!(open.starts_with("open URL: "), "{open}");
            assert!(copy.starts_with("copy URL to clipboard: "), "{copy}");
        }
        other => panic!("expected two failure messages, got {other:?}"),
    }
    assert!(Fakes::current().take_messages(Level::Error).is_empty());
}

#[test]
fn url_actions_open_on_enter_and_copy_on_cmd_c() {
    let row = url_row(
        "!ddg".into(),
        "Open".into(),
        "https://duckduckgo.com/?q=rust".into(),
    );
    let actions = row.actions();
    assert_eq!(
        actions.primary,
        Some(Action::labeled(
            "Open in Browser",
            Command::OpenUrl("https://duckduckgo.com/?q=rust".into())
        ))
    );
    assert_eq!(
        actions.copy,
        Some(Action::labeled(
            "Copy URL",
            Command::CopyUrl("https://duckduckgo.com/?q=rust".into())
        ))
    );
    assert_eq!(actions.iter().count(), 2);
    assert_eq!(row.subtitle_text(), Some("https://duckduckgo.com/?q=rust"));
    assert_eq!(row.key(), "!ddg");
}

fn stats(source: Option<&str>) -> BangStats {
    BangStats {
        import_date: Some("2026-11-15T10:30:00Z".into()),
        source: source.map(str::to_owned),
        bang_count: Some(1_234_567),
        domain_count: Some(980),
    }
}

fn rows_of(reply: StatsReply) -> Vec<(String, String)> {
    let reply = serde_json::Value::from(reply);
    reply["rows"]
        .as_array()
        .expect("rows is a list")
        .iter()
        .map(|row| {
            (
                row["label"].as_str().expect("label").to_owned(),
                row["value"].as_str().expect("value").to_owned(),
            )
        })
        .collect()
}

#[test]
fn the_settings_stats_rows_show_the_counts_and_the_import_date() {
    assert_eq!(
        rows_of(settings_stats_reply(&stats(Some("network")))),
        [
            ("Total bangs".to_owned(), "1,234,567".to_owned()),
            ("Unique services".to_owned(), "980".to_owned()),
            ("Source".to_owned(), "Downloaded from DuckDuckGo".to_owned()),
            ("Imported".to_owned(), "2026-11-15 10:30".to_owned()),
        ]
    );
}

#[test]
fn a_source_other_than_the_network_is_the_built_in_fallback() {
    let rows = rows_of(settings_stats_reply(&stats(Some("bundled"))));
    assert_eq!(rows[2].1, "Built-in fallback");
}

#[test]
fn stats_the_database_does_not_know_leave_their_rows_out() {
    let empty = BangStats {
        import_date: None,
        source: None,
        bang_count: None,
        domain_count: None,
    };
    assert_eq!(rows_of(settings_stats_reply(&empty)), []);
}

#[test]
fn counts_get_thousands_separators() {
    assert_eq!(group_thousands(0), "0");
    assert_eq!(group_thousands(999), "999");
    assert_eq!(group_thousands(1000), "1,000");
    assert_eq!(group_thousands(1_234_567), "1,234,567");
}

#[test]
fn an_import_date_that_is_no_timestamp_shows_as_it_is() {
    assert_eq!(import_date_text("yesterday"), "yesterday");
}

// ---- find_bang_token ----------------------------------

#[test]
fn find_bang_token_leading() {
    let (trigger, index) = find_bang_token("!g rust wasm").unwrap();
    assert_eq!(trigger, "g");
    assert_eq!(index, 0);
}

#[test]
fn find_bang_token_middle() {
    let (trigger, index) = find_bang_token("rust !g wasm").unwrap();
    assert_eq!(trigger, "g");
    assert_eq!(index, 1);
}

#[test]
fn find_bang_token_trailing() {
    let (trigger, index) = find_bang_token("rust wasm !crates").unwrap();
    assert_eq!(trigger, "crates");
    assert_eq!(index, 2);
}

#[test]
fn find_bang_token_first_of_multiple_wins() {
    let (trigger, _) = find_bang_token("!g rust !yt wasm").unwrap();
    assert_eq!(trigger, "g");
}

#[test]
fn find_bang_token_bare_bang_rejected() {
    // `!` by itself has an empty trigger — not a bang.
    assert!(find_bang_token("! hello").is_none());
    assert!(find_bang_token("hello !").is_none());
}

#[test]
fn find_bang_token_no_bang_present() {
    assert!(find_bang_token("plain query text").is_none());
}

#[test]
fn find_bang_token_empty_query() {
    assert!(find_bang_token("").is_none());
}

#[test]
fn find_bang_token_whitespace_only() {
    assert!(find_bang_token("   \t  ").is_none());
}

#[test]
fn find_bang_token_preserves_trigger_case() {
    // Trigger comparison is case-insensitive at the SQL
    // layer (COLLATE NOCASE); the parsed token itself
    // is returned as-is.
    let (trigger, _) = find_bang_token("!GitHub rust").unwrap();
    assert_eq!(trigger, "GitHub");
}

#[test]
fn find_bang_token_works_with_unicode_before() {
    let (trigger, index) = find_bang_token("café !fr breakfast").unwrap();
    assert_eq!((trigger, index), ("fr", 1));
    assert_eq!(
        remove_bang_token("café !fr breakfast", index),
        "café breakfast"
    );
}

// ---- remove_bang_token --------------------------------

#[test]
fn remove_bang_token_leading() {
    let (_, index) = find_bang_token("!g rust wasm").unwrap();
    assert_eq!(remove_bang_token("!g rust wasm", index), "rust wasm");
}

#[test]
fn remove_bang_token_middle_collapses_whitespace() {
    let (_, index) = find_bang_token("rust !g wasm").unwrap();
    assert_eq!(remove_bang_token("rust !g wasm", index), "rust wasm");
}

#[test]
fn remove_bang_token_trailing() {
    let (_, index) = find_bang_token("rust wasm !crates").unwrap();
    assert_eq!(remove_bang_token("rust wasm !crates", index), "rust wasm");
}

#[test]
fn remove_bang_token_only_bang() {
    let (_, index) = find_bang_token("!g").unwrap();
    assert_eq!(remove_bang_token("!g", index), "");
}

#[test]
fn remove_bang_token_multi_space_collapse() {
    // Three spaces between "foo" and "bar" should
    // collapse to one even without a bang removal.
    let (_, index) = find_bang_token("foo   !g   bar").unwrap();
    let out = remove_bang_token("foo   !g   bar", index);
    assert_eq!(out, "foo bar");
}

#[test]
fn remove_bang_token_leaves_tabs_and_newlines_collapsed() {
    let (_, index) = find_bang_token("rust\t!g\nwasm").unwrap();
    assert_eq!(remove_bang_token("rust\t!g\nwasm", index), "rust wasm");
}

// ---- parse_bang_json ----------------------------------

#[test]
fn parse_bang_json_minimal_entry() {
    let json = r#"[{"t":"g","s":"Google","u":"https://g.co/?q={{{s}}}","d":"g.co"}]"#;
    let entries = parse_bang_json(json).expect("parse");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].t, "g");
    assert_eq!(entries[0].s, "Google");
    assert_eq!(entries[0].d, "g.co");
    assert!(entries[0].c.is_none());
    assert!(entries[0].sc.is_none());
    assert_eq!(entries[0].r, 0);
}

#[test]
fn parse_bang_json_full_entry() {
    let json = r#"[{
            "t":"yt","s":"YouTube","u":"https://youtube.com/results?q={{{s}}}",
            "d":"youtube.com","c":"Entertainment","sc":"Video","r":1300
        }]"#;
    let entries = parse_bang_json(json).expect("parse");
    assert_eq!(entries[0].c.as_deref(), Some("Entertainment"));
    assert_eq!(entries[0].sc.as_deref(), Some("Video"));
    assert_eq!(entries[0].r, 1300);
}

#[test]
fn parse_bang_json_empty_array() {
    let entries = parse_bang_json("[]").expect("parse empty");
    assert!(entries.is_empty());
}

#[test]
fn parse_bang_json_rejects_malformed() {
    assert!(parse_bang_json("not json at all").is_err());
    assert!(parse_bang_json("[{").is_err());
}

#[test]
fn parse_bang_json_requires_string_t() {
    // `t` is declared `String` (no default), so a
    // missing field must error.
    let json = r#"[{"s":"Google","u":"https://g.co/","d":"g.co"}]"#;
    assert!(parse_bang_json(json).is_err());
}

// ---- insert_failure -----------------------------------

#[test]
fn a_failed_insert_names_the_bang_of_the_failing_row() {
    let rows = vec![vec![SqlValue::from("g")], vec![SqlValue::from("yt")]];
    let failure = BatchError {
        row: Some(1),
        error: SqlError::Full("the disk is full".into()),
    };
    assert_eq!(
        insert_failure(&rows, &failure),
        "insert bang `yt`: the disk is full"
    );
}

#[test]
fn a_failed_insert_before_any_row_names_no_bang() {
    let failure = BatchError {
        row: None,
        error: SqlError::Full("the disk is full".into()),
    };
    assert_eq!(
        insert_failure(&[], &failure),
        "insert bangs: the disk is full"
    );
}
