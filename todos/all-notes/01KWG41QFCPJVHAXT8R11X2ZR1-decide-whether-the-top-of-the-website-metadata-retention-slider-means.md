---
title: "Decide whether the top of the website metadata retention slider means keep forever"
kind: investigation
component: ui
status: needs-discussion
---
# Decide whether the top of the website metadata retention slider means keep forever

The website metadata retention slider on the Website Metadata settings page (`crates/torchsnap-app/src/windows/settings/pages/host_pages.rs`, key `websiteMetadata.cacheTtlDays`) runs from 1 to 90 days and shows its maximum as "90 days", like every other value. The React page it replaced carried a dead `formatRetentionDays` branch for 90, which suggested that the maximum was meant to read as unlimited retention. Only the user can confirm that. The question has no runtime effect today.

## Context

The React page (`src/settings/sections/WebsiteMetadataSection.tsx`, now deleted) special-cased `days === 90` and returned the same `"90d"` string as the general case, so the branch was dead. It strongly suggested that the slider maximum (`max={90}`) was at some point intended to display a distinct label ("∞" / "forever" / "unlimited"), that is, max means never expire. The GPUI page carries over the slider bounds (`max: 90.0`, with a test that the slider cannot pass them) but no keep-forever meaning.

## Impact

None at runtime today. The open question is behavioral: should the
top of the retention slider mean "keep forever"? The backend
retention sweep interprets `cacheTtlDays` literally (see the
retention todo under Relations for the related retention behavior),
so if "unlimited" was the intent, both the label and the backend
semantics are missing.

## Options

Either leave the slider as it is, or implement the presumed intent: a distinct label at the maximum ("Forever", through the slider's `ValueFormat`) plus a backend interpretation that skips expiry at the sentinel value.

## Open questions

- Which was meant: a "keep forever" label at the slider maximum, or nothing? Only the user can decide.

## Relations

- Relates to: [Retention cleanup can delete favicons that are still referenced](01KWG1Z574BRZA6N2FFJNHVG9F-retention-cleanup-can-delete-favicons-that-are-still-referenced.md), the related retention behavior in the backend sweep.
