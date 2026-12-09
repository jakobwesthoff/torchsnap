---
title: "Mark public holidays in the calendar gadget"
kind: feature
component: gadgets
status: needs-discussion
horizon: someday
origin: discussion
tags: [ux, dependencies]
---
# Mark public holidays in the calendar gadget

Phase 2 of the calendar gadget: mark public holidays in the month grid,
for Germany per Bundesland at least, perhaps for other countries. On
2026-12-09 two research passes collected where such data comes from and
which sources could be used. Jakob read the summary and parked the
matter undecided ("Wir gucken uns das später mal irgendwann für das
Calendar-Gadget vielleicht an"). Nothing below is decided; the
recommendations are the lead's.

## Where holiday data comes from

- **Law.** Each Land has its own Feiertagsgesetz. Neither the federal
  government nor the Länder publish a machine-readable feed.
- **Maintained open-source collections**, which is where almost every
  library gets its rules. Python `holidays` (vacanza) cites all 16
  Land statutes in its `germany.py`.
- **Wikipedia.** `date-holidays` (npm) copies from there, so its data is
  CC-BY-SA.
- **Commercial.** Google Calendar's holidays come from timeanddate.com.
  Neither those, Google's ICS feeds nor Outlook's `.hol` files may be
  redistributed.
- **No holidays at all:** Unicode CLDR (so ICU and ICU4X), Wikidata (no
  usable dataset found).

Almost all holidays are computable: fixed days, Easter, and the days
that hang on Easter. Most sources are therefore rules, not tables.

## Sources

Code licence / data licence, checked for the exact version on
2026-12-09.

| Source | Kind | Licence | Coverage | Upkeep | Size in the gadget |
|---|---|---|---|---|---|
| `holiday_de` 0.1.2 | Rust rules | Apache-2.0 AND MIT | DE, 16 Länder from 1995, rule changes by year (Frauentag Berlin from 2019, MV from 2023), German names only | one author, last release 2024-12, 497 lines | +29 KB incl. chrono |
| `feiertage` 0.2.0 | Rust rules | MPL-2.0 | DE without year rules | 2 releases | +17 KB |
| `holidays-rs` 0.8.1 | Rust rules | Apache-2.0 | about 100 countries, national only | new in 2026-10 | not measured |
| Python `holidays` 0.110 | table we would generate | MIT / MIT | 250 countries with subdivisions, DE Länder, school holidays | very active, release 2026-12-01 | DE 2000 to 2050: 70 KB (Länder as diff) to 328 KB raw |
| Jollyday 2.25.0 (Java) | table we would generate | Apache-2.0 / Apache-2.0 | over 230 countries, DE Länder with `validFrom`, names in 8 languages | release 2026-12-08 | XML 1.8 MB in all |
| `date-holidays` 4.0.1 (npm) | table | ISC / CC-BY-SA-4.0 | 254 files, DE names de and en | active | 1.4 MB YAML |
| OpenHolidays | network API or CSV | AGPL-3.0 server / ODbL 1.0 | 36 countries, mostly Europe, school holidays | data last changed 2026-04 | 0 or 304 KB (DE) |
| Nager.Date | network API | repo MIT, the package needs a sponsor key, API terms not read | over 200 countries, subdivisions, English names | active | 0 |

CC-BY-SA and ODbL are share-alike: what we derive from them would carry
the same licence, which needs Jakob's decision per CLAUDE.md. Both add
nothing that Python `holidays` or Jollyday lack under MIT or Apache.

## Ways to cover more than Germany

- **A, a Rust crate:** only `holidays-rs`, young, one maintainer,
  national only, so no use for German Länder.
- **B, a table generated from Python `holidays`:** a small pinned Python
  script writes one file per country, a test checks the committed table
  against a fresh run. Clean licence, all subdivisions, school holidays
  later as a switch. Costs a generator in the repository and a yearly
  regenerate, review and release, because the year window must move.
  German names exist for 8 of 250 countries only.
- **C, a network API (Nager, OpenHolidays):** always current, 0 KB, but
  needs `permissions.http` (ADR 0020), a cache and offline behaviour,
  and sends IP, country and year to a third party. It goes against
  Jakob's "nicht mit dem System reden".

## Lead's recommendation (not decided)

- Germany only, with `holiday_de` and about 20 English names of our own.
  Least work, computes every year, no yearly chore. If the crate goes
  stale, its 497 lines can be taken over.
- International only when someone needs another country, then route B;
  swapping `holiday_de` for the table changes one data function.
- Exclude share-alike data.

## Open questions

- Germany only or more countries, and which source.
- Where the Bundesland is chosen (a gadget setting, presumably).
- How holidays show in the grid (the round 1 prototype drew them red
  with a dot and listed their names under the grid; Jakob dropped the
  names line for phase 1).

## Relations

- Depends on: [Add a calendar gadget that shows a month behind the prefix cal](01M9DSGJRX9CZF0TCK32T7NER1-add-a-calendar-gadget-that-shows-a-month-behind-the-prefix-cal.md)

## Revisit when

The calendar gadget has shipped and someone asks for holidays.
