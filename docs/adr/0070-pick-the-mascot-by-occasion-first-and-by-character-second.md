# 70. Pick the mascot by occasion first and by character second

Date: 2026-09-30

## Status

Accepted

## Context

At each opening the launcher picks a costume for its mascot at random. An
even pick among all pictures gives the wrong result in two ways.

Some costumes exist in several variants, for example one that is suitable
for work and one that isn't (NSFW). If every picture has the same chance, a
costume with two variants shows twice as often as one with a single variant.

Costumes for an occasion, such as Christmas, should show more often while it
lasts. A weight for them, such as "ten times as likely", is hard to choose.
What it amounts to depends on what else can be picked at that moment.

## Decision

The launcher first picks the occasion, then the character and then one of
its variants. A character is the costume that a viewer recognises, with all
its variants.

**The occasion.** Each occasion has a share in percent, and the order in
`assets/mascot/occasions.json` is the priority. The draw goes through the
occasions that hold at this moment. Each takes its share of what the ones
before it have left. What remains goes to the pool for the whole year, which
holds the costumes that belong to no season. Christmas alone gets 40
percent. When there is a full moon on a night at Christmas, the full moon
takes its 90 percent first. Christmas then gets 40 percent of the remaining
10, which is 4, and the pool for the whole year gets 6.

**The character.** In the chosen pool every character has the same chance,
however many variants it has. The groups that sort the costumes by theme
(ADR 69) have no weights either.

**No quick repeats.** The launcher remembers the last 20 characters that
were on screen, until Torchsnap quits. The draw leaves out the ones shown
last, but always fewer than half of the characters in the pool. So a pool of
three leaves out one. A pool of two leaves out none, as its characters would
otherwise strictly take turns.

**NSFW costumes.** They take part only while the user allows them. When the
user turns them off while one is on screen, the launcher draws another at
once.

**The plain Snappy.** The mascot without a costume is always in the pool for
the whole year, so that pool is never empty. It is also the mascot that
shows when the user turns random mascots off.

These ways were rejected:

- A share that the code turns into a weight. A share of 99 percent would be
  a weight of 9900, one of 100 percent can't be expressed, and overlapping
  occasions are hard to read.
- Shares that are scaled down when they add up to more than 100 percent. The
  pool for the whole year would then get nothing on such a day.
- Ignoring a small pool once all its characters were shown. Its share would
  go to the other pools, so the 90 percent of the full moon would not hold.
- Forgetting the remembered characters once a pool is used up, or always
  taking the one shown longest ago. The first repeats a character of a small
  pool too often, and the second is a fixed order.
- Showing every character once before any repeats. The launcher would have
  to store this across restarts and adjust it to each setting and occasion,
  and the small pools of the occasions would run empty.

## Consequences

- On a full-moon night the launcher shows mostly the same few characters, as
  the pool of that occasion is small.
- A group with many characters shows more often than a small one.
- A change to a share or to the order is an edit of `occasions.json` and
  needs no new export of the costumes.
- Each picture in the exported data has to name its character. If one names
  none, the app can't read the data and the launcher shows no mascot.
