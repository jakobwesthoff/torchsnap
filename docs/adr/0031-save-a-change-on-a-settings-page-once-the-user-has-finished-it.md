# 31. Save a change on a settings page once the user has finished it

Date: 2026-04-08

## Status

Accepted

## Context

The user changes settings on the pages of Torchsnap's Settings. A page is a
list of items, such as switches, sliders and text fields, and one renderer
draws them for all gadgets and for some pages of Torchsnap itself (ADR 28).

A switch changes in one step. A slider passes many values while the user
drags it, and a text field holds half a word while the user types. So the
page has to know when a change is finished, and what happens to an input
that is not valid.

## Decision

**The page saves a change when the user has finished it, and each kind of
control has its own moment for that.**

- A switch or a choice saves at once.
- A slider saves when the user releases it or moves it with a key.
- A text or number field holds a draft, which is the text as typed so far.
  It saves the draft when the user presses Enter, leaves the field or leaves
  the page.

A draft that is not valid, such as a number outside the allowed range, is
not saved. It stays in the field, and the page says under it what is wrong.
Escape throws a draft away and brings the saved value back.

## Consequences

- A gadget hears nothing of a draft. It learns of the new value only after
  the page has saved it (ADR 29).
- A saved value reaches the settings file a moment later (ADR 92).
- When the user leaves the page with a draft that is not valid, the draft is
  lost and the saved value stays.
