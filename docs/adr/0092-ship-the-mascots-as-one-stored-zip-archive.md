# 92. Ship the mascots as one stored zip archive

Date: 2026-11-16

## Status

Accepted

Amends [76. Embed Inter and the Heroicons and resolve shipped files by name](0076-embed-inter-and-the-heroicons-and-resolve-shipped-files-by-name.md)

Amends [81. Keep the mascot set in assets/mascot](0081-keep-the-mascot-set-in-assets-mascot.md)

## Context

The bundle held the mascot set as 1878 WebP files in `mascot/images/`
and three data files in `mascot/derived/`. On macOS every file of a
bundle is part of its code seal. Installers and AppImages for later
Linux and Windows builds handle thousands of files poorly, and a set
that ships as one file could later be updated apart from the app.

## Decision

The bundle carries the mascot set as one file, `Contents/Resources/mascots.pack`.

- The pack is a zip. Its entries are stored, not compressed, because the
  WebP files are compressed already. Entry names are the file names of
  `assets/mascot/`: the `snappy-*.webp` images, `mascots.json`,
  `mascot-groups.json` and `timezone-coordinates.json`. Gadgets, licences
  and icons stay as they are, and `occasions.json` stays compiled into the
  binary.
- `tools/build-mascot-pack` writes the pack with the standard library's
  `zipfile`. Entries are sorted by name and carry the zip epoch as their
  date and one fixed set of attributes, so equal sources give equal bytes.
  `just stage-mascot-pack` runs it into `target/mascot/mascots.pack`, and
  `just bundle` and `just bundle-smoke` run that recipe before
  `tools/bundle-app` copies the pack into the bundle.
- The pack is a build output and is not tracked. ADR 61 tracks outputs of
  tools the repository does not pin, as a guideline decided per case. This
  output is a function of tracked files alone, and a test builds it twice
  from sources with different file times and compares the bytes.
- `torchsnap_platform::MascotStore` reads the mascot files by name from a
  pack or from a directory. It maps a pack into memory with `memmap2`,
  reads the zip's central directory once with the `zip` crate and keeps
  each entry's byte range, so a read is a slice of the map and only the
  pages of the images shown are loaded. It refuses a pack with a
  compressed entry when opening it.
- `ResourceName::Mascots` replaces `MascotImages` and `MascotDerived`. Its
  bundle path is `mascots.pack`. Its checkout path is `assets/mascot`, a
  directory, which debug builds and tests open with the same
  `MascotStore` without building a pack.
- `packaging/macos/required-resources.txt` lists `mascots.pack` instead of
  the four mascot paths. `tools/verify-bundle` also opens the pack and
  fails unless every entry is stored, the three data files are present
  and the image entries are exactly the three sizes (96, 192, 384) of
  every variant in `mascots.json`.
- GPUI receives the decoded RGBA frame as before; the app decodes the WebP
  bytes the store returns.

Changes to ADR 76: `ResourceName` has the names `Mascots` and `Gadgets`,
and the bundle paths `mascot/images` and `mascot/derived` are gone. The
app reads `mascots.json`, `mascot-groups.json` and
`timezone-coordinates.json`, and the WebP files, through the store.

Changes to ADR 81: the mascot files sit in `assets/mascot/` as before, and
`packaging/macos/resources.manifest` copies the built pack instead of the
WebP and data files.

## Consequences

- `zip` and `memmap2` are dependencies of `torchsnap-platform`. Both were
  in `Cargo.lock` already (zip 9.6.0, MIT; memmap2 0.9.12, MIT OR
  Apache-2.0); no package was added to the lock.
