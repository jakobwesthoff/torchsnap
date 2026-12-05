// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cases of the link rule: the links it accepts with their hosts, the
//! ones it refuses with the rule they break, and a combinatorial corpus
//! that every accepted link must keep the rule's guarantees on.

use crate::{LinkError, MAX_HOST_BYTES, MAX_LABEL_BYTES, MAX_LINK_BYTES, parse};

/// Links the rule accepts, with the host it shows for each.
const ACCEPTED: &[(&str, &str)] = &[
    ("https://example.com", "example.com"),
    ("http://example.com:8080/a?b#c", "example.com"),
    ("HTTPS://EXAMPLE.COM", "example.com"),
    ("https://xn--bcher-kva.example/", "xn--bcher-kva.example"),
    ("https://[2001:db8::1]/", "[2001:db8::1]"),
    ("https://[::1]:8080/path", "[::1]"),
    ("https://example.com.", "example.com."),
    ("https://example.com/a@b", "example.com"),
    ("https://example.com?next=@evil.example", "example.com"),
    ("https://example.com#frag@x", "example.com"),
    ("https://example.com/caf\u{e9}", "example.com"),
    ("https://192.168.0.1:65535/", "192.168.0.1"),
    ("https://a-b.c-d.example/", "a-b.c-d.example"),
    ("https://1.1.1.1/", "1.1.1.1"),
    ("https://0.0.0.0/", "0.0.0.0"),
    ("https://255.255.255.255:8080/", "255.255.255.255"),
    ("https://1.2.3.4./", "1.2.3.4."),
    ("https://3com.com/", "3com.com"),
    ("https://123.example.com/", "123.example.com"),
    ("https://a.0xg/", "a.0xg"),
    ("https://0x.example/", "0x.example"),
    ("https://xn--mnchen-3ya.de/", "xn--mnchen-3ya.de"),
];

/// Hosts a URL parser reads as an IPv4 address other than the one the
/// text spells, or refuses: the host shown for the link would name a
/// host the link does not go to.
const NUMERIC_HOSTS: &[&str] = &[
    "16843009",
    "16843009.",
    "0x7f.1",
    "0x7f.0x0.0x0.0x1",
    "0X7F",
    "0x",
    "127.1",
    "0177.0.0.1",
    "01.2.3.4",
    "1.2.3",
    "1.2.3.4.5",
    "1.2.3.4.5.",
    "1.2.3.256",
    "1.2.3.1000",
    "1.2.3.04",
    "0.0.0.00",
    "example.123",
    "example.0x1f",
    // Punycode labels that decode to ASCII only, which an older UTS46
    // reads as the text before the trailing hyphen.
    "xn--",
    "XN--",
    "xn--apple-.com",
    "XN--2130706433-",
    "example.xn--",
    "a.xn--b-",
];

/// Links the rule refuses, with the reason.
fn refused() -> Vec<(String, LinkError)> {
    let long_path = format!("https://example.com/{}", "a".repeat(2048));
    let label_64 = format!("https://{}.example/", "a".repeat(64));
    let host_254 = format!(
        "https://{}/",
        [63, 63, 63, 62].map(|n| "a".repeat(n)).join(".")
    );
    let mut cases: Vec<(&str, LinkError)> = vec![
        ("https://apple.com@evil.example/", LinkError::Userinfo),
        ("https://@evil.example/", LinkError::Userinfo),
        ("https://user:secret@evil.example/", LinkError::Userinfo),
        ("https:///path", LinkError::Host),
        ("https://", LinkError::Host),
        ("http://", LinkError::Host),
        ("https://?q=1", LinkError::Host),
        ("https://#x", LinkError::Host),
        ("https://:80/", LinkError::Host),
        ("javascript:alert(1)", LinkError::Scheme),
        ("ftp://x.example", LinkError::Scheme),
        ("https:example.com", LinkError::Scheme),
        ("https:/example.com", LinkError::Scheme),
        ("//example.com", LinkError::Scheme),
        ("httpx://example.com", LinkError::Scheme),
        ("htt", LinkError::Scheme),
        ("", LinkError::Scheme),
        (" https://example.com", LinkError::Scheme),
        ("https://exa\\mple.com", LinkError::Backslash),
        ("https://example.com/a\\b", LinkError::Backslash),
        ("https://b\u{fc}cher.example/", LinkError::NonAscii),
        ("https://ex\u{430}mple.com/", LinkError::NonAscii),
        ("https://exa mple.com", LinkError::Whitespace),
        ("https://example.com/\n", LinkError::Whitespace),
        ("https://example.com/a b", LinkError::Whitespace),
        ("https://example.com/\u{0}", LinkError::Control),
        ("https://example.com/\u{7f}", LinkError::Control),
        ("https://a..b.example/", LinkError::Host),
        ("https://.example.com/", LinkError::Host),
        ("https://example.com../", LinkError::Host),
        ("https://./", LinkError::Host),
        ("https://exa_mple.com/", LinkError::Host),
        ("https://exa*mple.com/", LinkError::Host),
        ("https://example.com:/", LinkError::Port),
        ("https://example.com:65536/", LinkError::Port),
        ("https://example.com:80a/", LinkError::Port),
        ("https://example.com:-1/", LinkError::Port),
        ("https://example.com:8:9/", LinkError::Port),
        ("https://[2001:db8::1", LinkError::Host),
        ("https://[]/", LinkError::Host),
        ("https://[zz::1]/", LinkError::Host),
        ("https://[2001:db8::1]x/", LinkError::Host),
        ("https://[2001:db8::1%25eth0]/", LinkError::Host),
        ("https://[abcd]/", LinkError::Host),
        ("https://[::1]:/", LinkError::Port),
    ];
    let owned: Vec<(String, LinkError)> = vec![
        (
            long_path,
            LinkError::TooLong {
                limit: MAX_LINK_BYTES,
            },
        ),
        (label_64, LinkError::Host),
        (host_254, LinkError::Host),
    ];
    let mut all: Vec<(String, LinkError)> = cases
        .drain(..)
        .map(|(link, error)| (link.to_owned(), error))
        .collect();
    all.extend(owned);
    all.extend(
        NUMERIC_HOSTS
            .iter()
            .map(|host| (format!("https://{host}/"), LinkError::Host)),
    );
    all
}

#[test]
fn accepted_links_parse_and_name_their_host() {
    for (url, host) in ACCEPTED {
        let parsed = parse(url).unwrap_or_else(|error| panic!("{url:?} refused: {error:?}"));
        assert_eq!(parsed.host(), *host, "{url}");
        assert_eq!(parsed.url(), *url);
    }
}

#[test]
fn refused_links_name_the_rule_they_break() {
    for (url, expected) in refused() {
        let shown: String = url.chars().take(60).collect();
        assert_eq!(parse(&url), Err(expected), "{shown:?}");
    }
}

#[test]
fn the_limits_have_the_documented_values() {
    assert_eq!(MAX_LINK_BYTES, 2048);
    assert_eq!(MAX_HOST_BYTES, 253);
    assert_eq!(MAX_LABEL_BYTES, 63);
}

#[test]
fn the_length_limit_is_2048_bytes_inclusive() {
    let prefix = "https://example.com/";
    let exact = format!("{prefix}{}", "a".repeat(MAX_LINK_BYTES - prefix.len()));
    assert_eq!(exact.len(), MAX_LINK_BYTES);
    assert!(parse(&exact).is_ok());
    assert_eq!(
        parse(&format!("{exact}a")),
        Err(LinkError::TooLong {
            limit: MAX_LINK_BYTES
        })
    );
}

/// The limit counts bytes, not characters: a path of two-byte characters
/// reaches it at half the characters.
#[test]
fn the_length_limit_counts_bytes_of_multibyte_characters() {
    let prefix = "https://example.com/";
    let wide_fit = format!(
        "{prefix}{}",
        "\u{e9}".repeat((MAX_LINK_BYTES - prefix.len()) / 2)
    );
    assert_eq!(wide_fit.len(), MAX_LINK_BYTES);
    assert!(parse(&wide_fit).is_ok());
    assert_eq!(
        parse(&format!("{wide_fit}a")),
        Err(LinkError::TooLong {
            limit: MAX_LINK_BYTES
        })
    );
}

/// A host of `lengths` label sizes, joined by dots.
fn host_of(lengths: &[usize]) -> String {
    lengths
        .iter()
        .map(|length| "a".repeat(*length))
        .collect::<Vec<_>>()
        .join(".")
}

#[test]
fn label_and_host_limits_are_inclusive() {
    let label_63 = format!("https://{}.example/", "a".repeat(63));
    assert!(parse(&label_63).is_ok());
    // 63 + 1 + 63 + 1 + 63 + 1 + 61 = 253 bytes.
    let host_253 = format!("https://{}/", host_of(&[63, 63, 63, 61]));
    assert!(parse(&host_253).is_ok(), "253 bytes");
    let label_64 = format!("https://{}.example/", "a".repeat(64));
    assert_eq!(parse(&label_64), Err(LinkError::Host));
    let host_254 = format!("https://{}/", host_of(&[63, 63, 63, 62]));
    assert_eq!(parse(&host_254), Err(LinkError::Host));
}

/// The host limit counts the root's trailing dot.
#[test]
fn the_host_limit_counts_the_trailing_dot() {
    let fits = format!("https://{}./", host_of(&[63, 63, 63, 60]));
    assert!(parse(&fits).is_ok(), "252 bytes and the dot");
    let over = format!("https://{}./", host_of(&[63, 63, 63, 61]));
    assert_eq!(parse(&over), Err(LinkError::Host));
}

/// A label at the length limit still gets the number and punycode checks.
#[test]
fn a_label_at_the_length_limit_is_still_checked_for_punycode_and_numbers() {
    let punycode = format!("https://xn--{}.example/", "a".repeat(59));
    assert!(parse(&punycode).is_ok());
    let ascii_only_punycode = format!("https://xn--{}-.example/", "a".repeat(58));
    assert_eq!(parse(&ascii_only_punycode), Err(LinkError::Host));
    let number = format!("https://{}.1.1.1/", "1".repeat(63));
    assert_eq!(parse(&number), Err(LinkError::Host));
}

#[test]
fn a_port_of_65535_passes_and_65536_does_not() {
    assert!(parse("https://example.com:65535").is_ok());
    assert_eq!(parse("https://example.com:65536"), Err(LinkError::Port));
    assert!(parse("https://example.com:0").is_ok());
}

#[test]
fn the_shown_host_never_includes_a_userinfo_part() {
    // The rule that makes the shown host trustworthy: whatever the
    // target says before an `@` in the authority is refused, so the
    // host shown is the host the link goes to.
    for url in [
        "https://apple.com@evil.example/",
        "https://apple.com:x@evil.example/",
    ] {
        assert!(parse(url).is_err(), "{url}");
    }
}

#[test]
fn numeric_hosts_that_a_url_parser_reads_as_an_address_are_refused() {
    let accepted: Vec<&str> = NUMERIC_HOSTS
        .iter()
        .copied()
        .filter(|host| parse(&format!("https://{host}/")).is_ok())
        .collect();
    assert!(
        accepted.is_empty(),
        "accepted though a URL parser reads them as another address: {accepted:?}"
    );
}

#[test]
fn a_canonical_dotted_quad_is_accepted_and_shown_as_written() {
    let refused: Vec<&str> = ["1.1.1.1", "192.168.1.1", "10.0.0.255", "0.0.0.0"]
        .into_iter()
        .filter(|quad| {
            !parse(&format!("https://{quad}:8080/x")).is_ok_and(|parsed| parsed.host() == *quad)
        })
        .collect();
    assert!(refused.is_empty(), "{refused:?}");
}

const CORPUS_SCHEMES: &[&str] = &[
    "https://",
    "http://",
    "HTTPS://",
    "Http://",
    "hTtPs://",
    "https://https://",
    "h\u{e9}ttps://",
    "\u{e9}ttps://",
    "https:\\\\",
    "ftp://",
    "https:/",
    "https:",
    "//",
    "",
    "javascript:",
    " https://",
];
const CORPUS_USERINFO: &[&str] = &["", "apple.com@", "@", "user:secret@", ":@", "a@b@"];
const CORPUS_HOSTS: &[&str] = &[
    "example.com",
    "EXAMPLE.com",
    "example.com.",
    "a-b.example",
    "a_b.example",
    "xn--bcher-kva.example",
    "b\u{fc}cher.example",
    "ex\u{430}mple.com",
    "192.168.0.1",
    "1.1.1.1",
    "1.2.3.4.",
    "16843009",
    "0x7f.1",
    "127.1",
    "0177.0.0.1",
    "1.2.3.256",
    "1.2.3.04",
    "3com.com",
    "example.123",
    "xn--",
    "xn--apple-.com",
    "XN--2130706433-.example",
    "xn--mnchen-3ya.de",
    "[2001:db8::1]",
    "[2001:DB8::1]",
    "[::1]",
    "[::]",
    "[:]",
    "[1]",
    "[::1]x",
    "[[::1]]",
    "[2001:db8::1%25eth0]",
    "[2001:db8::\u{ff11}]",
    "[zz::1]",
    "[abcd]",
    "[]",
    "[2001:db8::1",
    "a..b",
    "a.b..",
    "-",
    "a-.example",
    "-a.example",
    "ex%41mple.com",
    "ex+mple.com",
    "exa\u{a0}mple.com",
    "exa\u{200b}mple.com",
    "0X7F",
    "0x",
    "0xg",
    "a.0xg",
    "0x.example",
    "1e3",
    "1.2.3.4.5",
    "1.2.3",
    "1.2.3.1000",
    "01.2.3.4",
    "0.0.0.0",
    "255.255.255.255",
    "XN--",
    "example.xn--",
    "a.xn--b-",
    "XN--2130706433-",
    "xn--a-b",
    "\u{ff11}.1.1.1",
    ".example.com",
    "exa mple.com",
    "exa\\mple.com",
    "exa*mple.com",
    "",
    ".",
];
const CORPUS_PORTS: &[&str] = &[
    "",
    ":",
    ":80",
    ":0",
    ":65535",
    ":65536",
    ":80a",
    ":8:9",
    ":-1",
    ":+80",
    ":00080",
    ":99999999999",
    ":\u{ff18}\u{ff10}",
    ":0x50",
    ":80.0",
];
const CORPUS_TAILS: &[&str] = &[
    "",
    "/",
    "/a/b",
    "/a@b",
    "?q=@x",
    "#f@g",
    "/caf\u{e9}",
    "/a b",
    "/a\\b",
    "/\n",
    "/\u{0}",
    "/\u{7f}",
    "/\r",
    "/\t",
    "/\u{a0}",
    "/\u{85}",
    "/\u{2028}",
    "/\u{3000}",
    "/\u{200b}",
    "/\u{feff}",
    "/\u{1f600}",
    "?",
    "#",
    "/%20",
];

/// The schemes of [`CORPUS_SCHEMES`] the rule accepts, in the spellings a
/// browser reads alike.
const VALID_SCHEMES: &[&str] = &["https://", "http://", "HTTPS://", "Http://", "hTtPs://"];

/// How many of the [`CORPUS_SCHEMES`] x [`CORPUS_USERINFO`] x
/// [`CORPUS_HOSTS`] x [`CORPUS_PORTS`] x [`CORPUS_TAILS`] combinations the
/// rule accepts. A change of the rule or of the corpus that moves it has to
/// move this number on purpose.
const ACCEPTED_COMBINATIONS: usize = 8126;

/// One combination of the corpus: its parts and the link they make.
struct Combination<'a> {
    url: String,
    scheme: &'a str,
    userinfo: &'a str,
    host: &'a str,
}

/// Runs `check` over every combination of the corpus with the rule's
/// verdict, and counts the combinations and the accepted ones.
fn run_corpus(mut check: impl FnMut(&Combination, bool)) -> (usize, usize) {
    let mut checked = 0usize;
    let mut accepted = 0usize;
    for scheme in CORPUS_SCHEMES {
        for userinfo in CORPUS_USERINFO {
            for host in CORPUS_HOSTS {
                for port in CORPUS_PORTS {
                    for tail in CORPUS_TAILS {
                        let combination = Combination {
                            url: format!("{scheme}{userinfo}{host}{port}{tail}"),
                            scheme,
                            userinfo,
                            host,
                        };
                        let ok = parse(&combination.url).is_ok();
                        check(&combination, ok);
                        checked += 1;
                        accepted += usize::from(ok);
                    }
                }
            }
        }
    }
    (checked, accepted)
}

/// What the rule promises about an accepted link, over the whole corpus:
/// the link starts with `http://` or `https://`, has no whitespace,
/// control character or backslash, and no `@` before the end of its
/// authority. Behind a valid scheme the host it shows is the host written
/// in the combination. (Some combinations of a broken scheme and a path
/// make a valid link, such as `https:/` and `/a/b`, whose host is `a`.)
#[test]
fn every_accepted_combination_shows_the_host_it_goes_to() {
    let (checked, accepted) = run_corpus(|combination, ok| {
        if !ok {
            return;
        }
        let url = &combination.url;
        let parsed = parse(url).expect("the combination was accepted");
        assert!(
            VALID_SCHEMES
                .iter()
                .any(|scheme| url[..scheme.len()].eq_ignore_ascii_case(scheme)),
            "{url:?}"
        );
        assert!(url.len() <= MAX_LINK_BYTES, "{url:?}");
        assert!(
            !url.chars()
                .any(|c| c.is_whitespace() || c.is_control() || c == '\\'),
            "{url:?}"
        );
        assert_eq!(parsed.url(), url);
        if VALID_SCHEMES.contains(&combination.scheme) {
            assert!(
                combination.userinfo.is_empty(),
                "{url:?} keeps a user-info part"
            );
            assert_eq!(
                parsed.host(),
                combination.host.to_ascii_lowercase(),
                "{url:?}"
            );
        }
    });
    assert!(checked > 100_000, "{checked} combinations");
    assert_eq!(accepted, ACCEPTED_COMBINATIONS);
}

/// A user-info part and a host with a byte outside ASCII are refused
/// behind every valid scheme, whatever follows.
#[test]
fn every_combination_with_userinfo_or_a_non_ascii_host_is_refused() {
    let mut refused = 0usize;
    run_corpus(|combination, ok| {
        let bad = !combination.userinfo.is_empty() || !combination.host.is_ascii();
        if VALID_SCHEMES.contains(&combination.scheme) && bad {
            assert!(!ok, "{:?} is accepted", combination.url);
            refused += 1;
        }
    });
    assert!(refused > 10_000, "{refused} refusals");
}
