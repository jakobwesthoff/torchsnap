---
title: "Move focus and announce the page change on the last page of the welcome window"
kind: improvement
component: ui
origin: review
tags: [accessibility, gpui-rewrite]
---
# Move focus and announce the page change on the last page of the welcome window

The welcome window (`crates/torchsnap-app/src/windows/welcome/mod.rs`) moves focus to the forward button when it opens and after each page change, so Return advances. Escape does nothing on purpose: the welcome cannot be closed before it finished.

## Problem

- The last page has no forward button, so focus goes to the window root there and a keyboard user sees no focus ring.
- GPUI at the pinned commit (faf8f0b) has no live region and no `aria_live`. A new zero-size `Role::Status` node "Page n of 4: heading" per page is the closest announcement, and whether VoiceOver reads a zero-size node is unverified.

## Suggested fix

Put focus on the last page's finish button, or on its heading if there is none. Verify the page announcement with VoiceOver; if it is silent, focus the page heading instead, which is announced by focus.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
