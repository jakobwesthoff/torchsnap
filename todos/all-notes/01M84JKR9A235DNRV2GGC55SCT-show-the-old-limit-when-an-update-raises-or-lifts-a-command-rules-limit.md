---
title: "Show the old limit when an update raises or lifts a command rule's limit"
kind: improvement
component: gadget-host
origin: review
tags: [capabilities, gpui-rewrite, ux]
---
# Show the old limit when an update raises or lifts a command rule's limit

When a newer version of an installed gadget raises or removes a limit of a command rule (`timeout-ms-max`, `max-output-bytes`, `max-stdin-bytes`), the install review correctly marks the rule New and asks for consent, but it does not say what changed. Decided on 2026-11-23: merge the limits of ADR 48 without this and show the old value later.

## Problem

Read in the code at `b00efa7d`, not reproduced in the app:

- `crates/torchsnap-install/src/review.rs`: a command rule with the same `binary`, `argv`, `cwd` and `env` and a raised limit is Added with no Removed item (`covers`, `same_grant`, `CommandLimits::within`). That is the consent rule ADR 48 records and it stays.
- `crates/torchsnap-install/src/permission_groups.rs`: the limits line (around lines 245-253, `limited to ...`) shows only limits below the host cap ("limited to 1 minute, 1 MiB of output per stream and 4 KiB of input"), and `change_summary` (around line 397) says "Adds git".

Example: installed `git` has `timeout-ms-max = 1000`; the new version sets no limit. The review shows one entry, "git without arguments", tagged New, with no limits line, since the new limits equal the host caps, and nothing Removed. The user consents without seeing that the 1-second limit is gone. A raise from 1 s to 2 s shows "limited to 2 seconds" but never the old value. The database grant has no such gap, since its entry text names its bound.

## Suggested fix

Either of:

- When `permission_items` marks a command rule Added and a previous rule with the same identity exists, attach the previous limits to the item (for example `was: Option<CommandLimits>`). The entry gets a line such as "was limited to 1 second", and `change_summary` names the limit.
- List the old rule as Removed when it is replaced only through its limits. This needs `same_grant` to keep its meaning for everything but this display.

Assessment (2026-11-23): the first ("was limited to ..." on updates only, only when a limit changed). Open: the wording; ask before building. Tests: a lifted limit, a raised limit, a lowered limit (Unchanged, no line), a mix; the visual reference of the replace review.

## Relations

- Relates to: ADR 48 (show the limits of a command rule in the install review). Its consequences say that the review of an update does not name the old value of a raised limit.
