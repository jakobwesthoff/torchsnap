---
title: "Collapse the install review's three-level permission severity to the broad flag the UI reads"
kind: refactor
component: gadget-host
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, simplification]
---
# Collapse the install review's three-level permission severity to the broad flag the UI reads

Every permission item of the install review carries a `Severity` of `Info`, `Notice` or `Warning`, chosen by a 20-line match. The only reader outside tests asks one question, whether it is `Warning`, and turns the answer into `PermissionGroup::broad`. `Info` and `Notice` are told apart and never shown differently. The three levels came from the React review, which highlighted each item.

## Finding

- `crates/torchsnap-install/src/review.rs`: `enum Severity` (158), the field `PermissionItem::severity` (174), `pub fn severity` (321-346).
- The one reader: `crates/torchsnap-install/src/permission_groups.rs:196`, `broad: item.severity == Severity::Warning`.
- No reader in `crates/torchsnap-app/src/` (the review window draws `PermissionGroup`s from `group_permissions`, `crates/torchsnap-app/src/windows/settings/install/review.rs`).

## Why it is worth less than it costs

The saving is small. What goes is a three-level type whose middle and bottom are indistinguishable for the user, a match that has to sort every new permission into one of three bins, and tests that pin the bin.

## Proposal

Replace `Severity` with `fn is_broad(permission: &Permission) -> bool` (the `Warning` arms of today's match) and drop `PermissionItem::severity`; `permission_groups` calls `is_broad`.

Alternative: keep the three levels if the review should show `Notice` items (inline view, clipboard, filesystem read) differently from `Info` ones (own database, app icons). Then the UI should use them, and the todo becomes a small UX task.

## Effort and risk

Small. Check `review_tests.rs` and `permission_groups` tests, the review screenshots (no pixel change expected, since nothing reads the levels).

## To assess

- Should `Notice` grants (inline view, clipboard, reading files, opening links) look different in the review from purely local ones? If yes, keep the levels and use them; if no, collapse.

## Assessment (2026-11-30)

- Verdict: do (collapse to `is_broad`). Effort: small.
- Holds. Drawing Notice grants differently would be a new UX todo, not a reason to keep unread levels.
