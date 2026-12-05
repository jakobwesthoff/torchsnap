// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn ip(text: &str) -> IpAddr {
    text.parse().expect("a test address")
}

/// `localhost` is answered from the hosts file, so no network is
/// asked, and every address it names is a loopback one.
#[tokio::test]
async fn the_system_lookup_resolves_localhost_to_loopback_addresses() {
    let addresses = system_lookup()("localhost".to_owned())
        .await
        .expect("the system resolves localhost");

    assert!(!addresses.is_empty());
    assert!(
        addresses.iter().all(|address| address.is_loopback()),
        "{addresses:?}"
    );
}

/// A literal address needs no lookup and comes back as it is.
#[tokio::test]
async fn the_system_lookup_returns_a_literal_address_unchanged() {
    let addresses = system_lookup()("192.0.2.7".to_owned())
        .await
        .expect("a literal address resolves");

    assert_eq!(addresses, [ip("192.0.2.7")]);
}

#[test]
fn the_private_ranges_and_their_edges() {
    let cases = [
        // 0.0.0.0/8, "this network" (RFC 1122)
        ("0.0.0.0", true),
        ("0.255.255.255", true),
        ("1.0.0.0", false),
        // 10.0.0.0/8 (RFC 1918)
        ("9.255.255.255", false),
        ("10.0.0.0", true),
        ("10.255.255.255", true),
        ("11.0.0.0", false),
        // 100.64.0.0/10, shared address space (RFC 6598)
        ("100.63.255.255", false),
        ("100.64.0.0", true),
        ("100.127.255.255", true),
        ("100.128.0.0", false),
        // 127.0.0.0/8, loopback
        ("126.255.255.255", false),
        ("127.0.0.0", true),
        ("127.255.255.255", true),
        ("128.0.0.0", false),
        // 169.254.0.0/16, link-local (RFC 3927)
        ("169.253.255.255", false),
        ("169.254.0.0", true),
        ("169.254.169.254", true),
        ("169.254.255.255", true),
        ("169.255.0.0", false),
        // 172.16.0.0/12 (RFC 1918)
        ("172.15.255.255", false),
        ("172.16.0.0", true),
        ("172.31.255.255", true),
        ("172.32.0.0", false),
        // 192.168.0.0/16 (RFC 1918)
        ("192.167.255.255", false),
        ("192.168.0.0", true),
        ("192.168.255.255", true),
        ("192.169.0.0", false),
        ("8.8.8.8", false),
        // ::/96: unspecified, loopback, IPv4-compatible (RFC 4291)
        ("::", true),
        ("::1", true),
        ("::2", true),
        ("::1:0:0", false),
        // ::ffff:0:0/96, IPv4-mapped: the IPv4 address decides
        ("::ffff:0:0", true),
        ("::ffff:127.0.0.1", true),
        ("::ffff:10.0.0.1", true),
        ("::ffff:8.8.8.8", false),
        // 64:ff9b::/96, NAT64 (RFC 6052): the IPv4 address decides
        ("64:ff9b::7f00:1", true),
        ("64:ff9b::808:808", false),
        // 64:ff9b:1::/48, NAT64 for local use (RFC 8215): refused outright
        ("64:ff9b:1::a00:1", true),
        ("64:ff9b:1::808:808", true),
        // fc00::/7, unique local (RFC 4193)
        ("fbff::1", false),
        ("fc00::", true),
        ("fdff:ffff::", true),
        ("fe00::1", false),
        ("fe7f::1", false),
        // fe80::/10, link-local (RFC 4291)
        ("fe80::1", true),
        ("febf::1", true),
        // fec0::/10, site-local, deprecated (RFC 3879)
        ("fec0::1", true),
        ("ff00::1", false),
        ("2606:4700:4700::1111", false),
    ];
    for (address, private) in cases {
        assert_eq!(is_private(ip(address)), private, "{address}");
    }
}

/// A lookup that answers every name with `answers` and counts its
/// calls.
fn fake_lookup(answers: &[&str]) -> (Lookup, Arc<AtomicUsize>) {
    let answers: Vec<IpAddr> = answers.iter().map(|text| ip(text)).collect();
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let lookup: Lookup = Arc::new(move |_host| {
        counted.fetch_add(1, Ordering::SeqCst);
        let answers = answers.clone();
        Box::pin(async move { Ok(answers) })
    });
    (lookup, calls)
}

#[tokio::test]
async fn a_mixed_answer_keeps_only_the_public_addresses() {
    let (lookup, _) = fake_lookup(&["10.0.0.1", "93.184.216.34", "::1", "2606:4700:4700::1111"]);

    let addresses = vetted("mixed.test".into(), false, false, lookup)
        .await
        .expect("public addresses remain");

    assert_eq!(
        addresses,
        vec![ip("93.184.216.34"), ip("2606:4700:4700::1111")]
    );
}

#[tokio::test]
async fn an_all_private_answer_is_refused_naming_the_first_address() {
    let (lookup, _) = fake_lookup(&["192.168.1.1", "127.0.0.1"]);

    let error = vetted("rebind.test".into(), false, false, lookup)
        .await
        .expect_err("no public address remains");

    let refused = error
        .downcast_ref::<PrivateAddressRefused>()
        .unwrap_or_else(|| panic!("not a PrivateAddressRefused: {error}"));
    assert_eq!(refused.host, "rebind.test");
    assert_eq!(refused.address, ip("192.168.1.1"));
    assert_eq!(
        error.to_string(),
        "rebind.test resolves to the private address 192.168.1.1"
    );
}

#[tokio::test]
async fn a_local_network_name_keeps_its_private_answers() {
    use reqwest::dns::Resolve;

    let (lookup, _) = fake_lookup(&["192.168.1.20", "100.101.102.103"]);
    let resolver = GuardedResolver::new(false, vec!["nas.lan".into()], lookup);

    let local: Vec<SocketAddr> = resolver
        .resolve("nas.lan".parse().expect("a valid name"))
        .await
        .expect("a local name resolves privately")
        .collect();
    assert_eq!(
        local,
        vec![
            SocketAddr::new(ip("192.168.1.20"), 0),
            SocketAddr::new(ip("100.101.102.103"), 0)
        ]
    );

    let other = resolver
        .resolve("other.lan".parse().expect("a valid name"))
        .await;
    assert!(other.is_err(), "another name is still filtered");

    let capitals = resolver
        .resolve("NAS.lan".parse().expect("a valid name"))
        .await;
    assert!(capitals.is_ok(), "a name is the same in capitals");
}

#[tokio::test]
async fn localhost_never_reaches_the_lookup() {
    let (lookup, calls) = fake_lookup(&["93.184.216.34"]);

    let granted = vetted("localhost".into(), true, false, Arc::clone(&lookup))
        .await
        .expect("a granted localhost resolves");
    assert_eq!(granted, vec![ip("127.0.0.1"), ip("::1")]);

    let error = vetted("localhost".into(), false, false, lookup)
        .await
        .expect_err("localhost without the grant is refused");
    assert!(
        error.downcast_ref::<PrivateAddressRefused>().is_some(),
        "{error}"
    );

    assert_eq!(calls.load(Ordering::SeqCst), 0, "localhost went to DNS");
}

#[tokio::test]
async fn an_empty_answer_is_an_error() {
    let (lookup, _) = fake_lookup(&[]);

    let error = vetted("empty.test".into(), false, false, lookup)
        .await
        .expect_err("no address at all");

    assert_eq!(error.to_string(), "no addresses for empty.test");
}

#[tokio::test]
async fn a_lookup_error_passes_through() {
    let lookup: Lookup = Arc::new(|_host| {
        Box::pin(async { Err(io::Error::other("failed to lookup address information")) })
    });

    let error = vetted("broken.test".into(), false, false, lookup)
        .await
        .expect_err("the lookup failed");

    assert!(error.downcast_ref::<io::Error>().is_some(), "{error}");
}

#[tokio::test]
async fn the_resolver_hands_out_port_zero() {
    use reqwest::dns::Resolve;

    let (lookup, _) = fake_lookup(&["93.184.216.34"]);
    let resolver = GuardedResolver::new(false, Vec::new(), lookup);

    let addresses: Vec<SocketAddr> = resolver
        .resolve("public.test".parse().expect("a valid name"))
        .await
        .expect("a public answer")
        .collect();

    assert_eq!(addresses, vec![SocketAddr::new(ip("93.184.216.34"), 0)]);
}
