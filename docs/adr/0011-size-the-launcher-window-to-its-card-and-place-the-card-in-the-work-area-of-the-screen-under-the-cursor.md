# 11. Size the launcher window to its card and place the card in the work area of the screen under the cursor

Date: 2026-03-28

## Status

Accepted

Amended by [2. Open windows through a registry that presents, fades and closes them by kind](0002-open-windows-through-a-registry-that-presents-fades-and-closes-them-by-kind.md): the launcher window is closed when it hides, after a fade-out, and not shrunk.

Amended by [78. Let it snow in the launcher as an ornament of its own](0078-let-it-snow-in-the-launcher-as-an-ornament-of-its-own.md): the window has 16 points more room above the mascot, so that snow fits on it.

## Context

The launcher window is transparent and holds the card, the card's shadow
and the mascot that stands on the card's top edge. A window that fills the
whole screen makes the platform allocate a surface for every pixel of the
screen, although the card covers a small part of it. The launcher also
opens on the screen that holds the cursor, where a menu bar, a top bar or a
dock takes part of the screen.

## Decision

**The window is as large as its content needs.** It is `CARD_WIDTH` (680
points) plus a shadow pad of `SHADOW_PADDING` (64) on each side wide. Its
height is the mascot headroom (`CARD_TOP_OFFSET`, 181.9 points: a 192
point mascot whose feet reach 10.1 points into the card), the card and one
shadow pad below it. No shadow pad lies above the card: the headroom is the
whole space above it. The pad at the sides and the bottom holds the shadow.
The window's unplaced height is the headroom, the card at a full page of
rows and the pad.

**The launcher window is closed when it hides** (ADR 2).

**The card stands a quarter down the work area.** `launcher/placement.rs`
centres the window horizontally on the work area of the screen under the
cursor, which `place_panel` in `shell/registry.rs` gets from the overlay.
The card's top lies a quarter of the work area's height below the work
area's top, and never less than the headroom below it, so the window's top
is never above the work area. The card's bottom stays `BOTTOM_MARGIN` (16
points) clear of the work area's bottom: the list then shows fewer rows and
scrolls the rest. When even the smallest card does not fit under the quarter
rule, the window moves up and its headroom reaches above the work area, but
the card's top never does.

The work area is the screen without its menu bar, top bar and dock.

## Consequences

With a work area equal to the screen, the card's top lies at a quarter of
the screen's height. With a menu bar of height `b` on a screen of height
`h`, it lies at `b + (h - b) / 4`.

The top clamp acts when a quarter of the work area's height is smaller than
the headroom, which is a work area under about 728 points high.
