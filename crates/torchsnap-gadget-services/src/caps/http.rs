// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// HttpCap
//
// Permissioned HTTP client capability. The gadget's grant is
// checked for the request URL and again for every redirect
// hop, by the same `Grant::check_hop`, so a server on a
// granted origin cannot send the request somewhere else. A
// wildcard `"*"` entry permits any http or https origin.
//
// Private destinations (loopback, private, link-local and
// the like, see `network::destination`) are refused, also
// under `"*"`, unless an entry names the IP literal or
// `localhost` for that scheme and port. A literal in a URL is
// checked by `check_hop`; a name is resolved by the
// `GuardedResolver`, which hands the connector only public
// addresses, so the check holds for the address connected to.
// The names of `local-network` origins keep their private
// answers; the user accepted at install that their DNS decides.
//
// Two clients are maintained: a default one and a lazily
// initialized insecure-TLS variant for `insecure_tls`
// requests. Both carry the hop check and the resolver.
// =========================================================

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use std::net::IpAddr;

use url::{Host, Url};

use crate::network::{
    GuardedResolver, Http, Lookup, PrivateAddressRefused, is_private, system_lookup,
};
use torchsnap_base::error::Cause;
use torchsnap_gadget_manifest::permissions::HttpPermissionsDef;
use torchsnap_gadget_ui::limits::MAX_HTTP_BODY_BYTES;

// =========================================================
// Native types
// =========================================================

#[derive(Debug)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Other(String),
}

pub struct HttpRequest {
    pub url: String,
    pub method: HttpMethod,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub timeout_ms: Option<u32>,
    pub max_body_bytes: Option<u64>,
    pub insecure_tls: bool,
}

#[derive(Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum HttpCapError {
    #[error("origin not permitted: {0}")]
    Denied(String),
    #[error("connection refused")]
    ConnectionRefused(#[source] Cause),
    #[error("request timed out")]
    TimedOut,
    #[error("dns lookup failed")]
    DnsFailed(#[source] Cause),
    #[error("tls handshake failed")]
    TlsFailed(#[source] Cause),
    #[error("invalid url")]
    InvalidUrl(#[source] url::ParseError),
    /// The WIT contract has no variant for this: a gadget sees it as
    /// `other`.
    #[error("invalid HTTP method `{method}`")]
    InvalidMethod {
        method: String,
        #[source]
        source: Cause,
    },
    /// A private destination the grant does not name, or one a redirect
    /// from a public server leads to. The payload says which.
    #[error("private address not permitted")]
    PrivateAddress(String),
    #[error("transport error")]
    Other(#[source] Cause),
}

impl HttpCapError {
    /// The text of the WIT variant's payload: the outer message of the
    /// source, which is what a gadget saw before the source was kept.
    /// The chain below goes to the host's log only.
    pub fn guest_message(&self) -> String {
        match self {
            Self::Denied(origin) => origin.clone(),
            Self::PrivateAddress(refusal) => refusal.clone(),
            Self::ConnectionRefused(source)
            | Self::DnsFailed(source)
            | Self::TlsFailed(source)
            | Self::Other(source) => source.to_string(),
            Self::InvalidUrl(source) => format!("could not parse URL: {source}"),
            Self::InvalidMethod { method, source } => {
                format!("invalid HTTP method `{method}`: {source}")
            }
            Self::TimedOut => self.to_string(),
        }
    }

    fn from_request_error(e: anyhow::Error) -> Self {
        // A redirect the grant refused, or a name the resolver refused,
        // ends the request with the refusal as a source; it decides the
        // kind before any text does. The resolver's refusal would match
        // "dns" below.
        let root: &(dyn std::error::Error + 'static) = e.as_ref();
        if let Some(refusal) = torchsnap_base::error::find_source::<Refusal>(root) {
            return refusal.clone().into();
        }
        if let Some(refused) = torchsnap_base::error::find_source::<PrivateAddressRefused>(root) {
            return Self::PrivateAddress(refused.to_string());
        }

        if let Some(re) = e.downcast_ref::<reqwest::Error>()
            && re.is_timeout()
        {
            return Self::TimedOut;
        }

        let chain: Vec<String> = e.chain().map(|c| c.to_string()).collect();
        let chain_lower: Vec<String> = chain.iter().map(|s| s.to_lowercase()).collect();
        let any_contains = |needle: &str| chain_lower.iter().any(|s| s.contains(needle));

        if any_contains("timed out") || any_contains("deadline has elapsed") {
            return Self::TimedOut;
        }
        if any_contains("connection refused")
            || any_contains("econnrefused")
            || any_contains("connection reset")
        {
            return Self::ConnectionRefused(e.into());
        }
        if any_contains("dns")
            || any_contains("name resolution")
            || any_contains("nodename nor servname")
            || any_contains("failed to lookup address")
        {
            return Self::DnsFailed(e.into());
        }
        if any_contains("tls")
            || any_contains("certificate")
            || any_contains("self-signed")
            || any_contains("self signed")
            || any_contains("ssl")
            || any_contains("handshake")
        {
            return Self::TlsFailed(e.into());
        }

        Self::Other(e.into())
    }
}

// =========================================================
// Grant
// =========================================================

/// What a gadget's `[permissions.http]` lets a request reach, checked
/// for the request URL and for every redirect hop.
struct Grant {
    /// The entries as the manifest parser normalised them:
    /// `scheme://host[:port]` origins, or `"*"`.
    origins: Vec<String>,
    /// `"*"` is among the entries.
    any_origin: bool,
    /// The private destinations entries other than `"*"` name literally.
    private: Vec<PrivateGrant>,
    /// The `local-network` entries: origins whose names may resolve to
    /// private addresses.
    local_origins: Vec<String>,
    /// The host names of `local_origins`, which the resolver lets resolve
    /// to private addresses.
    local_names: Vec<String>,
    /// Whether private destinations are checked at all; `false` only for
    /// tests that serve on loopback under `"*"`.
    check_addresses: bool,
}

/// A private destination a manifest entry names: an IP literal or
/// `localhost`, for one scheme and port.
#[derive(Debug, PartialEq)]
struct PrivateGrant {
    scheme: String,
    host: PrivateHost,
    port: u16,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum PrivateHost {
    /// An address as the socket sees it: an IPv4-mapped IPv6 address is
    /// its IPv4 address.
    Ip(IpAddr),
    /// The loopback addresses, under the one name that means them.
    Localhost,
}

/// The private destination `url` names by itself, if any: a private IP
/// literal or `localhost`. Any other name says nothing until it is
/// resolved.
fn private_host(url: &Url) -> Option<PrivateHost> {
    let ip = match url.host()? {
        Host::Ipv4(ip) => IpAddr::V4(ip),
        Host::Ipv6(ip) => IpAddr::V6(ip),
        Host::Domain(name) => return (name == "localhost").then_some(PrivateHost::Localhost),
    };
    is_private(ip).then_some(PrivateHost::Ip(ip.to_canonical()))
}

/// Why the grant refuses a URL. A refused redirect ends the request with
/// the refusal among the sources of its error, where `from_request_error`
/// finds it again.
#[derive(Debug, Clone, thiserror::Error)]
enum Refusal {
    #[error("origin not permitted: {0}")]
    Origin(String),
    #[error("{origin} is a private address")]
    PrivateHost { origin: String },
}

impl From<Refusal> for HttpCapError {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Origin(origin) => Self::Denied(origin),
            Refusal::PrivateHost { .. } => Self::PrivateAddress(refusal.to_string()),
        }
    }
}

impl Grant {
    fn new(origins: Vec<String>, local_origins: Vec<String>, check_addresses: bool) -> Self {
        let any_origin = origins.iter().any(|origin| origin == "*");
        let private = origins
            .iter()
            .filter_map(|origin| Url::parse(origin).ok())
            .filter_map(|url| {
                Some(PrivateGrant {
                    host: private_host(&url)?,
                    port: url.port_or_known_default()?,
                    scheme: url.scheme().to_owned(),
                })
            })
            .collect();
        let local_names = local_origins
            .iter()
            .filter_map(|origin| Url::parse(origin).ok())
            .filter_map(|url| match url.host() {
                Some(Host::Domain(name)) if name != "localhost" => Some(name.to_owned()),
                _ => None,
            })
            .collect();
        Self {
            origins,
            any_origin,
            private,
            local_origins,
            local_names,
            check_addresses,
        }
    }

    /// Whether an entry names `localhost`, so the resolver may hand out
    /// the loopback addresses for it.
    fn lists_localhost(&self) -> bool {
        self.private
            .iter()
            .any(|grant| grant.host == PrivateHost::Localhost)
    }

    /// Checks one URL a request is about to go to. `answered_by` is the
    /// URL whose redirect leads there, `None` for the request's own URL.
    fn check_hop(&self, url: &Url, answered_by: Option<&Url>) -> Result<(), Refusal> {
        let origin = url.origin().ascii_serialization();
        // Only an http or https URL with a host reaches a server through
        // this client; `"*"` stands for any such origin and nothing else,
        // so `data:`, `file:` or `ftp:` are refused under it too.
        let reaches_a_server = matches!(url.scheme(), "http" | "https") && url.host().is_some();
        let listed = self.any_origin || self.origins.contains(&origin);
        if !(reaches_a_server && listed) {
            return Err(Refusal::Origin(origin));
        }
        self.check_private(url, answered_by, origin)
    }

    /// A private destination is reached only when an entry names it for
    /// this scheme and port, and a redirect leads there only from the
    /// local side, so a server on the internet cannot steer a request
    /// into a local service. A `local-network` name counts as a private
    /// destination: the resolver lets it resolve privately on any port,
    /// so only its listed origins may reach it.
    fn check_private(
        &self,
        url: &Url,
        answered_by: Option<&Url>,
        origin: String,
    ) -> Result<(), Refusal> {
        if !self.check_addresses {
            return Ok(());
        }
        let granted = if let Some(host) = private_host(url) {
            url.port_or_known_default().is_some_and(|port| {
                self.private.contains(&PrivateGrant {
                    scheme: url.scheme().to_owned(),
                    host,
                    port,
                })
            })
        } else if url
            .host_str()
            .is_some_and(|name| self.local_names.iter().any(|local| local == name))
        {
            self.local_origins.contains(&origin)
        } else {
            return Ok(());
        };
        let from_local_side = answered_by.is_none_or(|previous| self.is_local_side(previous));
        if granted && from_local_side {
            Ok(())
        } else {
            Err(Refusal::PrivateHost { origin })
        }
    }

    /// Whether a hop at `url` was on the local side: a private literal,
    /// `localhost`, or a `local-network` origin. Any other name is a public
    /// destination, as it never resolves to a private address here.
    fn is_local_side(&self, url: &Url) -> bool {
        private_host(url).is_some()
            || self
                .local_origins
                .contains(&url.origin().ascii_serialization())
    }
}

// =========================================================
// HttpCap
// =========================================================

/// The body limit of a request: the guest's own, clamped to `cap`.
fn effective_max_body(guest: Option<u64>, cap: u64) -> u64 {
    guest.map_or(cap, |limit| limit.min(cap))
}

/// The timeout of an awaited request when the guest names none.
const AWAITED_DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

/// The longest an awaited request may run, whatever the guest asks for. A
/// request runs outside the guest's call and holds one of the gadget's
/// request permits and nothing else, and a turn-off cancels it, so an API
/// that takes minutes to answer may.
const MAX_AWAITED_TIMEOUT: Duration = Duration::from_secs(300);

/// The timeout of an awaited request: the guest's own, clamped to the
/// maximum, else the default.
fn awaited_timeout(guest_ms: Option<u32>, default: Duration) -> Duration {
    guest_ms.map_or(default, |ms| {
        Duration::from_millis(u64::from(ms)).min(MAX_AWAITED_TIMEOUT)
    })
}

pub struct HttpCap {
    settings: ClientSettings,
    client: Arc<Http>,
    /// The timeout of an awaited request without a guest value.
    awaited_default_timeout: Duration,
    /// The most bytes a response's body may hold, whatever the guest asks.
    max_body: u64,
    insecure_client: Arc<OnceLock<Arc<Http>>>,
    /// Builds the client for `insecure_tls` requests on first use. A
    /// field so that a test can make the build fail.
    insecure_builder: fn(&ClientSettings) -> anyhow::Result<Http>,
    /// A port the grant names that requests are sent to another port of,
    /// as `(granted, sent to)`.
    #[cfg(any(test, feature = "test-support"))]
    reroute: Option<(u16, u16)>,
}

/// What both clients of a cap are built from.
struct ClientSettings {
    grant: Arc<Grant>,
    /// How the resolver looks a name up; the system's resolver outside
    /// tests.
    lookup: Lookup,
}

/// The redirect check of a client: `grant` decides each hop.
fn hop_check(
    grant: &Arc<Grant>,
) -> impl Fn(&Url, Option<&Url>) -> Result<(), Cause> + Send + Sync + 'static {
    let grant = Arc::clone(grant);
    move |next, answered_by| grant.check_hop(next, answered_by).map_err(Cause::from)
}

/// A client that follows a redirect only to a URL the grant permits and
/// connects a name only to the public addresses it resolves to.
fn build_client(settings: &ClientSettings, accept_invalid_certs: bool) -> anyhow::Result<Http> {
    let mut builder = Http::builder()
        .accept_invalid_certs(accept_invalid_certs)
        .redirect_check(Arc::new(hop_check(&settings.grant)));
    if settings.grant.check_addresses {
        builder = builder.guarded_resolver(GuardedResolver::new(
            settings.grant.lists_localhost(),
            settings.grant.local_names.clone(),
            Arc::clone(&settings.lookup),
        ));
    }
    builder.build()
}

/// The client for requests that accept invalid certificates.
fn build_insecure_client(settings: &ClientSettings) -> anyhow::Result<Http> {
    build_client(settings, true)
}

impl HttpCap {
    pub fn new(origins: Vec<String>) -> Self {
        Self::from_settings(ClientSettings {
            grant: Arc::new(Grant::new(origins, Vec::new(), true)),
            lookup: system_lookup(),
        })
    }

    /// The cap for a gadget's `[permissions.http]`.
    pub fn from_permissions(permissions: &HttpPermissionsDef) -> Self {
        Self::from_settings(ClientSettings {
            grant: Arc::new(Grant::new(
                permissions.origins.clone(),
                // An absent `local-network` grants no private address.
                permissions.local_network.clone().unwrap_or_default(),
                true,
            )),
            lookup: system_lookup(),
        })
    }

    fn from_settings(settings: ClientSettings) -> Self {
        let client =
            build_client(&settings, false).expect("the gadget HTTP client configuration is valid");
        Self {
            settings,
            client: Arc::new(client),
            awaited_default_timeout: AWAITED_DEFAULT_TIMEOUT,
            max_body: MAX_HTTP_BODY_BYTES,
            insecure_client: Arc::new(OnceLock::new()),
            insecure_builder: build_insecure_client,
            #[cfg(any(test, feature = "test-support"))]
            reroute: None,
        }
    }

    /// A cap that looks names up with `lookup`, so a test can make a name
    /// resolve to any address.
    #[cfg(test)]
    fn with_lookup(origins: Vec<String>, lookup: Lookup) -> Self {
        Self::from_settings(ClientSettings {
            grant: Arc::new(Grant::new(origins, Vec::new(), true)),
            lookup,
        })
    }

    /// A cap with `local_network` entries that looks names up with
    /// `lookup`.
    #[cfg(test)]
    fn with_local_network(
        origins: Vec<String>,
        local_network: Vec<String>,
        lookup: Lookup,
    ) -> Self {
        Self::from_settings(ClientSettings {
            grant: Arc::new(Grant::new(origins, local_network, true)),
            lookup,
        })
    }

    /// A cap that does not check private destinations, for tests that
    /// serve on loopback under `"*"` and are about something else. The
    /// scheme, origin and redirect checks stay.
    #[cfg(any(test, feature = "test-support"))]
    pub fn open_to_private_addresses(origins: Vec<String>) -> Self {
        Self::from_settings(ClientSettings {
            grant: Arc::new(Grant::new(origins, Vec::new(), false)),
            lookup: system_lookup(),
        })
    }

    /// A cap whose requests to `granted_port` go to `sent_to` instead, after
    /// the grant checked the URL the gadget named. A test stands a server
    /// on a free port in for a service that listens on a fixed one the
    /// machine may already use.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn with_port_rerouted(mut self, granted_port: u16, sent_to: u16) -> Self {
        self.reroute = Some((granted_port, sent_to));
        self
    }

    #[cfg(any(test, feature = "test-support"))]
    fn rerouted(&self, mut url: Url) -> Url {
        if let Some((granted, sent_to)) = self.reroute
            && url.port_or_known_default() == Some(granted)
        {
            url.set_port(Some(sent_to))
                .expect("a URL with a host takes a port");
        }
        url
    }

    #[cfg(not(any(test, feature = "test-support")))]
    fn rerouted(&self, url: Url) -> Url {
        url
    }

    /// The client for `insecure_tls` requests, built on the first one.
    /// A failed build is not cached, so the next request tries again.
    fn insecure_client(&self) -> Result<Arc<Http>, HttpCapError> {
        if let Some(client) = self.insecure_client.get() {
            return Ok(Arc::clone(client));
        }
        let built = (self.insecure_builder)(&self.settings)
            .map_err(|error| HttpCapError::Other(error.into()))?;
        Ok(Arc::clone(
            self.insecure_client.get_or_init(|| Arc::new(built)),
        ))
    }

    /// Replaces the timeout of an awaited request without a guest value,
    /// so a test does not wait the real 10 s.
    #[cfg(test)]
    fn with_default_timeout(mut self, timeout: Duration) -> Self {
        self.awaited_default_timeout = timeout;
        self
    }

    /// Replaces the cap of a response's body, so a test does not transfer
    /// the real 16 MiB.
    #[cfg(test)]
    fn with_max_body(mut self, bytes: u64) -> Self {
        self.max_body = bytes;
        self
    }

    /// Starts an awaited request. Every refusal that needs no network
    /// (origin, URL, method, client) is a start error, so a gadget learns
    /// of it before a request id exists. The returned future owns the
    /// request: dropping it cancels the transfer and closes the connection.
    pub fn start(
        &self,
        request: HttpRequest,
    ) -> Result<
        impl Future<Output = Result<HttpResponse, HttpCapError>> + Send + 'static,
        HttpCapError,
    > {
        let default = self.awaited_default_timeout;
        let builder = self.prepare(request, |guest_ms| Some(awaited_timeout(guest_ms, default)))?;
        Ok(async move {
            let mut response = builder
                .send_async()
                .await
                .map_err(HttpCapError::from_request_error)?;
            let status = response.status();
            let headers = response.headers().to_vec();
            let body = response
                .bytes_async()
                .await
                .map_err(HttpCapError::from_request_error)?;
            Ok(HttpResponse {
                status,
                headers,
                body,
            })
        })
    }

    /// Checks the request against the grant and turns it into a
    /// builder. `timeout_of` maps the guest's `timeout_ms` to the
    /// timeout of this kind of request; `None` keeps the client's own.
    fn prepare(
        &self,
        request: HttpRequest,
        timeout_of: impl FnOnce(Option<u32>) -> Option<Duration>,
    ) -> Result<crate::network::RequestBuilder, HttpCapError> {
        let url = Url::parse(&request.url).map_err(HttpCapError::InvalidUrl)?;
        self.settings.grant.check_hop(&url, None)?;

        let method = to_reqwest_method(request.method)?;

        let client = if request.insecure_tls {
            self.insecure_client()?
        } else {
            Arc::clone(&self.client)
        };

        // The URL as checked is the URL sent, but for a port a test rerouted.
        let url = self.rerouted(url);
        let mut builder = client.request(method, url.as_str());
        for (k, v) in &request.headers {
            builder = builder.header(k, v);
        }
        if let Some(body) = request.body {
            builder = builder.body(body);
        }
        if let Some(timeout) = timeout_of(request.timeout_ms) {
            builder = builder.timeout(timeout);
        }
        builder = builder.max_size(effective_max_body(request.max_body_bytes, self.max_body));
        Ok(builder)
    }
}

fn to_reqwest_method(method: HttpMethod) -> Result<reqwest::Method, HttpCapError> {
    match method {
        HttpMethod::Get => Ok(reqwest::Method::GET),
        HttpMethod::Post => Ok(reqwest::Method::POST),
        HttpMethod::Put => Ok(reqwest::Method::PUT),
        HttpMethod::Patch => Ok(reqwest::Method::PATCH),
        HttpMethod::Delete => Ok(reqwest::Method::DELETE),
        HttpMethod::Head => Ok(reqwest::Method::HEAD),
        HttpMethod::Other(s) => {
            reqwest::Method::from_bytes(s.as_bytes()).map_err(|e| HttpCapError::InvalidMethod {
                method: s,
                source: Box::new(e),
            })
        }
    }
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
