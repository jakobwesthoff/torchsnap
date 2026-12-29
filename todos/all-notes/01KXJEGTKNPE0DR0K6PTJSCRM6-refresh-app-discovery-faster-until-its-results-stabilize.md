---
title: "Refresh app discovery faster until its results stabilize"
kind: improvement
component: gadgets
status: needs-discussion
origin: incident
---

# Refresh app discovery faster until its results stabilize

The app launcher polls macOS app discovery every five minutes, so a
partial result after login stays visible until the next poll. This todo
proposes a stopgap that polls faster while consecutive results still
differ. It is not decided yet. Implement it only if the NSMetadataQuery
rewrite will sit for a while, because that rewrite deletes all of this
machinery.

Scope: a small, contained change to the App Launcher gadget. It is a
stopgap: the NSMetadataQuery live query deletes the machinery added here,
because its `NSMetadataQueryDidUpdateNotification` deltas provide fast
incremental updates without polling.

## Problem

macOS app discovery is a one-shot `mdfind` subprocess call
(`MacAppDiscovery`'s `AppDiscovery::applications` in
`crates/torchsnap-platform/src/macos/app_discovery.rs`, reaching the gadget
through the `launchables` interface; query
`kMDItemContentType == 'com.apple.application-bundle'`, plus a
`/Applications/`-path filter, an embedded-helper filter and `Info.plist`
parsing). The App Launcher gadget asks for the list at its start and then when
a search finds the last one 5 minutes old (`query` and `REFRESH_INTERVAL` in
`gadgets/app-torchsnap-launcher/src/lib.rs`).

Observed on 2026-07-15 (macOS 26.3.1): the machine booted at 09:46:57,
torchsnap auto-started at 09:47, and its startup discovery returned only
82 apps: exclusively system-volume apps (Safari, `/System/Applications`,
CoreServices). All 94 third-party apps in `/Applications` and
`~/Applications` were missing, because Spotlight was not yet serving
complete Data-volume results that soon after boot. The same process later
(10:06) got the full 176 apps, which rules out permissions and TCC. The
only variable was the time since boot. There is no public "index warm"
signal: `mdutil -s` reported "Indexing enabled." during the incident
window as well as after recovery.

Two properties of the current code amplified the partial result:

1. A partial list is indistinguishable from a complete one. It replaces the
   gadget's applications wholesale, so searches right after login could not
   find third-party apps. A list that fails keeps the old one.
2. The host removes the icon of every application a list does not hold
   (`list` in `crates/torchsnap-app/src/adapters/launchables.rs`), so the 94
   icons of the "vanished" apps were deleted and had to be drawn again when
   the full result arrived.

Recovery took the 5-minute staleness window plus a search to trigger it.
The refresh is asynchronous, so even the triggering search still showed
the bad list.

## Idea

While consecutive discovery results still differ, the index is considered
warming up. Ask on a short interval, merge results additively (never remove
entries) and keep the icons. Once two consecutive runs return the identical
result set, the state is considered stable. Then fall back to the 5-minute
cadence and replace the list wholesale.

## Implementation plan (proposed)

In the gadget, `gadgets/app-torchsnap-launcher/src/lib.rs`:

- Keep the set of ids of the previous list and how often in a row it came.
  **Compare the set, not the count:** a count can plateau mid-warm-up or stay
  equal while the contents shift.
- Until it came twice, `list` sets `next_list` to a short warm-up interval
  (15 s proposed), and `Msg::Listed` merges by id without removing.
- From then on the 5-minute interval applies and a list replaces the old one.
- A change after that starts the warm-up again. Install and uninstall settle
  within one or two short intervals.

The gadget cannot keep the icons by itself, as the host removes them when it
scans. The host needs one of two things: an option of the `launchables` list
that keeps unused icons, or its own comparison of consecutive scans before
`cleanup`. Which one is open.

Accepted trade-offs: without searches nothing is asked, as today. During
warm-up a moved application shows under both paths, and running the old entry
fails with a message.

## Test coverage (part of the implementation)

With the SDK's `launchables` fake and its clock, in the gadget's `tests.rs`:

- A partial list, then a full one, then the full one again: the rows never
  shrink during warm-up and equal the full set once stable.
- A search asks again after the warm-up interval, and after 5 minutes once
  stable.
- A list that fails during warm-up keeps the rows and leaves the count as it
  was.
- An application removed after stability stays until the next stable list.
- In the host: the icons of applications missing from a warm-up scan survive.

## Documentation updates (part of the implementation)

- The gadget's module comment and `README.md`.
- CHANGELOG entry.

## Open questions

- The warm-up interval (15 s proposed; 5 to 30 s is defensible).
- What "Rescan now" does during warm-up: replace the list, since the user
  asked for it, or merge?
- Compare ids only, or names too?

## Relations

- Relates to: [Replace mdfind polling with a live NSMetadataQuery for macOS app discovery](01KXJEARRC1FX4NBDDXZAGVQ0P-replace-mdfind-polling-with-a-live-nsmetadataquery-for-macos-app.md), the live query deletes the machinery this adds.
- Relates to: [Decide whether the discovered app list persists across restarts](01KXJDZ6QYCN1WDPAWM0RD0W75-decide-whether-the-discovered-app-list-persists-across-restarts.md), the same partial-result window seen from the cache side.
