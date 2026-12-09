---
title: "Add an i18n framework early, with English as the only locale"
kind: feature
component: ui
---
# Add an i18n framework early, with English as the only locale

Evaluate and integrate an i18n framework early, even though the initial
implementation will be English only. Retrofitting i18n is significantly
harder than baking in the infrastructure from the start.

## What needs to be localized

- Built-in command names ("Quit", "Settings")
- Settings panel labels and descriptions
- Placeholder text ("Type to search")
- Error messages and status text
- Gadget-provided strings (gadget names, result labels, action
  names)
- Keyboard shortcut display (Cmd vs Ctrl, platform-specific names)

## Library candidates

All strings of the GPUI build are Rust strings: window text in
`crates/torchsnap-app`, component text in `crates/torchsnap-ui`, tray
labels in `crates/torchsnap-platform` and error messages in
`crates/torchsnap-gadget-host`. There is no i18n code anywhere yet.

- **`rust-i18n`**: key lookup from YAML or JSON files, compile-time embedding.
- **`fluent`** (Mozilla's i18n system): plurals, genders and
  interpolation as part of the message syntax; heavier.
- **Simple key-value map**: roll our own minimal system with typed key
  lookups. No dependency, no pluralization or formatting built in.
- Whichever is chosen, check the licence of the exact version and of its
  dependencies first (CLAUDE.md, "Dependencies").

## Gadget i18n

- Gadgets should be able to provide translations for their own
  strings
- Gadget manifest could declare supported locales
- Host provides the current locale to gadgets so they can select
  the right translation
- Fallback to English if a translation is missing

## What needs to happen

1. Evaluate the candidates: build a small proof of concept with
   2 or 3 options, including how a component such as `Button` takes a
   translated label and how accessibility names (ADR 0038) are translated
   with it
2. Pick one and integrate into the project
3. Extract all hardcoded English strings into translation keys
4. Set up the translation file structure (e.g. `locales/en.json`)
5. Document the i18n workflow for future contributors
6. Define how gadgets provide and access translations
