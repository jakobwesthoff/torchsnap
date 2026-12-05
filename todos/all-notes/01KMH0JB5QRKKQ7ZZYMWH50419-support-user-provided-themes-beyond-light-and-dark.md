---
title: "Support user-provided themes beyond light and dark"
kind: feature
component: ui
tags: [ux]
---
# Support user-provided themes beyond light and dark

The GPUI build has two fixed palettes, `Colors::light()` and
`Colors::dark()` in `crates/torchsnap-ui/src/theme/colors.rs` (`Palette` is
an alias of `Colors`), and follows
the OS appearance; there is no theme setting (module documentation of
`crates/torchsnap-ui/src/theme/mod.rs`, `Theme::sync`). Users should be
able to install and switch between alternative visual themes beyond the
built-in light and dark.

## What needs to be designed

- **Theme format**: What does a user-provided theme consist of?
  - A file of values for the `Palette` fields?
  - A JSON/TOML manifest with color values?
  - Support for custom fonts, border radii, spacing?
  - Can themes override component-level styles or only tokens?
- **Theme discovery**: Where do themes live on disk?
  - A `themes/` directory in the app data folder?
  - Each theme as a directory with a manifest + assets?
- **Theme switching**: How does the user select a theme?
  - Settings panel dropdown
  - Launcher command ("Switch theme")
  - Live preview before committing?
- **Theme authoring**: How easy is it to create a theme?
  - Provide a template/starter theme
  - Document all available tokens
  - Hot-reload during development?
- **Scope of customization**:
  - Colors only (safest, easiest)?
  - Colors + typography + spacing (more expressive, harder to
    guarantee readability)?
  - Full style override (maximum power, risk of breaking layout)? GPUI has no CSS, so this would need an own format.
- **Compatibility**: How do themes interact with gadgets?
  - Gadgets should use the same semantic tokens
  - A theme that changes tokens automatically affects gadgets
  - What if a gadget defines its own tokens?

## Prior art

- **Alfred**: Appearance preferences with importable `.alfredappearance` files
- **Raycast**: Built-in theme picker, community themes as JSON
- **VS Code**: Full theme extensions with token color customization
- **iTerm2**: Color profiles as `.itermcolors` plists

## Relationship to current system

Every window takes its colours from one `Palette` value
(`crates/torchsnap-ui/src/theme/mod.rs`, `palette(cx)`), chosen from the
OS appearance. The seam for other colours exists: a `ThemeSet` holds a
`light` and a `dark` `Colors`, and `Theme::install` replaces the standard
set (`ThemeSet::standard()`); no host calls it yet (2026-11-20). User
themes would be additional sets read from files at start and a way to
choose one; that choice reintroduces the Theme setting
that the rewrite removed, so the settings design has to say how a theme
and the OS light/dark switch combine (a theme per appearance, or a theme
that replaces both).
