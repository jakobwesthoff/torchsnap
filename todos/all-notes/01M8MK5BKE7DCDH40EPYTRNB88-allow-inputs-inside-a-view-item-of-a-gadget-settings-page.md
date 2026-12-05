---
title: "Allow inputs inside a view item of a gadget settings page"
kind: feature
component: gadget-host
origin: discussion
tags: [gpui-rewrite, api-design]
---
# Allow inputs inside a view item of a gadget settings page

A gadget settings page has an item type `view` that shows a tree of
primitives through a settings session like a launcher view (ADR 0109). Its
first version takes only actionables. Jakob decided in asqr round 94
(2026-11-29) that inputs inside such an item (`input`, `slider`, the select
component) come after it as this follow-up: "erst mal nur die
Actionables-Variante, und dann schauen wir weiter". Today no primitive is an
input, and `Root::SettingsView` pins that with a test
(`a_settings_view_holds_no_input` in `primitive_check_tests.rs`).

## What is open

- Which inputs a `view` item may hold, and how their values reach the
  gadget (the commands of the view, as for its actionables, or the
  settings store as the fixed input items do).
- How this sits beside the fixed input items of the page, so a settings
  page does not get two ways to show one text field.
