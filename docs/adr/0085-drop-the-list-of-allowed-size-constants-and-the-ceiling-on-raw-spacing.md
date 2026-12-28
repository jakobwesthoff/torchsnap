# 85. Drop the list of allowed size constants and the ceiling on raw spacing

Date: 2026-12-27

## Status

Accepted

Amends [33. Build the UI in GPUI and split the host into crates with a fixed layering](0033-build-the-ui-in-gpui-and-split-the-host-into-crates-with-a-fixed-layering.md)

## Context

Under ADR 33 the architecture test refused a constant named for a radius,
a height or a size that holds a number, except the listed ones, and held
the raw `px(<number>)` gaps, paddings and margins below a ceiling.

`Metrics` has a scale for text sizes and corner radii. It has none for
the heights of components, so a component with a height of its own needed
an entry in the list. It has only a factor for spacing, so
`Metrics::space(2.75)` passed where `px(11.)` counted against the
ceiling.

## Decision

Text sizes and corner radii come from `Metrics`. The architecture test
refuses a raw number in `text_size` and `rounded`, and a constant named
`*TEXT_SIZE` or `*RADIUS` that holds one. The height of a component is a
constant of that component, with its reason in its own comment. Gaps and
paddings are free. The screenshot tests show what a change to them does.

The list of allowed size constants and `MAX_RAW_SPACING_SITES` are
removed.

## Consequences

New code may write `px(7.)` as a gap. A screenshot test catches a change
only in a view that has a reference, and it does not check that a size
follows a scale.
