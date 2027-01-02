# 38. Let an archive replace the installed gadget of its id and keep its data

Date: 2026-04-17

## Status

Accepted

## Context

Users install gadgets, the extensions of Torchsnap, from archives with the
extension `.torchsnap` (ADR 36). Sooner or later there is a new version of
a gadget, and the user opens its archive while the old version is still
installed. Both have the same id, the name by which Torchsnap tells gadgets
apart (ADR 16).

The installed gadget may have settings and a database with the user's data.
So the question is when the new archive may take its place, and what happens
to that data.

## Decision

**An archive with the id of an installed gadget replaces that gadget.** The
data and the settings stay, and the new version goes on with them.

**The review says what the replace does.** Every install shows a review
first. For a replace, it also says whether the new version is newer, older
or the same, and which permissions are new or gone. To compare two versions,
Torchsnap needs them in one form. So every gadget's version has to be a
semantic version such as `1.2.0`, and a manifest with another one is
refused.

**An older version may be installed**, with a warning in the review.

**Torchsnap refuses the replace in two cases:**

- The new version has fewer migrations than the installed one. Migrations
  are the SQL files that set up a gadget's database, one step after the
  other. A database that is further along than the gadget's migrations does
  not open, so the gadget would not load any more.
- The installed gadget is a plain folder that somebody put there by hand,
  and not an archive.

## Consequences

- To go back to a version with fewer migrations, the user has to uninstall
  the gadget first and loses its data.
- An older version can find data that the newer one has changed. Torchsnap
  only warns of it.
- Of a gadget built for another gadget API, Torchsnap reads only the head of
  the manifest (ADR 64). When such a gadget is replaced, the review lists
  every permission as new, and a version with fewer migrations is not
  refused
  (`01M84KWZ2E4G7HBJT5HH5M1QRS-judge-an-update-across-an-api-bump-against-the-installed-manifests.md`).
