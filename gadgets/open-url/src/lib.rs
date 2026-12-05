// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Open URL Gadget (WASM)
//
// Detects URLs in the search query — both explicit
// `http(s)://...` and bare domains like `example.com` — and
// surfaces a single result that opens the URL in the default
// browser. Bare domains are validated against the Public
// Suffix List via the `addr` crate so random dot-separated
// words don't produce false positives.
//
// Metadata enrichment (page title, favicon) comes from the
// host's `website-metadata` interface. A search answers from
// what the host's cache holds or from what an earlier lookup
// found, and a cold domain starts one `lookup` task whose
// answer refreshes the search. The asymmetric explicit-vs-bare
// handling is load-bearing: a bare domain nobody has answered
// for shows nothing, and one the host can't reach is
// suppressed entirely, while an explicit-scheme URL always
// produces a result, with its fallback row until the lookup
// has answered.
// =========================================================

use std::cell::RefCell;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;
use torchsnap_gadget_sdk::website_metadata::Metadata;

/// The key of the lookup task. One key for every domain: a lookup
/// for another domain replaces the running one and cancels its
/// request, so only the domain on screen is fetched.
const LOOKUP_TASK: &str = "lookup";

/// Same priority tier as bangs. Lower than a perfect title
/// match plus heavy frecency, high enough to stay near the top
/// when present.
const URL_SCORE: u32 = 500;

/// How many looked-up sites the gadget keeps. The answer that finds the
/// map full empties it first.
const MAX_REMEMBERED_SITES: usize = 64;

struct OpenUrlPlugin {
    /// What the lookups found, by domain. Answers the search when
    /// the host's cache is cold again.
    looked_up: HashMap<String, Site>,
    /// The domain the running lookup is for. `search` takes `&self`
    /// and starts the lookup, so this is where it records that.
    pending: RefCell<Option<String>>,
}
define_gadget!(OpenUrlPlugin);

// =========================================================
// URL detection
// =========================================================

/// A URL parsed from the user's search query.
struct DetectedUrl {
    /// Full URL including scheme.
    full_url: String,
    /// Bare host (e.g. `github.com`), used for the metadata
    /// lookup and, through [`row_key`], for frecency tracking.
    domain: String,
    /// `true` if the user typed an explicit `http(s)://`.
    /// Drives the asymmetric handling of `Unreachable` in
    /// `search()`.
    has_explicit_scheme: bool,
}

/// Detect a URL in the query, returning `None` for inputs
/// that don't look like one.
///
/// Two parse paths:
///
/// 1. **Explicit scheme.** `url::Url::parse` accepts the
///    query as-is. We require `http`/`https` and a host.
///    No PSL check — the user committed to the URL by
///    typing the scheme, even oddities like `localhost:8080`
///    or intranet hostnames are valid.
/// 2. **Bare domain.** Prepend `https://`, parse, extract
///    the host, then validate via
///    `addr::parse_domain_name(host).has_known_suffix()`.
///    The PSL check is what filters typo-words like
///    `hello.notarealtld` while still accepting
///    `example.co.uk` and other multi-label TLDs.
fn detect_url(query: &str) -> Option<DetectedUrl> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Ok(parsed) = url::Url::parse(trimmed) {
        let scheme = parsed.scheme();
        if (scheme == "http" || scheme == "https") && parsed.host_str().is_some() {
            let domain = parsed
                .host_str()
                .expect("host presence checked above")
                .to_string();
            return Some(DetectedUrl {
                full_url: parsed.to_string(),
                domain,
                has_explicit_scheme: true,
            });
        }
    }

    // An `@` before the path would make the text before it userinfo,
    // which turns an email address into a URL for its mail domain. A
    // typed URL with credentials takes the explicit-scheme path above.
    let authority = trimmed.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return None;
    }

    let candidate = format!("https://{trimmed}");
    let parsed = url::Url::parse(&candidate).ok()?;
    let host = parsed.host_str()?;

    let domain_name = addr::parse_domain_name(host).ok()?;
    if !domain_name.has_known_suffix() {
        return None;
    }

    // Reject inputs that *are* a public suffix with nothing
    // below it. The PSL contains single-label gTLDs (`google`,
    // `app`, `dev`, …) and multi-label suffixes (`co.uk`),
    // and `parse_domain_name` happily accepts a query that
    // matches one of them — so `google` and `google.` would
    // both pass `has_known_suffix` despite having no
    // registrable name. `root()` returns `Some` only when
    // there is at least one label below the suffix, which is
    // the actual signal we want for "this is a real bare
    // domain candidate".
    domain_name.root()?;

    Some(DetectedUrl {
        full_url: candidate,
        domain: host.to_string(),
        has_explicit_scheme: false,
    })
}

// =========================================================
// Search
// =========================================================

/// What a URL result's actions do, and the message of the lookup
/// task. The actions carry the full URL.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum Command {
    OpenUrl(String),
    CopyUrl(String),
    /// A lookup finished for the domain. `None` is an answer that
    /// says nothing (the host's `pending`), which is looked up again.
    Looked(String, Option<Site>),
}

/// What is known about a site, in the shape the gadget keeps and the
/// task message carries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Site {
    Found {
        title: Option<String>,
        favicon: Option<String>,
    },
    /// Reachable, but the host extracted no title or favicon.
    NoData,
    Unreachable,
}

impl Site {
    /// `None` for `Pending`: nothing is known yet.
    fn of(metadata: Metadata) -> Option<Self> {
        match metadata {
            Metadata::Found(entry) => Some(Site::Found {
                title: entry.title,
                favicon: entry.favicon,
            }),
            Metadata::NoData => Some(Site::NoData),
            Metadata::Unreachable => Some(Site::Unreachable),
            Metadata::Pending => None,
        }
    }
}

/// Look `domain` up and say how it went. The host judges the domain when
/// the fetch starts, so a domain that is no bare host is a refused start
/// and a warning. Any other failed lookup is a bug of the manifest or the
/// host, so it is logged as an error. Both count as unreachable.
async fn look_up(domain: String) -> Command {
    let site = match website_metadata::lookup(&domain).await {
        Ok(metadata) => Site::of(metadata),
        Err(RequestError::Rejected(StartError::InvalidArgument(reason))) => {
            warn!(domain = domain, reason = reason; "website-metadata rejected domain as invalid");
            Some(Site::Unreachable)
        }
        Err(error) => {
            error!(domain = domain; "website-metadata lookup failed: {error:?}");
            Some(Site::Unreachable)
        }
    };
    Command::Looked(domain, site)
}

/// The bytes a row key may have. The host drops a row with a longer key.
const MAX_KEY_BYTES: usize = 128;

/// The key of `domain`'s row. The host counts and stores frecency by row
/// key, so every domain gets its own: the domain itself, or for a domain
/// over [`MAX_KEY_BYTES`] its start, `~` and a hash of the whole domain.
/// The hash must stay the same across builds or a stored count loses its
/// row, which rules out `std`'s `DefaultHasher`.
fn row_key(domain: &str) -> String {
    if domain.len() <= MAX_KEY_BYTES {
        return domain.to_owned();
    }
    let hash = format!("~{:016x}", fnv1a(domain.as_bytes()));
    // Hosts are ASCII after the URL parser's IDNA step, but the cut
    // backs off to a char boundary so no host can make it panic.
    let mut cut = MAX_KEY_BYTES - hash.len();
    while !domain.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}{hash}", &domain[..cut])
}

/// The 64-bit FNV-1a hash, whose output is fixed by its definition.
fn fnv1a(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    bytes.iter().fold(OFFSET_BASIS, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(PRIME)
    })
}

/// The row for a detected URL: Enter opens it, Cmd+C copies it.
fn url_row(key: String, title: String, url: &str, icon: Icon) -> ui::Item<Command> {
    ui::item(key, title)
        .subtitle(format!("Open {url}"))
        .icon(icon)
        .primary("Open in Browser", Command::OpenUrl(url.to_string()))
        .copy(Action::labeled(
            "Copy URL",
            Command::CopyUrl(url.to_string()),
        ))
}

/// The icon for a site: its favicon reference when the host has one,
/// the generic globe otherwise.
fn site_icon(favicon: Option<String>) -> Icon {
    favicon.map_or_else(|| Icon::HeroIcon("globe-alt".to_string()), Icon::AssetIcon)
}

impl Gadget for OpenUrlPlugin {
    type Msg = Command;

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Command>), String> {
        info!("Open URL enabled");
        let gadget = OpenUrlPlugin {
            looked_up: HashMap::new(),
            pending: RefCell::new(None),
        };
        Ok((gadget, Cmd::none()))
    }

    fn stop(self) {
        info!("Open URL disabled");
    }

    fn update(&mut self, event: GadgetEvent<Command>) -> Cmd<Command> {
        match event {
            GadgetEvent::Msg(Command::OpenUrl(url)) => match opener::open_url(&url) {
                Ok(()) => Cmd::dismiss(),
                Err(error) => Cmd::show_message(format!("open URL: {error:?}")),
            },
            GadgetEvent::Msg(Command::CopyUrl(url)) => match clipboard::write_text(&url) {
                Ok(()) => Cmd::dismiss(),
                Err(error) => Cmd::show_message(format!("copy URL to clipboard: {error}")),
            },
            GadgetEvent::Msg(Command::Looked(domain, site)) => {
                self.pending
                    .borrow_mut()
                    .take_if(|pending| *pending == domain);
                if let Some(site) = site {
                    // A full map is emptied whole, every older answer
                    // with it, and the newest answer starts the next
                    // one. No answer is worth the bookkeeping of
                    // ranking them: a forgotten site is looked up
                    // again on its next keystroke.
                    if self.looked_up.len() >= MAX_REMEMBERED_SITES {
                        self.looked_up.clear();
                    }
                    self.looked_up.insert(domain, site);
                }
                Cmd::rerun_query()
            }
            _ => Cmd::none(),
        }
    }

    fn query(&self, request: &QueryRequest) -> (QueryResponse<Command>, Cmd<Command>) {
        let query = request.query.as_str();
        let Some(detected) = detect_url(query) else {
            return (QueryResponse::nothing(), Cmd::none());
        };

        // The host's cache first: it is the freshest answer. A cold
        // cache falls back to what an earlier lookup found, and only a
        // domain with neither gets a lookup. The host fetches on a
        // `lookup` task, never inside this keystroke.
        let known = Site::of(website_metadata::lookup_cached(&detected.domain))
            .or_else(|| self.looked_up.get(&detected.domain).cloned());
        let Some(site) = known else {
            let lookup = self.start_lookup(&detected.domain);
            if detected.has_explicit_scheme {
                // The user committed to the URL by typing the scheme,
                // so the row shows its fallback until the lookup
                // answers.
                let row = url_row(
                    row_key(&detected.domain),
                    detected.domain,
                    &detected.full_url,
                    site_icon(None),
                );
                return (QueryResponse::results(vec![row.scored(URL_SCORE)]), lookup);
            }
            // A bare domain's row depends on whether the host can
            // reach it. Showing nothing until the lookup answers keeps
            // typo-words ending in `.com` from flickering in and out.
            return (QueryResponse::nothing(), lookup);
        };

        let (title, icon) = match site {
            Site::Found { title, favicon } => (
                title.unwrap_or_else(|| detected.domain.clone()),
                site_icon(favicon),
            ),
            // Reachable but no metadata: the fallback in both branches.
            Site::NoData => (detected.domain.clone(), site_icon(None)),
            Site::Unreachable if detected.has_explicit_scheme => {
                (detected.domain.clone(), site_icon(None))
            }
            // A bare domain that is unreachable is suppressed, so
            // typo-words ending in `.com` don't litter results with
            // entries that go nowhere.
            Site::Unreachable => return (QueryResponse::nothing(), Cmd::none()),
        };

        let entry =
            url_row(row_key(&detected.domain), title, &detected.full_url, icon).scored(URL_SCORE);

        (QueryResponse::results(vec![entry]), Cmd::none())
    }
}

impl OpenUrlPlugin {
    /// The task that looks `domain` up, unless that lookup runs already.
    fn start_lookup(&self, domain: &str) -> Cmd<Command> {
        let mut pending = self.pending.borrow_mut();
        if pending.as_deref() == Some(domain) {
            return Cmd::none();
        }
        *pending = Some(domain.to_owned());
        Cmd::task(LOOKUP_TASK, look_up(domain.to_owned()))
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
mod tests {
    use super::*;

    use torchsnap_gadget_sdk::testing::{self, Fakes};
    use torchsnap_gadget_sdk::torchsnap::host::website_metadata::{CacheEntry, LookupResult};

    fn started() -> testing::TestGadget<OpenUrlPlugin> {
        testing::start::<OpenUrlPlugin>().expect("open-url starts")
    }

    fn answer(gadget: &testing::TestGadget<OpenUrlPlugin>, query: &str) -> QueryResponse<Command> {
        testing::query(gadget, query).0
    }

    fn hit(title: Option<&str>, favicon: Option<&str>) -> LookupResult {
        LookupResult::Hit(CacheEntry {
            title: title.map(str::to_owned),
            description: None,
            favicon: favicon.map(str::to_owned),
            props: Vec::new(),
        })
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
        Fakes::current().set_website("quiet.example.com", LookupResult::ReachableNoData);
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
        Fakes::current().set_website("typo.example.com", LookupResult::Unreachable);
        assert!(testing::query(&gadget, "typo.example.com").0.is_nothing());
    }

    #[test]
    fn an_unreachable_site_with_a_typed_scheme_still_gets_a_row() {
        let gadget = started();
        Fakes::current().set_website("localhost", LookupResult::Unreachable);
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

        Fakes::current().set_website(domain, LookupResult::Unreachable);
        let rows = answer(gadget, &format!("https://{domain}"))
            .results
            .expect("the typed scheme commits to a row");
        let encoded = model::encode_results(&rows, |command| Ok(format!("{command:?}")));
        let checked =
            model::validate_results(&encoded.tree, &model::Caps::HOST).expect("the rows validate");
        let items = checked.value.items();
        assert_eq!(items.len(), 1, "{:?}", checked.diagnostics);
        items[0].key().to_owned()
    }

    /// The host drops a row whose key is over 128 bytes, so a long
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
    use torchsnap_gadget_sdk::torchsnap::host::website_metadata::WebsiteMetadataError;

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
        Fakes::current().set_website(domain, LookupResult::Pending);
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
        let cmd = answer_metadata(
            &mut gadget,
            "typo.example.com",
            Ok(LookupResult::Unreachable),
        );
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
            [Effect::ShowMessage(text)] => assert!(text.starts_with("open URL: "), "{text}"),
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
}
