# 81. Fade the flakes below a shrunk card where they are

Date: 2026-12-27

## Status

Accepted

Amends [80. Let the falling snow end below the card](0080-let-the-falling-snow-end-below-the-card.md)

## Context

ADR 80 ends the snow 120 points below the card and lets this edge glide to
its new place when the card changes its height. When the card shrinks, the
edge sweeps up through the flakes, which looks unnatural.

## Decision

The edge is at its new place at once. Flakes below it fade where they are,
each as fast as it would have on its way through the edge: its speed over the
40 points in which flakes fade. Flakes that a taller card lets be seen come in
the same way.

`Shown` in `snow/falling.rs` keeps between frames how much of each flake the
card lets be seen. `snow/lower_edge.rs` is gone.

## Consequences

- There is one rule for how fast a flake fades, and no duration of its own for
  a change of height.
- The slowest flakes need about three seconds to fade.
