// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Markdown parser and the gadget validator judge links with two
//! implementations of one rule, because the Markdown crate may not
//! depend on the gadget model. This test runs one corpus through both so
//! they cannot drift apart.

use torchsnap_gadget_ui::ui::link;
use torchsnap_markdown::is_safe_link;

const SCHEMES: &[&str] = &[
    "https://",
    "http://",
    "HTTPS://",
    "Http://",
    "ftp://",
    "https:/",
    "https:",
    "//",
    "",
    "javascript:",
    " https://",
];
const USERINFO: &[&str] = &["", "apple.com@", "@", "user:secret@", ":@"];
const HOSTS: &[&str] = &[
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
    "[::1]",
    "[zz::1]",
    "[abcd]",
    "[]",
    "[2001:db8::1",
    "a..b",
    ".example.com",
    "exa mple.com",
    "exa\\mple.com",
    "exa*mple.com",
    "",
    ".",
];
const PORTS: &[&str] = &[
    "", ":", ":80", ":0", ":65535", ":65536", ":80a", ":8:9", ":-1",
];
const TAILS: &[&str] = &[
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
];

#[test]
fn both_rules_agree_on_every_combination() {
    let mut checked = 0usize;
    let mut accepted = 0usize;
    for scheme in SCHEMES {
        for userinfo in USERINFO {
            for host in HOSTS {
                for port in PORTS {
                    for tail in TAILS {
                        let url = format!("{scheme}{userinfo}{host}{port}{tail}");
                        let model = link::parse(&url).is_ok();
                        assert_eq!(
                            is_safe_link(&url),
                            model,
                            "the rules disagree on {url:?} (the gadget model says {model})"
                        );
                        checked += 1;
                        accepted += usize::from(model);
                    }
                }
            }
        }
    }
    assert!(checked > 100_000, "{checked} combinations");
    assert!(accepted > 500, "the corpus accepts only {accepted} links");
}

#[test]
fn both_rules_agree_on_the_length_and_label_limits() {
    let prefix = "https://example.com/";
    let at_limit = format!("{prefix}{}", "a".repeat(2048 - prefix.len()));
    let over = format!("{at_limit}a");
    let label_63 = format!("https://{}.example/", "a".repeat(63));
    let label_64 = format!("https://{}.example/", "a".repeat(64));
    let host_253 = format!(
        "https://{}/",
        [63, 63, 63, 61].map(|n| "a".repeat(n)).join(".")
    );
    let host_254 = format!(
        "https://{}/",
        [63, 63, 63, 62].map(|n| "a".repeat(n)).join(".")
    );
    for (url, expected) in [
        (at_limit, true),
        (over, false),
        (label_63, true),
        (label_64, false),
        (host_253, true),
        (host_254, false),
    ] {
        let shown: String = url.chars().take(40).collect();
        assert_eq!(link::parse(&url).is_ok(), expected, "model: {shown}");
        assert_eq!(is_safe_link(&url), expected, "ui: {shown}");
    }
}
