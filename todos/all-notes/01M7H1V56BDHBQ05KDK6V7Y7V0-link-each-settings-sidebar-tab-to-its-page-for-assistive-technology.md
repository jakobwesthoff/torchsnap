---
title: "Link each settings sidebar tab to its page for assistive technology"
kind: improvement
component: ui
impact: low
origin: review
tags: [accessibility, gpui-rewrite]
---
# Link each settings sidebar tab to its page for assistive technology

The settings sidebar is a `TabList` with `Tab` items (`crates/torchsnap-ui/src/layout/sidebar.rs`). It is one tab stop on the selected item; Up, Down, Home and End move focus and Enter or Space opens a page, as the arrow keys would otherwise build every gadget page on the way. What is missing is the link from a tab to its page.

## Problem

`aria_controls` from a tab to the page is impossible with `gpui` 0.3.0 (checked in its source 2026-12-28; the same at the Zed revisions `faf8f0b` and `2ef6b6b4`, checked 2026-12-04): the page's AccessKit id is a hash that GPUI does not expose. Assistive technology therefore cannot jump from a tab to the page it opens.

## Suggested fix

Set `aria_controls` when GPUI exposes the node id of an element, or give the page a stable id GPUI lets the caller choose. Until then nothing to do but keep this open.

## Relations

- Part of: [Make Torchsnap's GPUI windows accessible](01KMH2C7PEM81PX3TWGQHSZ4TJ-make-torchsnaps-gpui-windows-accessible.md)
