---
title: "Weigh GPUI Kit on gpui-pre against our own UI components"
kind: investigation
component: ui
origin: discussion
tags: [gpui-rewrite, dependencies]
---
# Weigh GPUI Kit on gpui-pre against our own UI components

Jakob, 2026-11-24, expects that GPUI Kit (Longbridge's gpui-component,
renamed GPUI Kit, Apache-2.0) would save us a lot, also internally, and
wants its cost and gain worked out again. We carry 14 412 lines of our own
UI library (crates/torchsnap-ui: controls 3 411, text 1 621, layout 1 603,
scroll 1 104, list 696, overlay 590, markdown 456, image 445).

## Earlier decision (2026-11-15)

- Zed's own UI crates (`ui`, `theme`, `picker`, `fuzzy`, ...) are
  GPL-3.0-or-later; Torchsnap is MPL-2.0, so nothing is taken from them.
- GPUI Kit depends on `gpui-pre`, a weekly republication of Zed's GPUI
  crates, with an exact pin; adopting it means leaving our Zed git pin.
  A trial ran then (Kit 0.8.1 on gpui-pre 0.3.10).
- Rule then: no Kit dependency, copy small Apache-2.0 patterns where they
  fit (used for the console table's column layer).

## Questions

- What moving from the Zed git pin to `gpui-pre` costs and risks
  (update cadence, our patches or pins, build, the platform crates).
- Which of our components Kit would replace, and how close its look and
  behaviour can be brought to ours (Jakob: close, not identical, open to
  discuss); which Kit parts could serve as building blocks.
- Licence of the exact Kit version and everything it pulls in.
- Effect on the gallery (separate step) and on visual tests.

Result: replace / adopt partly / keep, with effort, for Jakob.

## Findings (architecture review, 2026-11-24)

- Kit (gpui-kit 0.11.0 on gpui-pre =0.3.14) is not worth adopting wholesale; a bounded spike is worth doing first. Report: archreview-kit-report.md.

- Pin: our pin is Zed 2026-10-22 (faf8f0b6); gpui-pre 0.3.14 is Zed 2026-11-22 (f126950), 416 commits later. No `[patch]` or fork on our side. Every Zed crate we use has a gpui-pre twin, including gpui-pre-apple. The 2026-11-15 trial moved the pin in one commit (13 Cargo.toml lines, 25 code lines), S to M.
- Conflict to settle first: rw-pin-raise-log says no Zed commit after our pin builds on stable 1.98.1 (`map_or_default`), the trial log says gpui-pre 0.3.10 did. One `cargo check` of 0.3.14 decides.
- Cost of Kit: exact weekly pin (17 releases in 11 weeks, our GPUI version becomes Kit's), `Root` in every window for dialogs and tooltips, ungated init of 19 modules, trial +5 MB resident and +11.5 MB binary at 0.8.1 (not re-measured), a single third-party republisher.
- Gain: no module is a plain `replace`. About 3 400 of 14 373 library lines could become `building-block` (input, select, slider, scrollbar, popover, tooltip, modal); net saving about 2 000 to 2 500 lines (my estimate), nothing in the windows. The rest stays `keep` (console table and virtual list do not fit Kit's fixed-row table and list).
- Real extras: selectable rendered text, AT actions on sliders, message scroller with jump pill, context and native menus, a data-driven settings page builder.
- Licences: all Kit crates Apache-2.0, Lucide ISC, gpui-pre Apache-2.0 by audit; the 0.8.1 trial found no copyleft. Not re-checked for 0.11 (needs cargo metadata).
- Effort: spike S (gpui-pre build check, `gpui-base`-only measurement, 6 render tests: settings page, select, single-line input, scrollbar, tail list, modal via Root); adopting component by component M each.
- Open: is selectable rendered text wanted; is a third-party gpui-pre acceptable; is a launcher memory tax acceptable (only if `gpui-base` alone adds under about 1 MB).

Full report: [GPUI Kit review 2026-11-24](_assets/01M8755BN0R3VYJ618CV5EC59G-weigh-gpui-kit-on-gpui-pre-against-our-own-ui-components/kit-review-2026-11-24.md)

## Decisions

- 2026-11-24, Jakob: selectable rendered text is a nice-to-have, not a reason to switch. With Kit at about 2 % of the code he agrees not to adopt it if the numbers hold; whether to close this todo is open (asqr 01M8797GMDR7XCYRGBMVE8P741).

## Relations

- Part of: [Review the rewrite architecture and code size before further refactors](01M8754RVYE3EX51NTATDNVMB7-review-the-rewrite-architecture-and-code-size-before-further-refactors.md)
