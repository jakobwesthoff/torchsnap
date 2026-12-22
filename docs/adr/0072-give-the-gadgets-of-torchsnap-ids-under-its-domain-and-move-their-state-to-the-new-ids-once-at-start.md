# 72. Give the gadgets of Torchsnap ids under its domain and move their state to the new ids once at start

Date: 2026-12-17

## Status

Accepted

Amends [3. Keep settings in one store that announces every change, and migrate old keys while the file is read](0003-keep-settings-in-one-store-that-announces-every-change-and-migrate-old-keys-while-the-file-is-read.md)

## Context

The gadget docs ask every author for a reverse-domain id written with
hyphens, such as `app-torchsnap-calculator`. The gadgets of this
repository and the five gadgets built into the host had short ids such
as `calculator`, `app-launcher` or `clipboard-manager`.

The id is the key of everything the host keeps for a gadget: the
settings `enabled.<id>` and `gadgets.<id>.*`, the state tree
`gadget-home/<id>/`, the usage history in `frecency.sqlite3` and the
compiled code in `compile-cache/<id>/`. A gadget under a new id finds
none of what it kept under the old one.

## Decision

**New ids.** Every gadget of Torchsnap carries an id under its domain
`torchsnap.app`: the prefix `app-torchsnap-` before the old id, so
`calculator` becomes `app-torchsnap-calculator`. `app-launcher` becomes
`app-torchsnap-launcher`. This covers the bundled gadgets, the five
native ones and `hello-world`. Each gadget's directory under `gadgets/`
is named by its id. The template becomes `com-example-template`, and
ZeroTier becomes `app-torchsnap-zerotier`.

**One table.** `RENAMED_GADGETS` in `torchsnap_base::renamed_gadgets`
lists each old id with its new id, and `renamed_to` looks one up. It is
the one place that knows the old ids. The template and ZeroTier have no
row: what a profile keeps under `template` or `zerotier` stays there,
and a ZeroTier user installs the new build and sets it up again. Every
gadget gets its final id from the start, so nothing is added to the
table.

**One move at start.** `move_renamed_gadgets` in `torchsnap-install`
runs at every start, right after `process_uninstall_markers`, so an
uninstall of an old id that the last session began deletes that
gadget's state instead of moving it. For every row it:

1. gives the usage events of the old id to the new id, all rows in one
   transaction;
2. deletes the compiled code of the old id;
3. renames `gadget-home/<old>/` to `gadget-home/<new>/`;
4. moves the settings `enabled.<old>` and `gadgets.<old>.*` to the new
   id and saves the settings once, after all rows.

Every step skips what is already done, so a start that stopped half way
is finished by the next one. Where both ids hold state, the new id's
wins: its state tree stays and the old one is left in place, its
settings keep their values and the old keys are deleted, and the usage
events of both are merged. The icon cache, log lines and console
colours are left as they are.

**Settings keys are renamed outside `migrations/`.** This amends ADR 3,
where only the routines of `torchsnap_base::settings::migrations` know
an old key name. The routines of `migrations/` keep renaming under the
old ids when the file is read, and the move renames the result.

**The old ids stay refused.** The move takes whatever it finds under an
old id at every start, so a user gadget under a freed old id would hand
its state to Torchsnap's gadget. The loader and the install review
refuse a user gadget whose id is an old id of the table, and name the
new id in the refusal.

## Consequences

A downgrade after the move finds the settings, data and usage history
of the renamed gadgets under the new ids, which the older version does
not read.

A state tree left under an old id beside the new one stays on disk; no
start removes it.

The settings and data of ZeroTier stay under `zerotier`. The new build
may not take the old one's display name while the old one is installed,
so the user uninstalls the old one first.
