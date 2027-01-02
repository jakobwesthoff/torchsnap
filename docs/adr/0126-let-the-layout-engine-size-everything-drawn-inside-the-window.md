# 126. Let the layout engine size everything drawn inside the window

Date: 2026-11-24

## Status

Accepted

## Context

The layout engine of GPUI, the UI framework of the app, works out how large
the parts of a window are. It does this by the rules of CSS, such as flexbox
and percentages. Code can also compute a size itself and hand it to a part
as a fixed value. Then there are two calculations of the same layout, and
they can disagree.

This is how the clipboard history lost the last rows of its detail. The
launcher computed the height that was left for them from constants for
borders, padding and gaps. It took the width of the list for the width of
the whole view, so the result was 50 points too small. The tests didn't
notice, because they passed a height of their own.

## Decision

**The UI code computes no size that the layout engine can produce.**
Everything drawn inside a window gets its size from flexbox, percentages and
aspect ratios.

**Two numbers stay computed,** because they are needed before there is a
layout:

- **Which rows of a list are built.** A long list builds only the rows in
  view, so their number has to be known before it is drawn. In a gadget's
  list it follows from the height the list had in the last frame.
- **The size of the launcher's window.** GPUI can't size a window by its
  content before the layout has run.

**A test enforces the rule.** The architecture test
(`crates/torchsnap-architecture/tests/architecture/geometry.rs`) reads the
source code and fails when it finds one of these:

- a sum with a height constant, such as `ROW_HEIGHT + 8.0`,
- arithmetic in the argument of a call that sets a size or an offset,
- a name with `measured` or `bounds` in such an argument. This would put a
  value of the last frame back into the layout.

The few places where a computed value is right are on a list in the test,
each with its reason. One is the thumb of a switch, which moves with an
animation, as the layout engine can't animate. An entry that no longer
matches anything fails the test too.

The rule does not forbid reading a size after the layout, for example to
find what was clicked or to scroll.

The test doesn't look for names that suggest a computed height, such as
`room`. The same mistake passes under any other name, and a harmless use of
the word would fail the test.

## Consequences

- A new size computed in code fails the architecture test until it stands on
  the list with a reason.
- The test sees forms of code and not what a value means. A height that is
  computed into a variable or passed on as a parameter escapes it. For such
  cases there are only the screenshot tests. The test also does not read
  `gadgets/ui-kit`, where the components for host and gadgets are.
- A part that must not be taller than its parent gets a percentage as its
  maximum height. This works only directly inside a parent whose height is
  known, which means that it is set or that flexbox has given it. In a
  launcher card that is only as tall as its content, flexbox gives no such
  height (ADR 127).
- A long list gets no height from a percentage of a part that flexbox has
  grown. It is placed over that part as an absolute child of the same size.
