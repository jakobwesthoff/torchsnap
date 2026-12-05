// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Destination guard
//
// Which addresses count as private, and a DNS resolver for
// reqwest that hands the connector only the public answers
// for a name. reqwest connects to exactly the addresses its
// resolver returns, so the check holds for the address the
// connection goes to, also when a name answers differently
// from one lookup to the next (DNS rebinding).
//
// An IP literal in a URL never reaches a resolver: the
// connector connects to it directly. Callers check literals
// themselves with `is_private`.
// =========================================================

use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;

use crate::error::Cause;

// =========================================================
// Private addresses
// =========================================================

/// Whether `ip` is loopback, private, link-local, shared (CGNAT),
/// unspecified or another address a gadget request must not reach
/// unless its grant names it.
pub(crate) fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_private_v4(ip),
        IpAddr::V6(ip) => is_private_v6(ip),
    }
}

fn is_private_v4(ip: Ipv4Addr) -> bool {
    let [first, second, ..] = ip.octets();
    // 0.0.0.0/8, "this network" (RFC 1122 3.2.1.3), with the unspecified
    // address.
    first == 0
        // 127.0.0.0/8 (RFC 1122 3.2.1.3).
        || ip.is_loopback()
        // 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16 (RFC 1918).
        || ip.is_private()
        // 169.254.0.0/16 (RFC 3927), with the cloud metadata address.
        || ip.is_link_local()
        // 100.64.0.0/10, shared address space for carrier-grade NAT
        // (RFC 6598).
        || (first == 100 && second & 0b1100_0000 == 64)
}

fn is_private_v6(ip: Ipv6Addr) -> bool {
    let segments = ip.segments();
    // ::ffff:0:0/96, IPv4-mapped (RFC 4291 2.5.5.2): the socket connects
    // to the IPv4 address.
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_private_v4(mapped);
    }
    // 64:ff9b::/96, the NAT64 well-known prefix (RFC 6052): the gateway
    // connects to the embedded IPv4 address.
    if segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        let embedded = (u32::from(segments[6]) << 16) | u32::from(segments[7]);
        return is_private_v4(Ipv4Addr::from(embedded));
    }
    // 64:ff9b:1::/48, NAT64 prefixes for local use (RFC 8215): the
    // embedding depends on the network's prefix length, so the whole
    // range is refused.
    if segments[..3] == [0x64, 0xff9b, 1] {
        return true;
    }
    // ::/96: the unspecified address, loopback and the deprecated
    // IPv4-compatible addresses (RFC 4291 2.5.2, 2.5.3, 2.5.5.1).
    segments[..6] == [0; 6]
        // fc00::/7, unique local (RFC 4193).
        || ip.is_unique_local()
        // fe80::/10, link-local (RFC 4291 2.5.6).
        || ip.is_unicast_link_local()
        // fec0::/10, site-local, deprecated (RFC 3879).
        || segments[0] & 0xffc0 == 0xfec0
}

// =========================================================
// The resolver
// =========================================================

/// A name that resolves only to private addresses. Returned by the
/// resolver as the error itself, so a caller finds it among the sources
/// of the request's error.
#[derive(Debug, thiserror::Error)]
#[error("{host} resolves to the private address {address}")]
pub(crate) struct PrivateAddressRefused {
    pub(crate) host: String,
    pub(crate) address: IpAddr,
}

/// The answer of one lookup.
pub(crate) type LookupFuture = Pin<Box<dyn Future<Output = io::Result<Vec<IpAddr>>> + Send>>;

/// Resolves a host name to its addresses.
pub(crate) type Lookup = Arc<dyn Fn(String) -> LookupFuture + Send + Sync>;

/// The system's resolver (getaddrinfo on Tokio's blocking pool).
pub(crate) fn system_lookup() -> Lookup {
    Arc::new(|host| {
        Box::pin(async move {
            let answers = tokio::net::lookup_host((host.as_str(), 0)).await?;
            Ok(answers.map(|answer| answer.ip()).collect())
        })
    })
}

/// A reqwest resolver that returns only the public addresses of a name,
/// apart from the names a grant puts on the local network.
pub(crate) struct GuardedResolver {
    /// The grant names `localhost`, so it resolves to the loopback
    /// addresses.
    localhost: bool,
    /// Names whose answers are handed out whole, private addresses too.
    local_names: Arc<[String]>,
    lookup: Lookup,
}

impl GuardedResolver {
    pub(crate) fn new(localhost: bool, local_names: Vec<String>, lookup: Lookup) -> Self {
        Self {
            localhost,
            local_names: local_names.into(),
            lookup,
        }
    }
}

/// The addresses of `host` the connector may use.
///
/// `localhost` always means the loopback addresses and never goes to DNS;
/// it resolves only when the grant names it. A `local_name` (a name the
/// grant puts on the local network) keeps its whole answer. Any other
/// name keeps the public addresses of its answer. A refusal is the error
/// itself, not wrapped: a wrapping `io::Error` would hide it from a search
/// through the sources.
async fn vetted(
    host: String,
    localhost: bool,
    local_name: bool,
    lookup: Lookup,
) -> Result<Vec<IpAddr>, Cause> {
    if host == "localhost" {
        return if localhost {
            Ok(vec![Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()])
        } else {
            Err(Box::new(PrivateAddressRefused {
                host,
                address: Ipv4Addr::LOCALHOST.into(),
            }))
        };
    }

    let answers = lookup(host.clone()).await?;
    let Some(&first) = answers.first() else {
        return Err(format!("no addresses for {host}").into());
    };
    if local_name {
        return Ok(answers);
    }
    let public: Vec<IpAddr> = answers
        .into_iter()
        .filter(|address| !is_private(*address))
        .collect();
    if public.is_empty() {
        return Err(Box::new(PrivateAddressRefused {
            host,
            address: first,
        }));
    }
    Ok(public)
}

impl reqwest::dns::Resolve for GuardedResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        // A host name is the same in any case, and the URL parser that
        // checks a hop gives it in lowercase. A trailing dot stays, so
        // `localhost.` goes to DNS like any other name and its loopback
        // answer is refused.
        let host = name.as_str().to_ascii_lowercase();
        let localhost = self.localhost;
        let local_name = self.local_names.contains(&host);
        let lookup = Arc::clone(&self.lookup);
        Box::pin(async move {
            let addresses = vetted(host, localhost, local_name, lookup).await?;
            // Port 0: the connector puts in the URL's port.
            let addresses: reqwest::dns::Addrs = Box::new(
                addresses
                    .into_iter()
                    .map(|address| SocketAddr::new(address, 0)),
            );
            Ok(addresses)
        })
    }
}

#[cfg(test)]
mod tests {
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
        let (lookup, _) =
            fake_lookup(&["10.0.0.1", "93.184.216.34", "::1", "2606:4700:4700::1111"]);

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
}
