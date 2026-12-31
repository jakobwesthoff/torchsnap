# 80. Let the falling snow end below the card

Date: 2026-12-27

## Status

Accepted

Amends [78. Let it snow in the launcher as an ornament of its own](0078-let-it-snow-in-the-launcher-as-an-ornament-of-its-own.md)

Amended by [81. Fade the flakes below a shrunk card where they are](0081-fade-the-flakes-below-a-shrunk-card-where-they-are.md): the edge no longer glides when the card changes its height, and the flakes below it fade where they are.

## Context

The launcher's window is always as tall as its tallest card needs. The flakes
of ADR 78 fell to the window's lower side, so below a bare search field it
snowed far down the screen.

## Decision

The last flake is seen 120 points below the card's lower side. When the card
changes its height, this edge glides to its new place in about a second, so
that no flake pops in or out.

The launcher hands the snow the lower side its card had in the last frame. The
edge keeps where it was and when, in `snow/lower_edge.rs`. Where a flake is
still follows from the time and its seed alone.

## Consequences

- Below the tallest card the window has only 64 points, so there the flakes
  still end with the window.
- The first frame after the opening shows no flakes behind the card, as no
  card has been drawn yet.
