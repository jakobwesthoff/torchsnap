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
#[path = "destination_tests.rs"]
mod tests;
