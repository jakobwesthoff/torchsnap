# 28. Describe mascot groups and occasions in the mascot data and pick the mascot by character in two layers

Date: 2026-09-30

## Status

Accepted

Amends [27. Deliver the mascot set from torchsnap-mascot, keep it in assets/mascot, ship it as a stored zip and draw the mascot when the launcher opens](0027-deliver-the-mascot-set-from-torchsnap-mascot-keep-it-in-assets-mascot-ship-it-as-a-stored-zip-and-draw-the-mascot-when-the-launcher-opens.md)

## Context

The launcher shows one of the mascot variants per launch. Selection rules that
weighed every variant alike over-represented characters with several variants:
a character with an SFW and an NSFW variant showed twice as often as one with a
single variant, and a costume with many related variants far more often.
Boosting the occasions with relative weights meant that a weight's meaning
depended on what else was active.

A seasonal group's mascots show only on their occasion, and some of them only
relate to it, such as a cartoon rabbit in Easter or a moon-themed hero in
FullMoon, and were seen a few days a year at most. The set is organised into
groups that show all year and seasonal ones, and a group has a name and a short
description.

## Decision

**Groups and occasions are data.** torchsnap-mascot keeps the groups in
`groups.json`: per group id a `label`, a `description` for the settings and
`seasonal`. Its export writes the file as `mascot-groups.json` next to
`mascots.json`. A seasonal group holds the mascots that are the occasion itself
(a pumpkin, Santa, an Easter bunny), which show only on their occasion. A mascot
of any group may name seasonal groups in `occasions`: it shows all year in its
own group and also joins the boost of each occasion it names. A seasonal mascot
may name another occasion, which is how the Horror mascots join Halloween.
`pools.rs` builds the pools from each mascot's `group` and `occasions`, the
groups' `seasonal` flag and `occasions.json`: every group that is not seasonal
joins the all-year pool, and an occasion's pool holds its seasonal group plus
every mascot that names the occasion. Code keeps only what the data cannot
express: each occasion's condition (the date windows, Easter, the full moon at
night). A test fails when a mascot names a group that is not in the data or an
occasion that is not a seasonal group.

**Characters.** torchsnap-mascot's `mascots.json` gives every mascot a
required `character`: the costume a viewer recognises, with all its
variants. Its value is the key of one of the character's variants, and
the export sends it with the other per-mascot fields.

**Two layers.** A draw walks the occasions whose condition holds and
whose pool has an eligible character, in the order of
`assets/mascot/occasions.json`. Each is picked with its share of the
launches still left: the effective share is the share times (1 - share)
of every occasion above it that takes part. When no occasion is picked,
the all-year pool is used. Inside the chosen pool a character is picked
uniformly, then one of its eligible variants in that pool. There are no
per-group weights. A variant is eligible unless it is NSFW while NSFW
mascots are off.

**Occasions file and conditions.** `assets/mascot/occasions.json` lists
per occasion its seasonal group, a condition name and a whole-number
share from 1 to 100; the list's order is the priority. The file only
names conditions. `crates/torchsnap-core/src/mascot/conditions.rs` is the registry: per name
a short description and a function of the time. A new kind of
timing is new code. The order and shares are:

| Order | Occasion | Share |
|---|---|---|
| 1 | FullMoon | 90 |
| 2 | NewYear | 90 |
| 3 | Christmas | 40 |
| 4 | Halloween | 40 |
| 5 | Easter | 40 |

A full-moon night at Christmas gives FullMoon 90%, Christmas 4% and the
all-year pool 6%.

**Recently shown.** The launcher keeps the 20 most recently shown
characters in memory; a restart clears it. Only a character that was on
screen enters the list. In a pool with `k` eligible characters, the draw
leaves out the first `min(floor((k - 1) / 2), found)` of the pool's
characters in that list, most recent first.

**The plain Snappy.** `original` is never hidden: it is SFW, the pool
builder always puts it into the all-year pool whatever its group, and
the launcher shows it while random mascots are off. The all-year pool is
therefore never empty.

**When the draw happens.** The launcher window draws its mascot when it
is built, and the time of opening decides the occasions (ADR 27). Each draw
writes one debug record to the developer console.

**NSFW turned off** while an NSFW variant is drawn: the launcher draws
again at once, without NSFW variants. Turning NSFW back on does not
bring the NSFW variant back; the next opening draws as usual.

Rejected:

- A share when alone, turned into a relative weight in code: 99%
  becomes a weight of 9900, 100% cannot be written, and overlaps are
  hard to read. This is what the old weights did.
- The all-year pool gets the rest, scaled down when the active shares
  exceed 100%: on an overlap the all-year pool drops to 0%, and a 99%
  FullMoon ends up at about 66%.
- For thin pools: treating a pool whose characters were all shown
  recently as empty (its share would pass down, so the 90% collapses);
  ignoring the recent list once a pool is exhausted (a 3-character pool
  repeats every third time); always taking the character shown longest
  ago (a fixed, predictable rotation).
- `floor(k / 2)` instead of `floor((k - 1) / 2)`: a 2-character pool
  would alternate strictly.
- A shuffle bag (every character once before a repeat): it needs state
  that survives restarts and changes with every setting and occasion,
  and it would drain the occasion pools.
- A parameterised occasions file with dates and expressions: a script
  language inside JSON.
- A re-check of the occasions when the launcher is shown: it would swap
  the mascot visibly, and on macOS `launcher-shown` is not emitted.

## Consequences

A character shows equally often whatever its number of variants, and
SFW/NSFW twins no longer double its chance. A group's share of the
all-year pool follows its number of characters.

On a full-moon night the launcher mostly shows the three FullMoon
characters.

Changing a share or the order of the occasions is an edit of
`occasions.json` and needs no export. A new seasonal group in
torchsnap-mascot needs an entry there, and a new kind of timing needs a
condition in `conditions.ts`. Tests fail when a seasonal group has no
occasion, an occasion names an unregistered condition or a group that is
not seasonal, or a registered condition is unused.

A new mascot needs its `character`: the id of the character it belongs
to, or its own key for a new character.
