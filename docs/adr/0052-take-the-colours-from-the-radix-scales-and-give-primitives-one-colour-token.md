# 52. Take the colours from the Radix scales and give primitives one colour token

Date: 2026-11-27

## Status

Accepted

Amended by [110. Paint the selected row in dark mode in a warm grey](0110-paint-the-selected-row-in-dark-mode-in-a-warm-grey.md): the selected row in dark mode is neutral 6 with a fifth of accent 6 over it.

## Context

The theme's colours were the tokens of the React UI's `theme.css`
(Tailwind's oklch palette converted to sRGB) and values taken from
Tailwind utilities at the React UI's use sites, one hex value per role and
appearance, each set by a literal of its own. Several roles held the same
colour under different names.

The layout primitives named colours with three tokens: `Tone` for text and
icons, `Fill` for a `div`'s background and `Border` for its edges. The
three overlapped (an accent tone, an accent fill and an accent border),
and a colour the host's theme had could reach a gadget only through one of
the names these tokens offered.

## Decision

### The scales

The theme's colours are steps of six colour scales of Radix Colors 3.0.0
(https://github.com/radix-ui/colors), each named by its job:

| Scale | Radix scale |
| --- | --- |
| neutral | `gray` |
| accent | `orange` |
| danger | `red` |
| warning | `amber` |
| success | `green` |
| info | `blue` |

`crates/torchsnap-ui/src/theme/radix/` holds the sRGB values of the twelve
steps of each scale in light and in dark, with Radix's MIT licence beside
them and an entry in `THIRD-PARTY-NOTICES`. The display-p3 values of the
Radix files are not used. Each scale also has a contrast colour, the
colour of text on its step 9, as Radix Themes 3.1.6 sets it: white, and
`#21201c` on the amber.

A step has the same job on every scale: 1 and 2 are backgrounds, 3 to 5
the fills of an element at rest, under the pointer and pressed, 6 to 8
borders, 9 and 10 the solid colour and its hover, 11 and 12 text. Each
scale has its own values per appearance, so a step keeps its job in both:
step 12 is dark text on light backgrounds and light text on dark ones.

### The theme's roles

`Colors` keeps the roles the windows and controls paint with, each a step
of a scale, the same step in both appearances, with two exceptions:

- The dark surfaces sit one step above the light ones: the window surface
  is neutral 1 in light and 2 in dark, and the subtle, hover and active
  surfaces follow.
- The selected row is accent 3 in light and neutral 4 in dark.

The modal scrim and the layers of a floating surface are translucent and
take no step. The step of every role is in `Colors::from_scales`.

Roles that held the same colour in both appearances are one role:
`text_muted` (once also `text_tertiary`) and `surface_subtle` (once
`surface_inset` and `surface_group`). Roles that no code read are gone.
`row_hover` stays apart from `hover`: in dark it is neutral 3, a
step below the dark selection, so a row under the pointer does not look
selected.

A role that the wire's `Color` also names has the wire's name: `text`,
`hover`, `active`, `divider` and `danger` (the error scale). `danger_text`,
`border_input`, `row_hover`, `sidebar_selection`, `sidebar_hover` and
`text_selection` are the host's own roles.

The roles whose step was chosen against their contrast:

| Role | Step |
| --- | --- |
| `text_muted` | neutral 11, the step of `text_secondary` |
| `placeholder`, the placeholder of an empty text field or select | neutral 10 |
| `danger_text`, error text and the icon beside it | danger 11 |
| `accent_text`, accent text and the icon beside it | accent 11 |
| `danger`, the error fills and borders | danger 9 |
| `accent`, the accent fills and borders | accent 9 |
| `focus_ring` | accent 10 |
| `sidebar_selection` in light | accent 4 |
| `sidebar_hover` in light | neutral 3 |

### One colour token for the primitives

`Color` takes the place of `Tone`, `Fill` and `Border` for text, icons,
fills and borders. A colour is one of three kinds:

| Kind | On the wire | Resolved |
| --- | --- | --- |
| Role | `"text_muted"` | from the theme's roles, per appearance |
| Step | `{"accent": 9}` | from the scale, the same step in both appearances |
| Contrast | `{"contrast": "accent"}` | the scale's contrast colour |

The roles a gadget can name are `text`, `text_secondary`, `text_muted`,
`surface`, `surface_subtle`, `hover`, `active`, `selection`, `border`,
`divider`, `placeholder` and `clear`. A role lets a gadget follow a choice
that differs between the appearances, such as the selected row's fill,
which no single step gives. A step outside 1 to 12 does not decode. The
renderer resolves every colour of a primitive in one place,
`primitive::style::colour`.

The kit has no named constants that stand for roles, as the roles are on
the wire under their own names.

The `placeholder` role on the wire is the faint fill of content on its
way: the theme's `placeholder` at 15 %.

A badge sits on step 3 of its scale, the fill of an element at rest, and
on step 4 in a selected row, as the light selection fill is nearly step 3
of the accent. The label of a danger badge is on danger 11, as the host's error text is,
and that of an accent badge on accent 11, as the host's accent text is.

The host's own controls take the same `Color`: `Label::color` and
`Icon::color` take a `Color`, and a `Badge` takes a `Scale` (`Badge::scale`).
A scale's badge text and hue come from `primitive::style::ink`: step 11
text on a step 9 hue for the accent, danger and info scales, one step for
the others (11 for neutral and success, 9 for warning). A `BannerKind`
maps to a scale in one place, `layout::banner::scale`. The host's former
`Tone`, `LabelTone` and `IconTone` are gone.

A faint wash of a colour (the tint of a badge, a banner, a filter pill, the
hover fill of a button or a disclosure header) is `primitive::style::tint(color,
strength)`, the colour at that share of its own opacity. Each control keeps
the strength it had.

The console's log levels (`AppColors` in the app's `tokens.rs`) are steps
too: error is danger 9, warn is warning 10 and info is info 10 in both
appearances, each the step nearest the Tailwind 400 colour the console had
before, measured in sRGB over the solid and text steps 9 to 11 in both
appearances. Debug and trace are neutral 9 and neutral 11 in light, and the
`text` role at an alpha of 0x66 and 0x40 of 0xff in dark. The sixteen
gadget dots stay Tailwind colours.

### Themes

`Theme::install` replaces the theme's roles. The steps a primitive names
come from the Radix tables and stay the same under an installed theme.

## Consequences

- A change to a scale's value changes every role and every primitive
  colour on that step, in one place.
- Some contrast pairs fall short of their WCAG floor with these steps:
  the placeholder on the surface (3.7:1 in light, 4.2:1 in dark), white on
  accent 9 and on danger 9, the accent text of the light theme (4.395:1 on
  the surface, 3.553:1 on the accent at 20 %), the text of an accent button
  of the kind `Tinted` in light (3.987:1 at rest, 3.186:1 pressed), which
  keeps the text step as it reads well there, the amber `warning` as
  text, and the green `success` text on the light selection and on the
  light `surface_subtle`. The contrast tests in `theme/colors_tests.rs` pin each
  such pair with its ratio, so any change to it shows there.
- `Tone`, `Fill` and `Border` are gone from the kit.
- The host's `Tone`, `LabelTone` and `IconTone` are gone; a test of each
  pins the colour that its variants drew.
