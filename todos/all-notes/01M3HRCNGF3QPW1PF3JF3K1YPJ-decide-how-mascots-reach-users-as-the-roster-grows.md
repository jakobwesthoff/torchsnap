---
title: "Decide how mascots reach users as the roster grows"
kind: investigation
component: project
status: needs-discussion
impact: low
tags: [performance]
---
# Decide how mascots reach users as the roster grows

The app bundles every mascot, so the bundle and the update archive grow with the roster. Mascots were about 38% of the 0.13.0 update archive, and 500 more mascots would push that to about 69%. Nothing is decided. The options below are candidates for discussion, and staying with the full app bundle as it is today is one of them. The numbers under "Numbers (Tauri build)" and "Build time and binary size (Tauri build)" were measured on the Tauri build and are kept as history; the GPUI app has not been measured.

## Numbers (Tauri build)

Since ADR 0027 the app ships hundreds of mascots. On 2026-10-21 `public/images/mascot/` (now `assets/mascot/`) held 626 mascots: 1878 WebPs, 38.5 MiB. Per mascot mean 62.9 KiB, median 61.4 KiB, range 33.4 to 103.5 KiB; the 384 px file is 41.4 KiB of that, the 96 px file 6.0 KiB. The roster peaked at 662 mascots; later mascot commits removed some (for example `82df0c9c` and `75ff0eec`). The numbers below were measured with the 189 mascots before ADR 0027.

- Bundled cost per mascot (96 + 192 + 384 px WebP): mean 55.2 KiB, median 54.8 KiB, range 33.2 to 81.1 KiB. The 384 px file is 37.1 KiB of that, the 96 px file 5.0 KiB.
- All 189 mascots: 10.2 MiB in `public/images/mascot/`. Brotli, which Tauri applied to embedded assets, saved 0.5% on them.
- Release 0.13.0: `Torchsnap.app.tar.gz` 28.0 MB, `Torchsnap.dmg` 28.2 MB. Mascots are about 38% of the update archive.
- 500 more mascots add about 27 MiB. The archive would grow to about 56 MB, with mascots about 69% of it.
- `tauri-plugin-updater` downloaded the whole `.app.tar.gz` and replaced the app (ADR 0025), so every update carried every mascot.

## Build time and binary size (Tauri build)

Measured on 2026-09-27 on an Apple M1 (8 cores) with `hyperfine`, release profile, `tauri build --no-bundle` with `beforeBuildCommand` emptied. The 500 extra mascots were copies of existing WebPs with 32 random bytes appended, so each has its own content hash.

| Step | 189 mascots | 689 mascots |
|---|---|---|
| `vite build` | 1.02 s | 1.45 s |
| App crate compile, codegen asset cache warm | 53.0 s ± 1.4 | 57.2 s ± 1.8 |
| App crate compile, codegen asset cache cold | 55.7 s ± 2.8 | 62.4 s ± 0.0 |
| `target/release/torchsnap` | 46.3 MB | 74.9 MB |

- `tauri-codegen` 2.6.3 brotli-compressed every `dist/` file at quality 9 in release and cached the result in the app crate's `OUT_DIR` under the content hash (`embedded_assets.rs`). "Cold" deleted that cache before the build, as in a clean target directory. "Warm" only touched `src-tauri/src/lib.rs`.
- About 50 s of each compile was `torchsnap_lib` itself. The 500 extra mascots added 4.2 s warm and 6.8 s cold.
- The binary grew by 28.6 MB, about the size of the added WebPs.
- Not measured: the bundle step (`.app`, DMG, `.app.tar.gz`).

## What the GPUI build does differently

- The mascot set is in `assets/mascot/`: 1878 WebPs, `mascots.json`, `mascot-groups.json`, `occasions.json` and `timezone-coordinates.json` (ADR 0027). The WebP count is the one of 2026-10-21 and still holds (counted again 2026-11-20; the directory is 43 MB).
- No mascot is embedded in the binary, so no brotli step and no growth of the binary with the roster. Since ADR 0027 the bundle carries the set as one stored (uncompressed) zip, `Contents/Resources/mascots.pack`: `tools/build-mascot-pack` writes it from `assets/mascot/` with sorted entries and fixed dates, `just stage-mascot-pack` puts it at `target/mascot/mascots.pack`, and `packaging/macos/resources.manifest` copies it into the bundle. `occasions.json` is compiled into the binary and stays out of the pack. ADR 0027 names a pack that "could later be updated apart from the app" as one reason for the single file, which is the mechanism the packs option below would build on.
- The app picks the smallest of the three sizes (96, 192, 384 px) that covers the pixels it needs (`FILE_SIZES` in `crates/torchsnap-app/src/windows/launcher/parts/mascot.rs`), so the largest logical size of 192 px uses the 384 px file on a Retina display. It decodes the WebP with the `image` crate.
- The draw's pools are built from the data (ADR 0028): `mascots.json`, the groups' `seasonal` flag from `mascot-groups.json`, and `occasions.json`.
- Updates go through the own client of ADR 0025, which installs the same `Torchsnap.app.tar.gz` of the feed. Every update still carries every mascot.

## Options

### Stay with the full bundle

No change. Size grows linearly with the roster.

### Keep bundling, shrink the files

- Drop the 96 px size: saves about 3.7 MiB with 626 mascots. 1x displays would downscale the 192 px file in sidekick mode.
- Quality sweep on the 384 px files (`cwebp -q 90 -alpha_q 100` in torchsnap-mascot's `tools/webp.sh`). Not yet measured which settings stay visually clean.
- AVIF instead of WebP. Not yet measured. The app decodes through the `image` crate, so AVIF needs a decoder there; not checked.

### Mascot packs downloaded separately

- Bundle a core set, download the rest into the app data directory and read it from there instead of from `Contents/Resources`. The app already reads the set from one pack file (ADR 0027), so a downloaded pack can take the same format.
- Packs are versioned apart from the app: a new mascot needs no app release, and an app update carries no mascots.
- A pack would carry the entries of `mascots.json` for its mascots (alt, nsfw, character, group, occasions, ground_anchor, box_left) and the groups they name.
- Needs signing and verification, hosting, and a defined first run without network.

### Delta updates

The own updater of ADR 0025 downloads the whole archive. Delta updates would mean extending it.

## Open questions

- The roster grew from 189 to a peak of 662 and stands at 626. Is more growth planned?
- With packs: which mascots belong to the core set, whether the app must work fully offline with only that set, and whether the rest downloads automatically or on opt-in.
