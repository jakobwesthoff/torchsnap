# 133. Give primitives one colour token

Date: 2026-11-27

## Status

Accepted

## Context

A gadget describes what it shows as a tree of primitives. These are the
building blocks of its interface, such as a text, an icon or a `div`, which
is a box with a fill and borders. The gadget sends the tree to the host, the
part of Torchsnap that runs the gadgets, and the host draws it in the light
or the dark appearance (ADR 83).

So a gadget can't send a finished colour. It needs a token, a name that the
host turns into the right colour for the appearance. With a set of tokens of
its own for text, one for fills and one for borders, the sets overlap: the
accent colour is in all three. And a gadget can use a colour of the theme
only where its set happens to have a name for it.

## Decision

One type, `Color` in `gadgets/ui-kit/src/tokens.rs`, names the colour of
texts, icons, fills and borders. A colour is one of three kinds:

| Kind | Example in the tree | What it means |
| --- | --- | --- |
| Role | `"text_muted"` | A role of the host's theme |
| Step | `{"accent": 9}` | A step of a colour scale |
| Contrast | `{"contrast": "accent"}` | The colour of text on step 9 of a scale |

The roles and the scales are those of the theme (ADR 132). A role that a
gadget can name has the same name in the tree as in the theme. One of them
means something else: `placeholder` is the faint fill of content that is
still loading, and in the theme it is the text of an empty field. Another
one, `clear`, is not in the theme. It draws nothing, so that a border can
keep its room without a colour.

**Steps alone are not enough.** A role can differ between the appearances in
a way that no single step does. The fill of the selected row, for example,
is orange in light mode and a warm grey in dark mode. A gadget that names
the role `selection` follows it.

**A wrong step is an error.** The host refuses a tree that names a step
outside 1 to 12.

The host resolves every colour of a primitive in one function, `colour` in
`crates/torchsnap-ui/src/primitive/style.rs`. Its own controls take their
colours from the same type. A badge is given a scale, and the colours of its
text and its fill follow from that.

## Consequences

- A gadget can use every step of the six scales, but only the roles that
  `Color` names. The theme has more, such as the fill of a sidebar entry,
  and they stay the host's own.
- The theme's roles can be replaced as a whole with `Theme::install`. The
  steps that a primitive names come from the scales and don't change with
  it.
