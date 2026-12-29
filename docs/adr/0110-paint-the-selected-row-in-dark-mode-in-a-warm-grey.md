# 110. Paint the selected row in dark mode in a warm grey

Date: 2026-12-29

## Status

Accepted

Amends [52. Take the colours from the Radix scales and give primitives one colour token](0052-take-the-colours-from-the-radix-scales-and-give-primitives-one-colour-token.md)

## Context

ADR 52 takes each role of the theme from one step of a colour scale. The
selected row is accent 3 in light mode and neutral 4 in dark mode.

In dark mode, neutral 4 is a plain grey close to the colour of the window.
The accent step alone turns brown there.

## Decision

In dark mode the selected row is neutral 6 with a fifth of accent 6 over it,
a warm grey. The selected section in the sidebar of Settings has the same
colour. Light mode keeps its accent steps.

## Consequences

- The selection stands out more from the window than neutral 4 did.
- These two roles are a mix of two steps in dark mode. `Colors::from_scales`
  computes it, so a change of the scales changes it too.
