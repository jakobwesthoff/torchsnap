# 27. Deliver the mascot set from torchsnap-mascot, keep it in assets/mascot, ship it as a stored zip and draw the mascot when the launcher opens

Date: 2026-09-29

## Status

Accepted

Amends [14. Embed the fonts and the Heroicons, resolve shipped files by name and let gadgets name icons the host resolves](0014-embed-the-fonts-and-the-heroicons-resolve-shipped-files-by-name-and-let-gadgets-name-icons-the-host-resolves.md)

Amended by [28. Describe mascot groups and occasions in the mascot data and pick the mascot by character in two layers](0028-describe-mascot-groups-and-occasions-in-the-mascot-data-and-pick-the-mascot-by-character-in-two-layers.md): a draw picks an occasion or the all-year pool first, then a character, then one of its variants.

Amended by [29. Ship the app icon as an Icon Composer asset catalog](0029-ship-the-app-icon-as-an-icon-composer-asset-catalog.md): the bundle also gets the app icon, an asset catalog compiled from a candidate in `assets/app-icon/`.

## Context

The mascot set is made and changed in the torchsnap-mascot repository, which
exports it. A fresh checkout of this repository builds without that
repository.

A bundle that holds the mascot set as 1878 WebP files and three data files
has every one of them in its code seal on macOS, and installers and AppImages
for Linux and Windows handle thousands of files poorly.

## Decision

The mascot set is made and changed in torchsnap-mascot, and a hand edit of
its files here is overwritten by the next export. Per mascot the data holds
`alt`, `nsfw`, `character`, `group`, `occasions`, `ground_anchor` (the `x` and
`y` of the point where the figure stands, as fractions of the image) and
`box_left`. `place` in `crates/torchsnap-app/src/windows/launcher/parts/mascot.rs`
puts the ground anchor on a feet line below the card's top edge: on the card's
centre in centre mode, and in sidekick mode as a mirrored figure at an inset
of 48 points from the card's right edge. A sidekick whose mirrored visible
figure would pass the card's right edge moves left until that edge (`box_left`)
sits on the card edge. A missing anchor counts as bottom centre.

The mascot set lives in `assets/mascot/`:

- `snappy-*.webp`, `mascots.json` and `mascot-groups.json` are exported
  there by torchsnap-mascot (`tools/export.py`, whose default layout is
  `assets`; `--layout legacy` writes the former places). They stay
  tracked and are never edited by hand. The default prevents a mascot
  export from recreating `public/` and `src/` in a checkout.
- `occasions.json` sits there too and is compiled into the binary.
- `timezone-coordinates.json` sits there as well. It is not exported:
  `just asset-timezone-data` generates it locally from the system's
  `zone.tab`.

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
  `packaging/macos/resources.manifest` copies the built pack.
- The pack is a build output and is not tracked. ADR 30 tracks outputs of
  tools the repository does not pin, as a guideline decided per case. This
  output is a function of tracked files alone, and a test builds it twice
  from sources with different file times and compares the bytes.
- `torchsnap_platform::MascotStore` reads the mascot files by name from a
  pack or from a directory. It maps a pack into memory with `memmap2`,
  reads the zip's central directory once with the `zip` crate and keeps
  each entry's byte range, so a read is a slice of the map and only the
  pages of the images shown are loaded. It refuses a pack with a
  compressed entry when opening it.
- `ResourceName::Mascots` has the bundle path `mascots.pack` and the
  checkout path `assets/mascot`, a directory, which debug builds and tests
  open with the same `MascotStore` without building a pack. The app reads
  `mascots.json`, `mascot-groups.json` and `timezone-coordinates.json`, and
  the WebP files, through the store, and decodes the WebP bytes the store
  returns. GPUI receives the decoded RGBA frame.
- `packaging/macos/required-resources.txt` lists `mascots.pack`.
  `tools/verify-bundle` also opens the pack and fails unless every entry is
  stored, the three data files are present and the image entries are
  exactly the three sizes (96, 192, 384) of every variant in
  `mascots.json`.

Each draw writes one debug record to the developer console, with the pool
and its share, the character, the variant, the conditions that held and the
recent list.

### The mascot is drawn and decoded when the launcher opens

A draw when the launcher is dismissed decodes its image before the next show and the occasion conditions are evaluated
at that moment. A launcher that stays hidden across an occasion's edge
(dusk on a full-moon day, midnight into December 20) then shows a draw
from the other side on its first launch after the edge. A pre-draw also
decodes for the screen under the cursor and needs a second check, with a
decode on the spot, when the window is placed on a screen of another
scale. A decode of the largest file (384 px) took at most 4.6 ms and 3.0
ms on the median over all 626 variants on an M4 Pro.

The launcher window draws its mascot and decodes it on the calling thread
when it is built, before its first frame, at the scale of the screen it
opens on. Without a screen the scale is 2. The time of opening decides
the occasions. Nothing is drawn at start.

The window owns the decoded image and drops it with itself, whichever way
it goes away: the fade-out, a forced close, a refused native show, GPUI
closing it. `LauncherSession` holds only the characters shown recently.
When the window is released, the character of its mascot is recorded in
the recent list if the variant was drawn with `random_mascots` on. A
hidden launcher holds no decoded mascot.

Every way of opening the launcher (hotkey, tray menu, control channel,
second launch) goes through the window registry, which calls
`WindowSpec::before_open` and builds the window. A launcher that fades
out and is shown again is replaced by a new window, which draws its mascot
anew under the current settings and for the screen it opens on. Hiding
records the character of the fading window at once, so that draw avoids it.

Changes of `mascot_mode`, `random_mascots` and `show_nsfw_mascots` apply at
once to the open launcher and decode on the calling thread. A mascot that
such a change replaces by a draw, or removes, was on screen and is
recorded first. While the launcher is hidden they change nothing, because
the next show reads the settings.

The draw's debug record carries `decode_ms`, the decode time in
milliseconds, so the cost shows in the developer console.

Rejected:

- Decoding in the background when the launcher shows: the launcher would
  open without its mascot and the mascot would pop in.
- Keeping the pre-draw and checking the occasions again at show: it needs
  a second path next to the pre-draw and the scale check, and the draw can
  still change in front of the user.
- Holding the image in the session and releasing it through a call at the
  end of the fade: every other way the window goes away leaves the image
  held.

## Consequences

- An occasion matches the time the launcher opens. One path replaces the
  pre-draw, the background decode and the scale check. Opening the
  launcher takes the decode time (a few milliseconds) before the window
  appears, and the hidden launcher holds no decoded image.
- One folder holds the whole mascot set and its data.
- `zip` and `memmap2` are dependencies of `torchsnap-platform`. Both were
  in `Cargo.lock` already (zip 9.6.0, MIT; memmap2 0.9.12, MIT OR
  Apache-2.0); no package was added to the lock.
