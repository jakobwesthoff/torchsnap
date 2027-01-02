---
title: "Read only the feed form our release tool writes, not every form the Tauri updater accepted"
kind: refactor
component: backend
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, simplification, security]
---
# Read only the feed form our release tool writes, not every form the Tauri updater accepted

The update feed parser of `torchsnap-updates` was ported from `tauri-plugin-updater` and accepts every spelling that plugin accepted. Torchsnap's feed is written by one tool of this repository, `tools/release-feed`, in one form. The other forms are dead input: nothing produces them, and a feed that used them would be a mistake worth an error.

## What the ADR leaves open

ADR 60 (Check an update in a fixed order before anything installed is touched) lists the checks of the client. Its second check asks that the feed is readable and names a newer version, and its sixth that the signed version is the one in the feed. It does not say which spellings of a feed are readable. That decision stands in the code: `feed.rs` follows the plugin and takes a leading `v` and both forms, `platforms` and the top-level `url` and `signature`. `verify.rs` compares the versions as the plugin does.

- What it wanted: the new client should accept every feed an installed 0.16 accepts, while the client was ported.
- What it costs today: see "Why it is worth less than it costs".
- What would be lost: a change of the feed's form would need a new client first.
- No ADR has to change, as ADR 60 leaves the spellings open. The rule goes into the module docs of `feed.rs`: the client reads the one form that `tools/release-feed` writes, `version` as semver without a `v`, and `platforms` with `darwin-<arch>` and `linux-<arch>`. What the release tools write stays readable for the installed releases that update through the Tauri plugin.

## Finding

`crates/torchsnap-updates/src/feed.rs` (module doc lines 7-23, code lines 84-262):

- `RawFeed.version` has `#[serde(alias = "name")]` (line 112), and a leading `v` is trimmed (line 146).
- `Targets` (lines 84-87, `Dynamic` at 86) has two variants. `Static` is `platforms.<key>`. `Dynamic` is the "dynamic server" form of the plugin with top-level `url` and `signature` (from line 176), which "serves every platform".
- `Feed::decide` tries `darwin-<arch>-app` and then `darwin-<arch>` on a Mac. On Linux it tries `linux-<arch>` only (`UpdateTarget::feed_keys`, `target.rs`).

`tools/release-feed` writes `version` as plain semver and `platforms` with the key `darwin-aarch64` (`PLATFORM`) and a `linux-<arch>` entry for each staged Linux build (`x86_64` and `aarch64`, ADR 160), each with `url` and `signature`. `crates/torchsnap-updates/src/verify.rs:90-99` has the same kind of tolerance: the signed version and the announced one are compared as semver with a `v` trimmed, and "anything that is not semver on both sides is compared literally, as the plugin does", although `feed::parse` has already refused a version that is not semver.

The module docs give the reason for the port: installed 0.16.x apps read the same feed with the plugin. That binds what `tools/release-feed` must write so the old apps can update. It does not bind what the new app must accept.

## Why it is worth less than it costs

Cases served: a feed with `name` instead of `version`, a `v1.2.3` version, a feed without `platforms`, a key with `-app`. None can occur unless someone changes `tools/release-feed`, and that change would be made together with the parser. Cost: one enum, one alias, a two-key lookup, a second comparison branch, and their tests (`feed_tests.rs` pins each form: `trims_a_leading_v_from_the_version`, `dynamic_form_needs_url_and_signature`, `dynamic_form_serves_every_platform`, the `-app` precedence tests). More important than the lines: the parser is part of the update trust path, and every accepted spelling there is one more thing to reason about.

## Proposal

Accept exactly what `tools/release-feed` writes: `version` (semver, no `v`), `notes`, `pub_date`, `min_macos`, `releases`, the checksums, and `platforms` with `darwin-<arch>` or `linux-<arch>`, each with `url` and `signature`. A feed without `platforms` or, on a Mac, without this Mac's key is a `FeedError` as today; without a Linux key it still means that no Linux release exists yet (`Feed::decide`). In `verify.rs`, compare the signed version with the parsed feed version as semver only; a trusted comment whose version is not semver is `SignedVersionMismatch`.

What would be lost: the freedom to switch the feed to another form the plugin knows without touching the parser. The feed must keep serving 0.16.x apps in the static form anyway.

## Effort and risk

Small. `feed.rs`, `verify.rs`, their tests, the README of the crate. Check the real fixture `tests/fixtures/updater/release-0.16.0.json` and the rehearsal feed of `tools/serve-feed` and `tools/update-rehearsal` still parse. The `--verify-update` mode uses the same code.

## To assess

- The 0.16.0 fixture and `tools/update-rehearsal` use `darwin-aarch64` and a plain version (read 2026-11-29), and `linux-x86_64` and `linux-aarch64` are the only other keys our feeds carry. Is there any other feed in use?

## Assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds. The 0.16.0 fixture and the rehearsal feed must still parse.
