# 172. Take text sizes and corner radii from the metrics and leave gaps free

Date: 2026-12-27

## Status

Accepted

## Context

The theme of Torchsnap's windows has a type for sizes, `Metrics`. It holds a
scale of text sizes and one of corner radii, each a short row of named
steps, such as `radius_md`. Code that names a step has the same size as all
other code that names it. But a developer can also write a number of their
own instead, and only a check finds that.

The question is for which sizes such a check makes sense. For the height of
a component, `Metrics` has steps only for a few, such as the controls that
sit in a row. For gaps it offers only a factor: `space(2.75)` is 11 points.
That call is no better than writing the 11 points directly, as the number is
just as free.

## Decision

Text sizes and corner radii come from `Metrics`. The architecture test,
which checks rules over the source code, refuses a plain number in the calls
`text_size` and `rounded`. It also refuses a constant that holds such a
number and is named for it, such as `TITLE_TEXT_SIZE`.

The other sizes are free:

- A component whose height is no step keeps it as a constant of its own, and
  a comment beside it gives the reason.
- Gaps and paddings may be plain numbers, such as `px(7.)`. The screenshot
  tests, which compare a drawn window with a stored picture, show what a
  change to them does.

A constant that has to state a number of its own, as no step fits, is listed
in the test with its reason, in `ALLOWED_SIZE_CONSTANTS`. The corner radius
of a macOS window, for example, is measured.

## Consequences

- A screenshot test notices a changed gap only in a view that has a stored
  picture. It does not check that a size follows a scale.
- A radius or text size that no step states needs an entry in
  `ALLOWED_SIZE_CONSTANTS`, or a new step in `Metrics`.
