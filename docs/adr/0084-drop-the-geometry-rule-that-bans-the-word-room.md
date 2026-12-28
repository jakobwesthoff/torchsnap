# 84. Drop the geometry rule that bans the word room

Date: 2026-12-27

## Status

Accepted

Amends [49. Let the layout engine size everything drawn inside the window](0049-let-the-layout-engine-size-everything-drawn-inside-the-window.md)

## Context

The architecture test enforced ADR 49 with four source rules. One of
them, G2, refused every identifier that names a `room`. It was to keep
one bug from coming back: the launcher computed a height, handed it down
as a room, and the clipboard detail lost its last rows.

G2 matches a name. The same mistake passes under another name, such as
`available`. Three entries of the allowlist belonged to G2, and none of
them was such a case.

## Decision

Rule G2 is dropped. G3, G4 and G5 look at the arithmetic and at measured
values written back, and stay. The allowlist's entry for a name that only
looks like geometry goes with G2.

## Consequences

G3 to G5 do not see a height that is only passed on as a parameter. No
test reports it when such a parameter is called `room` again. The
screenshot tests of the views remain.
