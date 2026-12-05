# 89. Gate the update trust override behind a feature absent from releases

Date: 2026-11-15

## Status

Proposed

## Context

The GPUI updater (ADR 0079) trusts only the release key compiled in from
`packaging/updater/pubkey.txt`, and only https feeds and archives.
Rehearsing an update end to end on a developer Mac needs a throwaway key
and a feed served over plain http on the same machine. The Tauri app
allowed an insecure feed through build-time configuration
(`dangerousInsecureTransportProtocol` passed with `just build --config`).

A release must not honour a key from the environment or an http feed.

## Decision

`torchsnap-core` has a Cargo feature `test-update-trust`, off by default
and never enabled by a release recipe. With the feature:

- the engine reads `TORCHSNAP_UPDATE_PUBKEY` (base64 of a minisign public
  key file) and trusts that key in place of the release key;
- feed and archive URLs may be `http://127.0.0.1`. Other http hosts stay
  refused.

Without the feature, the engine trusts only the embedded release key and
only https URLs, and the name `TORCHSNAP_UPDATE_PUBKEY` is not compiled
into the binary. `release-build` asserts that the string is absent from
the release binary.

`TORCHSNAP_UPDATE_FEED` replaces the feed URL in every build, as in ADR
0053, and accepts only https, or `http://127.0.0.1` with the feature.

## Consequences

- A build with the feature trusts any key named in its environment.
