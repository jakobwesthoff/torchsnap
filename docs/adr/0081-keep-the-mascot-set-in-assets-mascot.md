# 81. Keep the mascot set in assets/mascot

Date: 2026-11-16

## Status

Accepted

Amends [57. Deliver the mascot set from the torchsnap-mascot repository](0057-deliver-the-mascot-set-from-the-torchsnap-mascot-repository.md)

Amends [58. Describe mascot groups and occasions in the mascot data](0058-describe-mascot-groups-and-occasions-in-the-mascot-data.md)

Amends [59. Pick the mascot by character in two layers](0059-pick-the-mascot-by-character-in-two-layers.md)

Amended by [92. Ship the mascots as one stored zip archive](0092-ship-the-mascots-as-one-stored-zip-archive.md)

## Context

The mascot WebP files lived in `public/images/mascot/` and the data files
in `src/derived/`, the places the React frontend read. The GPUI app has
neither `public/` nor `src/`. Until the React code was deleted, the GPUI
launcher and the resources manifest read the old places through one pair
of path constants.

## Decision

The mascot set lives in `assets/mascot/`:

- `snappy-*.webp`, `mascots.json` and `mascot-groups.json` are exported
  there by torchsnap-mascot (`tools/export.py`, whose default layout is
  now `assets`; `--layout legacy` writes the former places). They stay
  tracked and are never edited by hand.
- `occasions.json` sits there too and is compiled into the binary.
- `timezone-coordinates.json` sits there as well. It is not exported:
  `just asset-timezone-data` generates it locally from the system's
  `zone.tab`.
- `ResourceName::checkout_path` returns `assets/mascot` for the images and
  for the data. The bundle paths `mascot/images` and `mascot/derived`
  stay, so `packaging/macos/required-resources.txt` and the bundle
  check do not change. `packaging/macos/resources.manifest` copies the
  WebP files and the three data files from `assets/mascot/`.

The debug panel that ADR 59 describes for `tauri dev` builds is not
ported to the GPUI app. Each draw writes one debug record to the
developer console instead, with the pool and its share, the character,
the variant, the conditions that held and the recent list.

## Consequences

- One folder holds the whole mascot set and its data.
- `src/derived/` and its README are gone. The README's statement that
  the time-zone file is tracked because its source is a system file
  moves into `README.md` and `CLAUDE.md`.
- Running the mascot export with the old default would recreate
  `public/` and `src/` in a checkout; the default is flipped to prevent
  that.
