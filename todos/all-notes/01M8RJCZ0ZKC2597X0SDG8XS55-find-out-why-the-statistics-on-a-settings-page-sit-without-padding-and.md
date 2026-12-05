---
title: "Find out why the statistics on a settings page sit without padding and in the wrong fonts"
kind: investigation
component: ui
status: needs-discussion
horizon: next
origin: discussion
tags: [ux, rendering, gpui-rewrite]
---
# Find out why the statistics on a settings page sit without padding and in the wrong fonts

Jakob, 2026-12-01, using the rewrite on the Mac: the statistics on the Website Metadata settings page look wrong, as they have no padding; the same on the bangs gadget's settings page (its database statistics); and the fonts in those sections are off as well. Find out why, then discuss with Jakob and choose the fix together. The question to answer first: is this a general problem of the kit's components inside a settings section, or a misconfiguration of this one item?

## Jakob's screenshots (Mac, dark, 2026-12-01)

- [Website Metadata](_assets/01M8RJCZ0ZKC2597X0SDG8XS55-find-out-why-the-statistics-on-a-settings-page-sit-without-padding-and/stats-1.png): "Cached domains 18", "Favicon storage 782.5 KB".
- [Bangs](_assets/01M8RJCZ0ZKC2597X0SDG8XS55-find-out-why-the-statistics-on-a-settings-page-sit-without-padding-and/stats-2.png): "Total bangs", "Unique services", "Source", "Imported".
- The calculator's statistics show the same (Jakob, same day, no picture): it is a general problem of every stats item on a settings page, not one page's configuration.

What they show: the facts start at the section's left border, where every other row's text starts at the row inset (about 14 pt in); they touch the bottom border; there is no row padding above them under the divider; labels and values are set in a larger size than the rows' secondary lines and closer to the titles' size, with the label in the secondary colour. A second thing on the Bangs page, outside this todo's question but in the same picture: the link `duckduckgo.com/bangs` in the note below sits indented against the note's text.

## First findings (lead, 2026-12-01, from the code)

- The kit's `facts` with `FactsLayout::Rows` (`gadgets/ui-kit/src/components/facts.rs`) has no padding of its own: a column of 20 pt rows, label then value with 8 pt between. It leaves the inset to its container, as the launcher's views give it one. `status_line` in the same file pads itself by 16 pt, so the kit is not consistent either.
- The settings page's stats item puts that tree into the section bare (`page_view.rs` ~1078), while its header is a host `Row` with the row inset. That explains the flush left edge and the missing bottom space on every stats item: Website Metadata, Bangs, Calculator, Clipboard alike. So it is a placement gap in the settings page, with a kit inconsistency behind it.
- The fonts: `facts` sets label and value in `TextSize::Base`, the label in the secondary colour; a settings row sets its secondary line in the small size. Next to the rows the facts read as a second set of titles. To compare in pictures.
- Two candidate fixes for the discussion: (a) the settings page wraps a stats tree in the row inset (as a row would), and `facts` stays container-placed; (b) `facts` takes an inset like `status_line`, which changes every view that uses it. And for the fonts: the label in `Sm` like a row's secondary line, or the settings page's own fact rows instead of the kit's.

## What the code shows (read 2026-12-01, not yet checked against a picture)

- The page's stats item is drawn by `stats_elements` in `crates/torchsnap-app/src/windows/settings/page_view.rs` (around line 1043). Its header ("Statistics" and the Refresh button) is a host `Row`, which brings the row's own insets. The statistics themselves are a primitive tree pushed into the section as they are (`TreeElement::new(...)`, around line 1078), with no row or inset around it.
- The tree comes from `stats_tree` in `crates/torchsnap-app/src/windows/settings/pages/host_pages.rs` (around line 122): the kit's `facts` component (`gadgets/ui-kit/src/components/facts.rs`) with `FactsLayout::Rows`, one fact per line of the maintenance model.
- A gadget's own stats item takes the same path (`page_view.rs` `stats_tree` around line 72, and a gadget's tree), so the same gap would show on every page with a stats item; Jakob saw it on the bangs gadget's database statistics too.
- The fonts: the facts tree draws with the kit's text sizes and the renderer's fonts, while the rows around it use the host `Row` and `Label` of the settings window; compare both (family, size, weight, colour) against the page's other rows.

## To find out

- Pictures of the Website Metadata page and the bangs gadget's page (and another gadget page with a stats item), light and dark, with the insets marked and the fonts beside a normal row's.
- Whether `facts` is meant to carry no padding of its own (a kit component placed by its container) and the settings section must give a tree item the row inset, or whether `facts` should pad itself; check how the launcher's views place `facts`, where it looks right.
- Whether other tree items on settings pages (the view item of ADR 109) share the gap.
- A screenshot scene for the fixed state, so it cannot come back unnoticed.

## Decisions

- Jakob, 2026-12-01 (chat): file it, find out why, discuss it with him, then choose the solution together. The same for the bangs database statistics; the fonts in those sections are off too.
