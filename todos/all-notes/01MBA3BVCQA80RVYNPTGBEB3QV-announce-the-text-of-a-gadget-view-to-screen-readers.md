---
title: "Announce the text of a gadget view to screen readers"
kind: feature
component: ui
horizon: someday
origin: review
tags: [accessibility]
---
# Announce the text of a gadget view to screen readers

A gadget view in the launcher tells a screen reader only which entry is selected. Text that cannot be selected, such as an explanation or a status line that changes while the view is open, is never announced. Somebody who cannot see the view does not learn that it changed.

## Today

Focus stays in the launcher's query field, and the selected entry reaches assistive technology as the active option of that field. For the result list, a status node also says "No results". For an open view, `announcement_text` in `crates/torchsnap-app/src/windows/launcher/view.rs` answers `None`. Read in the code on 2027-01-02.

## What to build

Each open view gets one announcer. It says the view's static text and status when they change, politely, so it does not cut off what is being read, and at most once in 2 seconds. Lines of the host itself, such as an error in the footer, are never held back by this limit.

`Accessible::announcement` in `crates/torchsnap-ui/src/a11y.rs` builds a node that macOS announces. The `status_node` in `crates/torchsnap-app/src/windows/launcher/announce.rs` does not use it yet.

## Decisions

- 2027-01-02: not built now. It is done together with the VoiceOver walk, as only listening to it shows whether it helps or is noise.

## Revisit when

The VoiceOver walk through Torchsnap is made.

## Relations

- Relates to: [Walk Torchsnap with VoiceOver and fix what it reads wrong](01M7H1V5N2NAGGQQ70CX0H0MGZ-walk-torchsnap-with-voiceover-and-fix-what-it-reads-wrong.md)
