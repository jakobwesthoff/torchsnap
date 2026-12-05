---
title: "Add a directory-scan fallback when Spotlight results are implausible"
kind: bug
component: platform
origin: incident
---

# Add a directory-scan fallback when Spotlight results are implausible

macOS app discovery relies exclusively on
`mdfind "kMDItemContentType == 'com.apple.application-bundle'"`
(`MacAppDiscovery::applications` and `discover_from` in
`crates/torchsnap-platform/src/macos/app_discovery.rs`, read 2026-11-20).
There is no filesystem fallback. If Spotlight's metadata store is missing
entries, `mdfind` still exits 0, and discovery returns a successful but
incomplete result.

## Incident (2026-07-15)

On the development machine, the exact query the app runs returned 290
bundles, of which only 65 survived the `/Applications/` path filter:
64 from `/System/Applications/` and a single one from `/Applications/`
(Safari.app). `/Applications` contained 61 apps at the time, including
Ghostty.app (installed 2026-03-15). `mdls /Applications/Ghostty.app`
returned no metadata at all, while `mdutil -s /` reported
"Indexing enabled." The Data-volume Spotlight store was missing
user-installed apps without any error surfacing. Every 5-minute background
refresh (`maybe_trigger_background_refresh` in
`crates/torchsnap-builtin-gadgets/src/app_launcher.rs`) re-ran the same
query, got the same incomplete answer, and replaced the cache, so the
launcher stayed broken indefinitely.

## Intent

Add a guard against silently incomplete Spotlight results:

- Plausibility check: compare the discovery result against a plain
  `read_dir` of `/Applications` (one directory listing, which is cheap).
  If bundles present on disk are absent from the `mdfind` result, merge
  them in via the existing `try_discover_app` Info.plist path (same file)
  and log a warning. The merge belongs before the path filters of
  `apps_from_bundle_paths` (`is_in_applications_dir`,
  `is_embedded_helper`), so scanned and indexed bundles are filtered
  alike.
- Alternatively, drop `mdfind` for the standard directories entirely.
  Scan `/Applications`, `~/Applications` and `/System/Applications`
  directly, and keep `mdfind` only for apps in non-standard locations.

The evaluation of replacing `mdfind` with a direct API already lists
directory scanning as one option. This incident is a correctness argument
for that switch, not just a performance one.

## Update (2026-11-06)

A wholly empty result no longer does harm: `discover_from` returns `Err` when no app is left after the filters, and the launcher keeps its list and icons (0.16.0). Partial results that are not empty still replace the list, as in the incident above, so the fallback is still needed.

## Test idea

`discover_from` takes the query as a closure, so a unit test can answer
it with a partial list while a temporary directory stands in for
`/Applications`; the scan root then has to be a parameter as well.

## Relations

- Relates to: [Replace mdfind polling with a live NSMetadataQuery for macOS app discovery](01KXJEARRC1FX4NBDDXZAGVQ0P-replace-mdfind-polling-with-a-live-nsmetadataquery-for-macos-app.md), whose alternatives include directory scanning, and this incident adds a correctness argument for it.
