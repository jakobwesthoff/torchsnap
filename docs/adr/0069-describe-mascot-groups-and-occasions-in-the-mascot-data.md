# 69. Describe mascot groups and occasions in the mascot data

Date: 2026-09-30

## Status

Accepted

## Context

Torchsnap's mascot wears another costume each time the launcher opens. Most
costumes may come up on any day. Some belong to an occasion, such as Santa
to Christmas or a pumpkin to Halloween, and should show only then. While an
occasion lasts, its costumes come up more often than the others (ADR 70).

There is a third kind. A cartoon rabbit fits Easter, but it is not an Easter
bunny. If such a costume is tied to its occasion like the others, users see
it on a few days a year at most. If it isn't, it comes up no more often at
Easter than on any other day.

The costumes are drawn and exported outside this repository (ADR 67). So the
question is also where it is written down which costume belongs to what.

## Decision

The data that comes with the costumes says it, and code only knows when an
occasion is.

**Each costume is in one group.** A group collects costumes of one theme,
such as Adventure. It has a name, a short description and the flag
`seasonal`. A seasonal group holds the costumes that are the occasion
itself, and they show only then. All other groups show all year.

**A costume of any group can name occasions as well.** The cartoon rabbit is
in the group Cartoons, which shows all year, and names Easter. So it may
come up on any day, and at Easter it is also among the costumes that come up
more often. A seasonal costume can name a second occasion in the same way.

From this the app builds the pools it draws from: one for the whole year and
one for each occasion. An occasion's pool holds its seasonal group and every
costume that names it.

**Code holds what the data can't express.** These are the conditions, such
as the date of Easter or a night with a full moon. Each has a name and a
function in `crates/torchsnap-app/src/mascot/conditions.rs`. The
hand-written file `assets/mascot/occasions.json` joins the two: it lists,
for each occasion, its seasonal group, the name of its condition and how
often it is picked (ADR 70).

The file only names a condition and holds no dates or formulas. That would
amount to a script language inside JSON.

## Consequences

- A new costume needs no change of the code, as its group and its occasions
  come with the export.
- A new seasonal group in the exported data needs an entry in
  `occasions.json`. When no condition fits it, it also needs a new one in
  `conditions.rs`.
- Tests compare the three. They fail, for example, when a costume names an
  unknown group, when a seasonal group has no entry in `occasions.json` or
  when a condition is not used.
