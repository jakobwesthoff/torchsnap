# 119. Make a new minor of the gadget API before 1.0 a hard cut

Date: 2026-11-29

## Status

Accepted

Amends [100. Evolve the gadget interfaces additively in two packages and check every change against the released copy](0100-evolve-the-gadget-interfaces-additively-in-two-packages-and-check-every-change-against-the-released-copy.md) (the accepted breaks)

## Context

ADR 100 has the check list every structural break of the live gadget
API against the released copy as one entry in
`gadgets/released-api/accepted-breaks.toml`. At 0.x the runtime matches an
import of a package only to the same minor, so every new minor refuses all
gadgets of the previous one, whatever changed. The move from the released
0.10.0 to 0.12 took 55 entries, and none of them changes whether a gadget
built for 0.10 loads.

## Decision

Before 1.0 a new minor of the gadget API is a hard cut, as the runtime
refuses every gadget of an older minor anyway.

- When the released copy is at 0.x and the live contract at another
  `major.minor`, the check reports no structural finding (`R1` to `R5`,
  `M1` to `M4`) and asks for no entries.
- The version rules (`R6`) hold across the cut. `R6 major`, the
  declaration of 1.0, still takes its entry against the last 0.x release.
- An entry against the release the cut leaves fails, `R6 major` aside.
- Structural breaks are listed within one minor, for a patch release, and
  from 1.0 on, by the rules of ADR 100.
- The 55 entries against 0.10.0 are removed.
- 0.12 is a new API. The CHANGELOG describes it as one, without a list of
  what changed against the older APIs.
- The released copy is not reset to the 0.12 contract by hand: the
  release commit's `just api-snapshot` refreshes it.

## Consequences

- `accepted-breaks.toml` holds no entries, and `just test` passes against
  the 0.10.0 copy without them.
- `release-build` checks the live contract against the copy of the
  previous tag with the same rule, so a release of a new minor before 1.0
  needs no entries.
