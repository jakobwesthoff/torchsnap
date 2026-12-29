---
title: "Judge an update across an API bump against the installed manifest's permissions and migrations"
kind: bug
component: gadget-host
origin: review
tags: [capabilities, gpui-rewrite]
---
# Judge an update across an API bump against the installed manifest's permissions and migrations

When the installed version of a gadget was made for another gadget API than the host's, the install decision and the replace review see only its manifest header. The review then lists every permission of the new version as added and none as removed, and the guard against fewer storage migrations does not fire. Found by the U7 re-planner on 2026-11-23 while checking the update path of a stored 0.10 manifest; it is behaviour of the code before U7, but U7's lockstep bump to 0.11.0 made every installed gadget hit it at once, and every later bump does so again (0.17.0 shipped the gadget API 0.14.0, `main` is at 0.18.0).

## Problem

Read in the code at `883bf3ef`, not reproduced in the app:

- `gadgets/gadget-manifest/src/lib.rs`: `Manifest::parse` returns a header-only manifest (no `storage`, no `permissions`) when `check_gadget_api()` fails, that is for a manifest of another API.
- `decide_install` and `sql_migration_count` in `crates/torchsnap-install/src/decision.rs`: `previous` is the installed manifest as registered or pending. `sql_migration_count(previous)` is 0 for a header-only manifest, so the check "incoming declares fewer storage migrations than the installed one" (ADR 0018) never refuses. A newer version with fewer migrations than the installed database then installs, and the gadget fails to open its database after the restart.
- The replace review (`review.rs`, `permission_items` with `previous`) compares against no permissions: all incoming permissions show as Added, none as Removed. This asks for more consent than needed, so it is not a consent gap, but the summary misleads.

## Suggested fix

Read the installed manifest's `storage` (migration count) and `permissions` even when its API differs, for example a lenient parse used only by the install decision and the review, or keep the counts and permissions from the last successful parse in the registration. Tests: an installed 0.10 manifest with N migrations and a 0.11 update with fewer is refused; the replace review across the bump lists unchanged permissions as Unchanged.

## Relations

- Relates to: [Make both gadget packages 1.0.0 with the additive-only promise](01M7V7V4PMH270VXMTR8972F2S-make-both-gadget-packages-1-0-0-with-the-additive-only-promise.md)
