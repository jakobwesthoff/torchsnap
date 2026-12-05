---
title: "Search again when a gadget publishes a new catalog"
kind: improvement
component: gadget-host
status: blocked
horizon: next
origin: review
tags: [gpui-rewrite, ux]
---
# Search again when a gadget publishes a new catalog

Raised in the plan review of step R4 on 2026-11-20 (plan `rw-r4catalog-plan.md` in the GPUI rewrite logbook, D7 and finding O9). With R4 a gadget publishes its catalog entries and the host matches them. When a gadget publishes a new list while the launcher shows results, the change appears only at the next keystroke; `refresh_search` does not re-match the catalog.

## Goal

A published catalog that changes the result list of the open query shows without another keystroke.

## Proposal

When a catalog publish lands and a search is active, re-match the open query against the new catalog and send the changed rows the way R3's `Refreshed` message does, under the same rate limit and generation check.

## Decisions

- 2026-11-20, Jakob: file it and implement it in the running GPUI rewrite round.

## Relations

- Depends on: [Let gadgets publish their catalog entries instead of the host asking](01M7V7XKJW422MMF75WCVQEPK5-let-gadgets-publish-their-catalog-entries-instead-of-the-host-asking.md)
