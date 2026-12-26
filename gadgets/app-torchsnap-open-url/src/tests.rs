// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

use torchsnap_gadget_sdk::testing::{self, Fakes};
use torchsnap_gadget_sdk::website_metadata::CacheEntry;

fn started() -> testing::TestGadget<OpenUrlPlugin> {
    testing::start::<OpenUrlPlugin>().expect("open-url starts")
}

fn answer(gadget: &testing::TestGadget<OpenUrlPlugin>, query: &str) -> QueryResponse<Command> {
    testing::query(gadget, query).0
}

fn hit(title: Option<&str>, favicon: Option<&str>) -> Metadata {
    Metadata::Found(CacheEntry::new(title, None, favicon))
}

fn error_records() -> usize {
    Fakes::current()
        .take_logs()
        .into_iter()
        .filter(|record| matches!(record.level, torchsnap_gadget_sdk::logging::Level::Error))
        .count()
}

#[test]
fn a_site_the_host_knows_shows_its_title_and_favicon() {
    let gadget = started();
    Fakes::current().set_website(
        "example.com",
        hit(
            Some("Example Domain"),
            Some("torchsnap-favicon://localhost/e.png"),
        ),
    );
    let response = answer(&gadget, "example.com/page");
    let rows = response.rows();
    assert_eq!(rows.len(), 1);
    let row = &rows[0].item;
    assert_eq!(row.key(), "example.com");
    assert_eq!(row.title_text(), "Example Domain");
    assert_eq!(row.subtitle_text(), Some("Open https://example.com/page"));
    assert_eq!(
        row.icon_ref(),
        Some(&Icon::AssetIcon(
            "torchsnap-favicon://localhost/e.png".into()
        ))
    );
    assert_eq!(rows[0].score, URL_SCORE);
}

#[test]
fn a_site_without_a_title_is_titled_by_its_domain() {
    let gadget = started();
    Fakes::current().set_website("example.com", hit(None, None));
    let response = answer(&gadget, "example.com");
    let rows = response.rows();
    assert_eq!(rows[0].item.title_text(), "example.com");
    assert_eq!(
        rows[0].item.icon_ref(),
        Some(&Icon::HeroIcon("globe-alt".into()))
    );
}

#[test]
fn a_reachable_site_without_data_gets_the_globe_and_its_domain() {
    let gadget = started();
    Fakes::current().set_website("quiet.example.com", Metadata::NoData);
    let response = answer(&gadget, "quiet.example.com");
    let rows = response.rows();
    assert_eq!(rows[0].item.title_text(), "quiet.example.com");
    assert_eq!(
        rows[0].item.icon_ref(),
        Some(&Icon::HeroIcon("globe-alt".into()))
    );
}

#[test]
fn an_unreachable_bare_domain_is_suppressed() {
    let gadget = started();
    Fakes::current().set_website("typo.example.com", Metadata::Unreachable);
    assert!(testing::query(&gadget, "typo.example.com").0.is_nothing());
}

#[test]
fn an_unreachable_site_with_a_typed_scheme_still_gets_a_row() {
    let gadget = started();
    Fakes::current().set_website("localhost", Metadata::Unreachable);
    let response = answer(&gadget, "http://localhost:8080");
    let rows = response.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].item.title_text(), "localhost");
}

/// The host counts frecency by row key, so each domain's row has a
/// key of its own.
#[test]
fn two_domains_get_two_keys() {
    let gadget = started();
    Fakes::current().set_website("github.com", hit(Some("GitHub"), None));
    Fakes::current().set_website("example.com", hit(Some("Example"), None));
    let github = answer(&gadget, "github.com");
    let example = answer(&gadget, "example.com/page");
    assert_eq!(github.rows()[0].item.key(), "github.com");
    assert_eq!(example.rows()[0].item.key(), "example.com");
}

/// A page whose title shows nothing is a title the host would refuse the
/// answer for, so the row is titled with the domain instead.
#[test]
fn a_page_title_that_shows_nothing_gives_the_row_the_domain_as_its_title() {
    let gadget = started();
    for (index, title) in ["", "   ", "\u{200b}\u{7}"].into_iter().enumerate() {
        let domain = format!("blank{index}.com");
        Fakes::current().set_website(&domain, hit(Some(title), None));
        // `testing::query` fails the test when the host would refuse the
        // answer.
        let response = answer(&gadget, &domain);
        assert_eq!(response.rows()[0].item.title_text(), domain, "{title:?}");
    }
}

/// A domain of 200 bytes: three labels of 63 letters and `abcd.com`.
fn long_domain(tail: &str) -> String {
    let domain = format!(
        "{}.{}.{}.{tail}",
        "a".repeat(63),
        "b".repeat(63),
        "c".repeat(63)
    );
    assert_eq!(domain.len(), 200);
    domain
}

/// The row a typed URL to `domain` gets, as the host takes it.
fn validated_key(gadget: &testing::TestGadget<OpenUrlPlugin>, domain: &str) -> String {
    use torchsnap_gadget_sdk::model;

    Fakes::current().set_website(domain, Metadata::Unreachable);
    let rows = answer(gadget, &format!("https://{domain}"))
        .results
        .expect("the typed scheme commits to a row");
    let encoded = model::encode_results(&rows, |command| Ok(format!("{command:?}")));
    let checked =
        testing::validate_results(&encoded.tree, &testing::Caps::HOST).expect("the rows validate");
    let items = checked.items();
    assert_eq!(items.len(), 1);
    items[0].key().to_owned()
}

/// The host refuses a row whose key is over 128 bytes, so a long
/// domain's key is its first 111 bytes, `~` and the hash of the whole
/// domain. The key is pinned: frecency is stored by it, and a
/// different key would lose what the user opened.
#[test]
fn a_domain_of_200_bytes_gets_one_valid_key_of_its_own() {
    let gadget = started();
    let domain = long_domain("abcd.com");
    let key = validated_key(&gadget, &domain);
    assert_eq!(key, format!("{}~4dbe6b0d6d4e62ac", &domain[..111]));
    assert_eq!(key.len(), 128);
}

#[test]
fn a_long_key_is_cut_at_a_char_boundary() {
    // 100 two-byte letters: byte 111 falls inside one of them.
    let host = "é".repeat(100);
    let key = row_key(&host);
    assert_eq!(
        key,
        format!("{}~{:016x}", "é".repeat(55), fnv1a(host.as_bytes()))
    );
    assert_eq!(key.len(), 127);
}

#[test]
fn fnv1a_gives_the_published_test_vectors() {
    assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv1a(b"foobar"), 0x8594_4171_f739_67e8);
}

#[test]
fn a_domain_of_exactly_128_bytes_is_its_own_key() {
    let domain = format!("{}.{}.com", "a".repeat(63), "b".repeat(60));
    assert_eq!(domain.len(), 128);
    assert_eq!(row_key(&domain), domain);
}

#[test]
fn two_long_domains_sharing_a_prefix_get_different_keys() {
    let gadget = started();
    let first = validated_key(&gadget, &long_domain("abcd.com"));
    let second = validated_key(&gadget, &long_domain("efgh.com"));
    assert_ne!(first, second);
}

#[test]
fn a_lookup_the_test_did_not_set_up_counts_as_unreachable_and_is_reported() {
    let gadget = started();
    assert!(testing::query(&gadget, "unset.example.com").0.is_nothing());
    assert_eq!(answer(&gadget, "https://unset.example.com").rows().len(), 1);
    assert!(error_records() >= 1, "the SDK reports the denied lookup");
}

// ----- lookups that answer later ------------------------

use torchsnap_gadget_sdk::testing::{RequestKind, answer_metadata, pending};
use torchsnap_gadget_sdk::website_metadata::WebsiteMetadataError;

/// The domains the gadget waits on a metadata answer for.
fn waiting_for() -> Vec<String> {
    pending()
        .into_iter()
        .filter(|request| request.kind == RequestKind::Metadata)
        .map(|request| request.target)
        .collect()
}

/// A host whose cache is cold for `domain`, as it is the first time.
fn cold(domain: &str) {
    Fakes::current().set_website(domain, Metadata::Pending);
}

#[test]
fn a_bare_domain_nobody_looked_up_shows_nothing_and_asks_for_the_lookup() {
    let gadget = started();
    cold("example.com");
    assert!(testing::query(&gadget, "example.com").0.is_nothing());
    assert_eq!(waiting_for(), ["example.com"]);
}

#[test]
fn the_answer_to_a_lookup_refreshes_the_search_and_the_row_appears() {
    let mut gadget = started();
    cold("example.com");
    assert!(testing::query(&gadget, "example.com").0.is_nothing());
    let cmd = answer_metadata(
        &mut gadget,
        "example.com",
        Ok(hit(
            Some("Example Domain"),
            Some("torchsnap-favicon://localhost/e.png"),
        )),
    );
    assert_eq!(cmd.effects(), [Effect::RerunQuery]);
    let response = answer(&gadget, "example.com");
    let rows = response.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].item.title_text(), "Example Domain");
    assert_eq!(
        rows[0].item.icon_ref(),
        Some(&Icon::AssetIcon(
            "torchsnap-favicon://localhost/e.png".into()
        ))
    );
    assert!(
        waiting_for().is_empty(),
        "the answered domain is not asked again"
    );
}

#[test]
fn a_bare_domain_the_lookup_found_unreachable_stays_hidden() {
    let mut gadget = started();
    cold("typo.example.com");
    assert!(testing::query(&gadget, "typo.example.com").0.is_nothing());
    let cmd = answer_metadata(&mut gadget, "typo.example.com", Ok(Metadata::Unreachable));
    assert_eq!(cmd.effects(), [Effect::RerunQuery]);
    assert!(testing::query(&gadget, "typo.example.com").0.is_nothing());
    assert!(
        waiting_for().is_empty(),
        "an unreachable answer is remembered"
    );
}

#[test]
fn a_typed_scheme_shows_its_fallback_at_once_and_the_title_when_it_arrives() {
    let mut gadget = started();
    cold("example.com");
    let first = answer(&gadget, "https://example.com");
    assert_eq!(first.rows()[0].item.title_text(), "example.com");
    assert_eq!(first.rows()[0].item.key(), "example.com");
    assert_eq!(waiting_for(), ["example.com"]);
    let cmd = answer_metadata(&mut gadget, "example.com", Ok(hit(Some("Example"), None)));
    assert_eq!(cmd.effects(), [Effect::RerunQuery]);
    let second = answer(&gadget, "https://example.com");
    assert_eq!(second.rows()[0].item.title_text(), "Example");
}

#[test]
fn the_same_domain_searched_again_while_it_is_pending_starts_no_second_lookup() {
    let gadget = started();
    cold("example.com");
    let _ = testing::query(&gadget, "example.com");
    let _ = testing::query(&gadget, "example.com/page");
    let _ = testing::query(&gadget, "example.com/page/two");
    assert_eq!(waiting_for(), ["example.com"]);
}

#[test]
fn a_lookup_for_another_domain_replaces_the_running_one_and_cancels_its_request() {
    let gadget = started();
    cold("github.co");
    cold("github.com");
    let _ = testing::query(&gadget, "github.co");
    let first = pending()[0].id;
    let _ = testing::query(&gadget, "github.com");
    assert_eq!(waiting_for(), ["github.com"]);
    assert_eq!(Fakes::current().cancelled_requests(), [first]);
}

#[test]
fn a_lookup_the_host_refuses_is_logged_and_counts_as_unreachable() {
    let mut gadget = started();
    cold("example.com");
    let _ = testing::query(&gadget, "example.com");
    let _ = error_records();
    let cmd = answer_metadata(
        &mut gadget,
        "example.com",
        Err(WebsiteMetadataError::Other("no grant".into())),
    );
    assert_eq!(cmd.effects(), [Effect::RerunQuery]);
    assert_eq!(error_records(), 1);
    assert!(testing::query(&gadget, "example.com").0.is_nothing());
}

/// The host judges a domain when the fetch starts, so a domain that is
/// no bare host reaches the gadget as a refused start, a warning and
/// not an error: the input was wrong, not the manifest.
#[test]
fn a_domain_the_host_refuses_to_fetch_is_a_warning_and_counts_as_unreachable() {
    let gadget = started();
    cold("localhost");
    let _ = error_records();
    Fakes::current().refuse_next_start(
        RequestKind::Metadata,
        StartError::InvalidArgument("invalid domain: localhost".into()),
    );

    let _ = testing::query(&gadget, "http://localhost");

    let records = Fakes::current().take_logs();
    assert!(
        records.iter().any(|record| matches!(
            record.level,
            torchsnap_gadget_sdk::logging::Level::Warn
        ) && record.message.contains("rejected domain as invalid")),
        "{records:?}"
    );
    assert!(
        !records
            .iter()
            .any(|record| matches!(record.level, torchsnap_gadget_sdk::logging::Level::Error)),
        "{records:?}"
    );
}

#[test]
fn the_sites_the_gadget_remembers_are_bounded() {
    let mut gadget = started();
    for index in 0..=MAX_REMEMBERED_SITES {
        let domain = format!("site{index}.example.com");
        cold(&domain);
        let _ = testing::query(&gadget, &domain);
        let _ = answer_metadata(&mut gadget, domain.as_str(), Ok(hit(Some("T"), None)));
    }
    let newest = format!("site{MAX_REMEMBERED_SITES}.example.com");
    cold(&newest);
    assert_eq!(
        answer(&gadget, &newest).rows().len(),
        1,
        "the newest answer is kept"
    );
    assert!(waiting_for().is_empty());

    let oldest = "site0.example.com";
    assert!(testing::query(&gadget, oldest).0.is_nothing());
    assert_eq!(
        waiting_for(),
        [oldest],
        "an older answer is forgotten and looked up again"
    );
}

#[test]
fn text_that_is_no_url_takes_no_part() {
    let gadget = started();
    assert!(testing::query(&gadget, "hello world").0.is_nothing());
}

#[test]
fn opening_a_url_asks_the_opener_and_dismisses() {
    let mut gadget = started();
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::OpenUrl("https://example.com".into())),
    );
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(
        Fakes::current().opened(),
        [torchsnap_gadget_sdk::testing::Opened::Url(
            "https://example.com".into()
        )]
    );
}

#[test]
fn copying_a_url_writes_the_clipboard_and_dismisses() {
    let mut gadget = started();
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::CopyUrl("https://example.com".into())),
    );
    assert_eq!(cmd.effects(), [Effect::Dismiss]);
    assert_eq!(
        testing::clipboard_text().as_deref(),
        Some("https://example.com")
    );
}

#[test]
fn a_failing_opener_shows_the_error_and_writes_no_record_of_its_own() {
    let mut gadget = started();
    Fakes::current().fail_opener(true);
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::OpenUrl("https://example.com".into())),
    );
    match cmd.effects().as_slice() {
        [Effect::ShowMessage(text)] => {
            assert_eq!(text, "open URL: the test switched the opener to fail");
        }
        other => panic!("expected the failure message, got {other:?}"),
    }
    assert_eq!(error_records(), 0);
}

#[test]
fn a_failing_clipboard_shows_the_error_and_writes_no_record_of_its_own() {
    let mut gadget = started();
    Fakes::current().fail_clipboard(true);
    let cmd = testing::update(
        &mut gadget,
        GadgetEvent::Msg(Command::CopyUrl("https://example.com".into())),
    );
    match cmd.effects().as_slice() {
        [Effect::ShowMessage(text)] => {
            assert!(text.starts_with("copy URL to clipboard: "), "{text}")
        }
        other => panic!("expected the failure message, got {other:?}"),
    }
    assert_eq!(error_records(), 0);
}

#[test]
fn url_actions_open_on_enter_and_copy_on_cmd_c() {
    let row = url_row(
        "example.com".into(),
        "Example".into(),
        "https://example.com/path",
        site_icon(None),
    );
    let actions = row.actions();
    assert_eq!(
        actions.primary,
        Some(Action::labeled(
            "Open in Browser",
            Command::OpenUrl("https://example.com/path".into())
        ))
    );
    assert_eq!(
        actions.copy,
        Some(Action::labeled(
            "Copy URL",
            Command::CopyUrl("https://example.com/path".into())
        ))
    );
    assert_eq!(actions.iter().count(), 2);
    assert_eq!(row.key(), "example.com");
    assert_eq!(row.title_text(), "Example");
    assert_eq!(row.subtitle_text(), Some("Open https://example.com/path"));
}

#[test]
fn a_favicon_reference_becomes_an_asset_icon() {
    assert_eq!(
        site_icon(Some("torchsnap-favicon://localhost/a.png".into())),
        Icon::AssetIcon("torchsnap-favicon://localhost/a.png".into())
    );
}

#[test]
fn a_site_without_a_favicon_gets_the_globe() {
    assert_eq!(site_icon(None), Icon::HeroIcon("globe-alt".into()));
}

#[test]
fn explicit_https_url() {
    let result = detect_url("https://github.com/user/repo").unwrap();
    assert_eq!(result.domain, "github.com");
    assert_eq!(result.full_url, "https://github.com/user/repo");
    assert!(result.has_explicit_scheme);
}

#[test]
fn explicit_http_url() {
    let result = detect_url("http://example.com").unwrap();
    assert_eq!(result.domain, "example.com");
    assert!(result.has_explicit_scheme);
}

#[test]
fn bare_domain_with_valid_tld() {
    let result = detect_url("github.com").unwrap();
    assert_eq!(result.domain, "github.com");
    assert_eq!(result.full_url, "https://github.com");
    assert!(!result.has_explicit_scheme);
}

#[test]
fn bare_domain_with_path() {
    let result = detect_url("github.com/user/repo").unwrap();
    assert_eq!(result.domain, "github.com");
    assert_eq!(result.full_url, "https://github.com/user/repo");
    assert!(!result.has_explicit_scheme);
}

#[test]
fn bare_domain_with_invalid_tld() {
    assert!(detect_url("hello.notarealtld").is_none());
}

#[test]
fn bare_suffix_alone_rejected() {
    // `google` is a single-label gTLD on the PSL — the suffix
    // matches but there is no registrable name below it.
    assert!(detect_url("google").is_none());
}

#[test]
fn bare_suffix_with_trailing_dot_rejected() {
    // `addr` strips the trailing dot before parsing, so this
    // collapses to the same case as `bare_suffix_alone_rejected`.
    assert!(detect_url("google.").is_none());
}

// Without a scheme, text before `@` would become userinfo, so an
// email address would turn into an "Open https://…" result for its
// mail domain.
#[test]
fn bare_email_address_rejected() {
    assert!(detect_url("jane.doe@gmail.com").is_none());
    assert!(detect_url("jane:secret@example.com").is_none());
    assert!(detect_url("@example.com/path").is_none());
}

#[test]
fn explicit_scheme_with_userinfo_kept() {
    let result = detect_url("https://user:pass@example.com").unwrap();
    assert_eq!(result.domain, "example.com");
    assert!(result.has_explicit_scheme);
}

#[test]
fn bare_domain_with_at_in_path_kept() {
    let result = detect_url("medium.com/@jane").unwrap();
    assert_eq!(result.domain, "medium.com");
    assert_eq!(result.full_url, "https://medium.com/@jane");
}

#[test]
fn bare_multilabel_suffix_alone_rejected() {
    // `co.uk` is itself a public suffix; without a registrable
    // label below it there is no real domain to open.
    assert!(detect_url("co.uk").is_none());
}

#[test]
fn plain_word_no_dot() {
    assert!(detect_url("firefox").is_none());
}

#[test]
fn empty_query() {
    assert!(detect_url("").is_none());
}

#[test]
fn whitespace_only() {
    assert!(detect_url("   ").is_none());
}

#[test]
fn query_with_spaces() {
    assert!(detect_url("hello world").is_none());
}

#[test]
fn ftp_scheme_ignored() {
    assert!(detect_url("ftp://files.example.com").is_none());
}

#[test]
fn url_with_query_params() {
    let result = detect_url("https://search.example.com?q=test&lang=en").unwrap();
    assert_eq!(result.domain, "search.example.com");
    assert!(result.has_explicit_scheme);
}

#[test]
fn bare_domain_co_uk_tld() {
    let result = detect_url("example.co.uk").unwrap();
    assert_eq!(result.domain, "example.co.uk");
    assert!(!result.has_explicit_scheme);
}

#[test]
fn url_with_port() {
    let result = detect_url("https://localhost:8080/api").unwrap();
    assert_eq!(result.domain, "localhost");
    assert!(result.has_explicit_scheme);
}
