# 163. Give the gadgets of Torchsnap ids under its domain and move their state to the new ids at start

Date: 2026-12-17

## Status

Accepted

## Context

Every gadget, an extension of Torchsnap such as the calculator, has an id
(ADR 16). The documentation asks every author to begin it with a domain in
reverse order, written with hyphens, such as `app-torchsnap-calculator`.
Torchsnap's own gadgets did not follow that up to version 0.18.0-beta.2. The
calculator had the id `calculator`, for example.

The id is the key to everything that Torchsnap keeps for a gadget: its
settings, its data, its compiled code, and the history of what the user has
picked, by which results are ranked. A gadget under a new id finds none of
it. So with new ids alone, every user who updates would lose all this.

## Decision

**Every gadget of Torchsnap has an id under its domain `torchsnap.app`.**
In nearly all cases this is the old id with `app-torchsnap-` before it. The
folder of a gadget in `gadgets/` has the id as its name. The template, which
authors copy for a gadget of their own, is called `com-example-template`.

**At every start, Torchsnap moves what it finds under an old id to the new
one.** It moves the settings, the data and the history. The compiled code of
the old id is deleted, because it is built again when the gadget loads.

The move comes after the cleanup of uninstalled gadgets (ADR 37). If the
user has uninstalled a gadget under its old id, its data is deleted and not
moved.

Torchsnap can stop in the middle of the move. Every step therefore skips
what is done already, and the next start does the rest.

Both ids can have something at the same time. Then the new id wins: its data
and its settings stay as they are. Only the history of both is put together.

Torchsnap also renames single settings keys of older versions, as soon as it
reads the settings file (ADR 4). This comes before the move, so those
renames still use the old ids.

**The old ids stay reserved.** A gadget of another author could take a name
such as `calculator` now that it is free. The next start would then move its
data to Torchsnap's calculator. So Torchsnap refuses to install or load such
a gadget from the user, and the message names the new id.

**The list of old ids does not grow.** It is `RENAMED_GADGETS` in
`crates/torchsnap-base/src/renamed_gadgets.rs`, and no other place decides
which gadgets were renamed. Every new gadget gets its final id from the
start.

**ZeroTier is not moved.** This gadget does not ship with Torchsnap. Its
users build and install it by hand, and they do so again under the new id.

## Consequences

- Whoever goes back to an older version of Torchsnap does not find the
  settings, data and history of the renamed gadgets there, as the older
  version looks under the old ids.
- When both ids have data, the data under the old id stays on the disk, and
  nothing removes it.
- A ZeroTier user has to uninstall the old gadget first. Two gadgets can't
  have the same display name (ADR 85), so the new one is refused as long as
  the old one is installed. The new one then has to be set up again.
