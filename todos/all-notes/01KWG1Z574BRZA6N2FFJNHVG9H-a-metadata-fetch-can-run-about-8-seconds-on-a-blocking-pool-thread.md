---
title: "A metadata fetch can run about 8 seconds on a blocking-pool thread"
kind: bug
component: backend
impact: low
tags: [performance]
---
# A metadata fetch can run about 8 seconds on a blocking-pool thread

A fetch that `website-metadata.start-fetch` starts for an unresponsive host can run about 8 seconds on a blocking-pool thread, since the service stacks sequential timeouts. A gadget's call is not held up by it any more, but the request keeps a running slot and a thread.

## Problem

Read in the code; not confirmed at runtime.

The service's HTTP client has a 2 s default timeout (`crates/torchsnap-gadget-services/src/network/website_metadata/service.rs`). A cold `LookupMode::Blocking` lookup for an unresponsive but routable host can serially spend: the page fetch (2 s), then, when the page yields nothing, `try_fallback_favicon` tries `/favicon.svg`, `/favicon.png` and `/favicon.ico` at 2 s each. That is a worst case of around 8 s. `WebsiteMetadataCap::fetch_async` in `crates/torchsnap-gadget-services/src/caps/website_metadata.rs` runs it with `spawn_blocking`, and a cancelled request keeps the thread, its permit and its slot until the fetch ends.

## Impact

A gadget that starts many lookups for slow hosts holds request slots and blocking-pool threads for up to 8 s each.

## Suggested fix

Give the fallback probes a shared deadline, or reuse one request budget across the whole `fetch_and_cache_inner`, and document the bound on `LookupMode::Blocking`.
