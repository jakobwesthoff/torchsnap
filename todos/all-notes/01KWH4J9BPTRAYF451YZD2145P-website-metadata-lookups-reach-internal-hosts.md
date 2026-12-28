---
title: "Website-metadata lookups reach internal hosts"
kind: bug
component: backend
tags: [security]
---
# Website-metadata lookups reach internal hosts

Installed gadgets with the `website-metadata` permission choose the domain that the host fetches. The host follows redirects and fetches favicon URLs taken from page HTML with no IP filtering, which makes the service a gadget-driven SSRF. It can probe internal HTTPS hosts, read their titles and descriptions, and blindly request internal http and https URLs. The HTTP capability already has the guard this path needs (`network::destination`).

## Invocation surface: gadget-driven (decisive for severity)
The website-metadata service is exposed to untrusted WASM gadgets as a
host capability. It is **not** limited to user-typed URLs or a single
built-in gadget:
- WIT: the `website-metadata` interface (`gadgets/gadget-sdk/wit/deps/host/host.wit`)
  exports `lookup: func(domain: string)` (cache only: a cold cache answers
  `pending` and fetches nothing), `start-fetch: func(domain: string)` (fetches,
  without waiting) and `take-fetch` (reads the outcome). It is gated by
  manifest `[permissions] website-metadata = true`. Before the rewrite the interface
  had one `lookup(domain, mode)`; `start-fetch` is the gadget-driven fetch now.
- The host shim `GadgetState::start_fetch`
  (`crates/torchsnap-gadget-runtime/src/runtime/host/website_metadata.rs`) reads
  `self.caps.website_metadata` (present if and only if granted) and starts
  `WebsiteMetadataCap::fetch_async`
  (`crates/torchsnap-gadget-services/src/caps/website_metadata.rs`), which calls
  `WebsiteMetadataService::lookup(domain, LookupMode::Blocking)`
  (`crates/torchsnap-gadget-services/src/network/website_metadata/mod.rs`) on a blocking-pool thread,
  then `fetch_and_cache_inner` and the fetch functions. The cache-only `lookup` fetches nothing.
- The only callers of the fetching `lookup` are the WIT shim and tests. The two
  host actions that touch the service (`website_metadata_stats` and
  `clear_website_metadata` in `crates/torchsnap-app/src/models/maintenance.rs`)
  never call it. The benign consumers are themselves gadgets (`open-url` and `bangs`, the two
  bundled gadgets with `website-metadata = true` in their manifests).

So any installed gadget granted `website-metadata` invokes `lookup`
with a `domain` **of its choosing**, and `website-metadata.start-fetch` fetches it
on demand. The one constraint is `validate_domain`
(`crates/torchsnap-gadget-services/src/network/website_metadata/mod.rs`), which rejects `://`, `/`, `:`, whitespace, and
leading or trailing dots. That rules out full URLs, ports, and IPv6 literals. But a
**bare IPv4 literal or internal hostname passes** (`169.254.169.254`,
`192.168.1.1`, `127.0.0.1`, `localhost`, `metadata.google.internal`).
The production `url_for_path` (`mod.rs`, around line 308) builds `https://{domain}/`.

## SSRF reach
The service's `Http` client (`WebsiteMetadataService::new`, `mod.rs` around line 273; checked again 2026-12-05) is built via
`Http::builder()` with no `dns_resolver`, no redirect policy, and no
scheme restriction. It is the same wrapper type as the HTTP capability, with
no IP filtering on either.

- **(a) Page fetch: the gadget picks the host, giving a reachability oracle and a partial read.**
  `fetch_page_metadata` (`crates/torchsnap-gadget-services/src/network/website_metadata/fetch.rs`) GETs
  `https://{domain}/`. Two signals flow back to the gadget via
  `LookupResult`. A **reachability oracle** (`Unreachable`, `ReachableNoData`, or `Hit`,
  from `fetch_and_cache_inner` in `mod.rs`) lets a gadget port-scan or host-scan internal **HTTPS**
  services by iterating bare hosts, with no victim and no attacker page. There is also a **partial read**: an internal
  HTML endpoint's `<title>`, `<meta description>`, and OG tags are
  extracted (`extract_metadata` in `crates/torchsnap-gadget-services/src/network/website_metadata/metadata.rs`) and returned to the gadget in
  `CacheEntry.title` and `CacheEntry.description` (`crates/torchsnap-gadget-runtime/src/runtime/host/website_metadata.rs`). That is a narrow internal-content read.
- **(b) Redirect amplification: an https-forced page fetch becomes arbitrary http SSRF.**
  No redirect policy is set, so reqwest's default applies
  (`Policy::limited(10)`, which follows `https` to `http` downgrades, since
  `https_only` defaults to false; reqwest 0.13.5). A gadget passes `domain =
  attacker.example`. The attacker's `https://attacker.example/` returns
  `302 Location: http://169.254.169.254/latest/meta-data/...` (or
  `http://127.0.0.1:<port>/...`, or `http://10.x.y.z/...`), and the host
  follows it. `https://{domain}/` constrains only hop 0. Redirects
  reach arbitrary internal **http** targets and their reachability and
  HTML-metadata surfaces, per (a).
- **(c) Favicon fetch: a page-controlled URL and a blind GET.**
  `fetch_favicon_image` (`fetch.rs`, around line 167) GETs `favicon_url`, which
  is resolved from `<link rel="icon" href="...">` via `base_url.join`
  (`metadata.rs`, around line 304). An absolute `http://169.254.169.254/...` href is
  preserved. Since the gadget controls the page (its own domain, or via
  the redirect in (b)), it controls the favicon URL. That means any http or https
  host, port, or path, since reqwest rejects non-http(s) schemes. The only mitigations are a
  2 s timeout and a 256 KB cap. This path is **blind to the gadget**. The
  response is stored to disk (`FaviconStore`) and returned as a
  `favicon` reference (`EntryIcon::Favicon` in the host), not as bytes, so the guest never
  reads the favicon body. At most it learns "image-shaped" (a favicon
  versus the `globe-alt` HeroIcon). This is a blind internal GET, with side effects and port
  probing, and not a read primitive.
- **(d) `data:` inline.** `decode_data_uri` (`metadata.rs`, around line 99)
  accepts only `image/*`, decodes inline with no network access, and stores the
  bytes. A gadget can store arbitrary attacker bytes labelled as an
  image, including SVG. Torchsnap rasterises an SVG itself after
  `parse_untrusted_svg` (`crates/torchsnap-ui/src/image.rs`) accepted it, so
  embedded SVG script does not execute. The trust-chain risk here is low, and this is confirmed.

**Net:** gadget-driven SSRF with (i) a direct internal-HTTPS
reachability oracle from the `domain` argument, (ii) redirect-based
reach to arbitrary internal http endpoints, (iii) a narrow read of
internal HTML `<title>`, description, and OG metadata, and (iv) a blind favicon GET to
any internal http or https URL. It is a notch below the HTTP capability's
high, because the gadget cannot set method, headers, or body, and it cannot read arbitrary
response bodies (only extracted metadata fields and a reachable or
image-shaped bit; the favicon path is fully blind). It shares
the HTTP capability's exact root cause, and it is reached through a distinct,
install-consented capability. Severity: **medium (upper)**.

## Suggested fix

1. **Install the guard the HTTP capability already uses** in the
   service's `Http`: `HttpBuilder::guarded_resolver` with a
   `GuardedResolver` (`crates/torchsnap-gadget-services/src/network/destination.rs`,
   `localhost` not granted). It resolves the host and hands the connector
   only the public addresses (the range table is `is_private` there:
   loopback, private, link-local including `169.254.169.254`, CGNAT,
   unique local, site-local, unspecified, and the IPv4-mapped and NAT64
   forms), and it turns proxies off. reqwest connects to exactly what the
   resolver returns, so the checked address is the connected address,
   for every hop that has a name.
   An IP literal never reaches the resolver (hyper-util connects to it
   directly), and `validate_domain` lets a bare IPv4 literal through. So
   the service must also refuse a private literal itself: for the
   `domain` argument, for the favicon URL, and for every redirect hop,
   through `HttpBuilder::redirect_check` with a check that calls
   `is_private` on a literal host (as `Grant::check_hop` in
   `crates/torchsnap-gadget-services/src/caps/http.rs` does).
2. **Default-deny private ranges for website-metadata, with no escape
   hatch.** The service fetches metadata for public registrable domains
   for search results, so there is no legitimate reason for it to reach
   internal or private IPs. It is also gadget-invokable, so the SSRF risk
   dominates any local-dev-preview nicety.
3. **Restrict fetch schemes to http and https explicitly** on both
   `fetch_page_metadata` and `fetch_favicon_image`. reqwest already
   rejects other schemes, but an explicit check makes the contract
   clear and rejects early. `data:` stays handled inline before the
   network call, image-mime-gated as today.
4. **Local-dev preview tradeoff (state as a decision):** the page
   fetch is gadget-driven, not user-typed, so the "developer previewing
   `localhost`" case is weak justification. Default-deny private
   ranges. If a local-preview affordance is ever wanted, gate it behind
   an explicit, separate opt-in rather than leaving the range open.
