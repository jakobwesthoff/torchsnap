---
title: "Decide whether the top of the website metadata retention slider means keep forever"
kind: investigation
component: ui
status: needs-discussion
---
# Decide whether the top of the website metadata retention slider means keep forever

The website metadata retention slider on the Website Metadata settings page (`crates/torchsnap-app/src/windows/settings/pages/host_pages.rs`, key `website_metadata.cache_ttl_days`) runs from 1 to 90 days and shows its maximum as "90 days", like every other value. Nothing marks the top as "keep forever". An earlier React version of the page hinted that the maximum was meant to read as unlimited retention, but only the user can confirm that. The question has no runtime effect today.

## Context

The slider lives in `crates/torchsnap-app/src/windows/settings/pages/host_pages.rs` and writes `website_metadata.cache_ttl_days`. Its range is 1 to 90 days (`max: 90.0`, with a test that the slider cannot pass the bounds), and the maximum is shown as "90 days" with no keep-forever value. The deleted React page once suggested, through a branch that never fired, that the maximum was meant to display a distinct label ("forever" or "unlimited"), that is, max means never expire. The GPUI page carries over the bounds but not that meaning.

## Impact

None at runtime today. The open question is behavioral: should the
top of the retention slider mean "keep forever"? The backend
retention sweep interprets `website_metadata.cache_ttl_days` literally (see the
retention todo under Relations for the related retention behavior),
so if "unlimited" was the intent, both the label and the backend
semantics are missing.

## Options

Either leave the slider as it is, or implement the presumed intent: a distinct label at the maximum ("Forever", through the slider's `ValueFormat`) plus a backend interpretation that skips expiry at the sentinel value.

## Open questions

- Which was meant: a "keep forever" label at the slider maximum, or nothing? Only the user can decide.

## Relations

- Relates to: [Retention cleanup can delete favicons that are still referenced](01KWG1Z574BRZA6N2FFJNHVG9F-retention-cleanup-can-delete-favicons-that-are-still-referenced.md), the related retention behavior in the backend sweep.
