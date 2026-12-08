---
title: "Show the reason of a failed update in the error banner"
kind: improvement
component: ui
origin: review
tags: [ux, error-handling, gpui-rewrite]
---
# Show the reason of a failed update in the error banner

When an update fails, the update window shows the reason ("connection
reset by peer") in a neutral grey box; only the title ("The download did
not work") says that something went wrong. Jakob decided on 2026-12-08
(asqr rounds 237 and 238, looking at the macOS reference
`update-failed`) that the reason goes into the error banner, with
"Copy details" kept.

## Where

- `crates/torchsnap-app/src/windows/update/body.rs`, `failed_view`: builds
  an `ErrorDetails` with the message, the detail and "Copy details".
- `crates/torchsnap-ui/src/controls/error_details.rs`: `ErrorDetails` draws
  the message in a neutral box and the copy button below it. Its other
  user is the story in `crates/torchsnap-ui/tests/visual/stories/base_controls.rs`.
- `crates/torchsnap-ui/src/layout/banner.rs`: `Banner` with
  `BannerKind`, the one-message bar that already draws errors in the
  error colours (reference `banner-error`).

## Decision

Draw the reason with the error look of the `Banner` (error kind), and
keep the "Copy details" button that copies the full detail. Whether
`ErrorDetails` takes the banner's error look itself, so every user of it
changes, or the update window uses a `Banner` instead, is decided when
implementing; the first keeps one way to show a failure with details.

## Done when

- The update window's failure shows its reason in the error look, in
  light and dark, with "Copy details" working.
- The references `update-failed-*` and the `error-details-*` story
  pictures are recorded again on Linux and the Mac.
