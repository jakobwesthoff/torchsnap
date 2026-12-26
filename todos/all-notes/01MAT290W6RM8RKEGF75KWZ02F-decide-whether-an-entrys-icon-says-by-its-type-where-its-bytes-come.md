---
title: "Decide whether an entry's icon says by its type where its bytes come from instead of by the prefix of a string"
kind: refactor
component: gadget-host
status: needs-discussion
impact: low
horizon: someday
origin: review
tags: [cleanup, api-design, security]
---
# Decide whether an entry's icon says by its type where its bytes come from instead of by the prefix of a string

From the cleanup review of 2026-12-26, found by one reviewer. Read in the code at `24206be76` for search rows; the inline view and view trees were read only at their types. Not tried. On the way from a gadget to the launcher, one string variant of the icon carries four different things, and the app tells them apart again by prefix in three places.

## What is there now

`Icon::AssetIcon(String)` (`gadgets/ui-kit/src/icon.rs`) holds one of:

1. a path relative to the gadget, which is what a WASM gadget writes;
2. `torchsnap-favicon://localhost/<key>.<ext>`, issued by the host (`crates/torchsnap-gadget-services/src/network/website_metadata/favicon_url.rs`), sent to the guest and back;
3. `torchsnap-gadget://localhost/<id>/<path>`, which the runtime's response path (`crates/torchsnap-gadget-runtime/src/bindings.rs`, "Icon resolution on the response path") rewrites form 1 into. This is a WebView URL from the Tauri build; no handler for it exists any more;
4. an absolute path below the host's icon cache, which the built-in app launcher and system settings gadgets write.

The app's launcher adapter (`crates/torchsnap-app/src/adapters/launcher.rs`) reads the string three times:

- `icon_bytes_of`: favicon scheme, then `GADGET_ASSET_SCHEME` (and `gadget_asset_bytes` splits the rest at `localhost/` and the next `/` to get back the gadget id and path that the runtime had as two values), then "anything with `://` is refused", then "anything else is a file path and is read".
- `favicon_source`: favicon scheme again, to pick the image pool's share.
- `is_host_icon` with `is_below`: a lexical proof that an absolute path lies in the icon cache, which decides whether the bytes decode on core's pool or on the image pool. ADR 0039 records this: "`LauncherPort::is_host_icon` tells them by path, without file system access".

The checks are tested hard (`adapters/launcher_tests.rs`), and the rule "only the host writes an icon-cache path" holds because the runtime refuses absolute paths from a guest. It holds by string checks at two ends, though, not by who can build the value.

## To decide

Option 1, a resolved icon type for the host's entries. The wire type `Icon` stays as it is for gadgets. Next to `ScoredEntry`:

    pub enum EntryIcon {
        Hero(String), Emoji(String), App(String), Data(String),
        GadgetFile { gadget: GadgetId, path: String },
        Favicon { key: String, extension: String },
        HostCache(PathBuf),   // built only by the icon cache
    }

The runtime's response path, which classifies the string already, builds the variant instead of formatting a URL; the built-in gadgets build `HostCache` from what `IconCache` returns. The app matches on the variant. `GADGET_ASSET_SCHEME`, the `localhost/` parsing, `is_below` and the three prefix chains go. Price: medium to large. `ScoredEntry`, the entry store, the port's `SourcedEntry`, the row code, the inline view's icon map (`InlineView.icons`, a map from the wire icon to the drawn one) and the control snapshot (`crates/torchsnap-control/src/snapshot.rs` writes the icon as `<kind>:<value>`) name `Icon` today. Every security test around `is_below` and the favicon URL has to be carried over case by case. It adds a type and a conversion on a path where other cleanups remove copies. ADR 0039's sentence would change to: "An icon the host's icon cache made is its own variant of the entry icon, which only the icon cache builds; it decodes on core's pool, every other icon on the image pool." ADR 0014 (what a gadget may name as an icon) is not touched.

Option 2, only stop round-tripping the gadget file through a URL. Keep the string, but let the runtime hand the app the gadget id and the relative path without the `torchsnap-gadget://localhost/` form. This still needs a place for two values where one string is today, so it is option 1 for one variant: little gain.

Option 3, leave it, and fix the stale comment in `bindings.rs` that describes a URI scheme handler (in the todo about dead code and stale comments). The string form works, is bounded by tests, and nobody is asking for a fifth form.

Recommendation: option 3 now. Take option 1 only when the icon path is opened for another reason, for example a new icon source or a change to how views carry icons. The risk of carrying the security tests over outweighs what a reader gains today.

Effort: large.

## Revisit when

A fifth meaning of `AssetIcon` is about to be added, or a bug shows that one of the three prefix chains disagrees with another.
