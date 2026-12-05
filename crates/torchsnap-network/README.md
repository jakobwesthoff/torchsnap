# torchsnap-network

The host's network layer: an HTTP client that guards where a request may
go, and the website metadata service that gadgets share.

## How it works

`Http` hides `reqwest` behind a synchronous API. It bridges to the async
client through the process runtime of `torchsnap-base`, because
`reqwest::blocking` panics inside a tokio runtime, where the host calls it.
A response wraps a live stream: `read_chunk` hands out the body piece by
piece, so a caller can stop early, and `bytes`, `text` and `json` read it to
the end. The types in its API are owned primitives (`u16`, `String`,
`Vec<u8>`) so that they map onto the WIT records of the WASM host.

`destination` decides which addresses count as private (`is_private`) and
supplies a DNS resolver for `reqwest` (`GuardedResolver`) that hands the
connector only the public answers for a name. `reqwest` connects to exactly
the addresses its resolver returns, so the check holds for the address the
connection goes to, also when a name answers differently from one lookup to
the next. A literal IP in a URL never reaches a resolver, so callers check
literals with `is_private`.

`website_metadata::WebsiteMetadataService` fetches, caches and serves the
title, description and favicon of a website. `lookup(domain, mode)` has two
modes. `LookupMode::Blocking` waits for an answer, and `LookupMode::CacheOnly`
answers from the caches or returns `Pending` and fetches nothing. Page
metadata is cached in SQLite with a configurable TTL, favicons as files
(`FaviconStore`), and a domain that cannot be reached is remembered in
memory for 30 minutes.

The `test-support` feature adds the builders that point the service at a test
server (`with_url_builder`, `with_favicon_store`), make it panic on demand,
and a `Debug` for `LookupResult`. Only dev-dependencies enable it.

## Getting started

1. Build a client, as the HTTP capability of `torchsnap-core` does. The grant of a gadget limits its redirects and its
   addresses.

   ```rust
   let mut builder = Http::builder()
       .accept_invalid_certs(accept_invalid_certs)
       .redirect_check(Arc::new(hop_check(&settings.grant)));
   ```

2. Start the website metadata service once, with the settings notifier that
   carries the TTL.

   ```rust
   let metadata_service = Arc::new(
       WebsiteMetadataService::new(cache_dir.join("website-metadata"), &notifier, ttl_days)?,
   );
   metadata_service.start_retention();
   ```
