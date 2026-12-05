// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cases of the link rule. The same corpus runs through the ui
//! crate's `is_safe_link` in the app's tests, so the two cannot drift.

use crate::ui::link::{self, LinkError};

/// Links the rule accepts, with the host it shows for each.
pub(crate) const ACCEPTED: &[(&str, &str)] = &[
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
pub(crate) const NUMERIC_HOSTS: &[&str] = &[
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
pub(crate) fn refused() -> Vec<(String, LinkError)> {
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
        (long_path, LinkError::TooLong),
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
        let parsed = link::parse(url).unwrap_or_else(|error| panic!("{url:?} refused: {error:?}"));
        assert_eq!(parsed.host(), *host, "{url}");
        assert_eq!(parsed.url(), *url);
    }
}

#[test]
fn refused_links_name_the_rule_they_break() {
    for (url, expected) in refused() {
        let shown: String = url.chars().take(60).collect();
        assert_eq!(link::parse(&url), Err(expected), "{shown:?}");
    }
}

#[test]
fn the_length_limit_is_2048_bytes_inclusive() {
    let prefix = "https://example.com/";
    let exact = format!("{prefix}{}", "a".repeat(2048 - prefix.len()));
    assert_eq!(exact.len(), 2048);
    assert!(link::parse(&exact).is_ok());
    assert_eq!(link::parse(&format!("{exact}a")), Err(LinkError::TooLong));
}

#[test]
fn label_and_host_limits_are_inclusive() {
    let label_63 = format!("https://{}.example/", "a".repeat(63));
    assert!(link::parse(&label_63).is_ok());
    // 63 + 1 + 63 + 1 + 63 + 1 + 61 = 253 bytes.
    let host_253 = format!(
        "https://{}/",
        [63, 63, 63, 61].map(|n| "a".repeat(n)).join(".")
    );
    assert!(link::parse(&host_253).is_ok(), "253 bytes");
    let label_64 = format!("https://{}.example/", "a".repeat(64));
    assert_eq!(link::parse(&label_64), Err(LinkError::Host));
    let host_254 = format!(
        "https://{}/",
        [63, 63, 63, 62].map(|n| "a".repeat(n)).join(".")
    );
    assert_eq!(link::parse(&host_254), Err(LinkError::Host));
}

#[test]
fn a_port_of_65535_passes_and_65536_does_not() {
    assert!(link::parse("https://example.com:65535").is_ok());
    assert_eq!(
        link::parse("https://example.com:65536"),
        Err(LinkError::Port)
    );
    assert!(link::parse("https://example.com:0").is_ok());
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
        assert!(link::parse(url).is_err(), "{url}");
    }
}

#[test]
fn numeric_hosts_that_a_url_parser_reads_as_an_address_are_refused() {
    let accepted: Vec<&str> = NUMERIC_HOSTS
        .iter()
        .copied()
        .filter(|host| link::parse(&format!("https://{host}/")).is_ok())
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
            !link::parse(&format!("https://{quad}:8080/x"))
                .is_ok_and(|parsed| parsed.host() == *quad)
        })
        .collect();
    assert!(refused.is_empty(), "{refused:?}");
}
