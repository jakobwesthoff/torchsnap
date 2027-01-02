# App icon

This folder holds the candidates for Torchsnap's app icon, all made from
the Snappy emblem (`assets/snappy-emblem-feathered.svg`), and the compiled
icon that the macOS bundle ships. `aurora-rise` is the app icon. The other
candidates stay here as options. You'll end up here when you change the
app icon or one of the candidates.

## The candidates

Each preview shows a candidate in the six appearances of macOS 26, as
Icon Composer's renderer `ictool` draws them: Default, ClearLight and
TintedLight on a light desktop above, Dark, ClearDark and TintedDark on a
dark one below.

| Candidate | Preview |
|---|---|
| `aurora`: the colour owl under teal and violet aurora ribbons on a night sky with stars | ![aurora](previews/aurora.webp) |
| `ink`: the owl in one navy ink on white, and in dark appearance its negative, pale ink on navy | ![ink](previews/ink.webp) |
| `aurora-rise`, the app icon: the colour owl rising over the bottom edge under the aurora | ![aurora-rise](previews/aurora-rise.webp) |
| `aurora-ember`: `aurora` on a warm night, deep brown to rust, with orange and gold ribbons | ![aurora-ember](previews/aurora-ember.webp) |
| `aurora-rise-ember`: `aurora-rise` on that warm night | ![aurora-rise-ember](previews/aurora-rise-ember.webp) |
| `aurora-rise-dusk`: `aurora-rise` from indigo to the accent orange at the horizon, with gold and orange ribbons | ![aurora-rise-dusk](previews/aurora-rise-dusk.webp) |

The warm skies use Torchsnap's accent oranges (`#f97316`, `#fb923c`,
`#ea580c`) and the emblem's gold (`#fdcc33`).

The clear and tinted appearances draw the picture from its brightness,
where the colour owl's dark head turns into a grey shadow. So every
candidate shows the negative owl there. `aurora` and `aurora-ember` also
dim their sky to 35 % in those appearances, while the `aurora-rise`
candidates keep theirs.

## How a candidate is built

Two tools build everything in this folder. `tools/flatten-emblem` writes
the emblem in two forms: `snappy-emblem-stacked.svg` keeps every shape
whole, back to front, and is the source of the colour owl.
`snappy-emblem-flat.svg` keeps one path per colour with no overlaps, and
is the source of the one-ink and the negative owl, which recolour each
tone with an opacity.

`tools/build-app-icons` then builds each candidate from those two forms.
A candidate is an Icon Composer document, `<candidate>/<candidate>.icon/`,
with a gradient background, a sky layer of stars and aurora ribbons, and
the owl on top. Next to it, the tool writes the whole icon as one square
SVG (`<candidate>/<candidate>.svg`), the sky's source (`sky.svg`) and the
preview. The sky layer is a PNG rendered from `sky.svg`, since Icon
Composer ignores SVG filters and the ribbons are blurred with one.

Apart from this README, every file here is generated. A rebuild
overwrites them, edits made in Icon Composer included, so change the
tools rather than the files.

## Changing a candidate

The candidates are defined in `candidates()` in `tools/build-app-icons`.
To change one or add one, edit it there and rebuild them all:

```sh
just app-icon-candidates
```

The rebuild needs a few tools besides Python:

- `uv`, which installs the Python packages of `tools/flatten-emblem` on
  the fly;
- `rsvg-convert` from librsvg, for the sky layers;
- Xcode with Icon Composer, for `ictool`. The tool looks for it inside
  Icon Composer's app bundle, and the `ICTOOL` environment variable points
  it at another copy;
- ImageMagick (`magick`), which puts the previews together.

`tools/build-app-icons --no-raster` writes only the vector files and
`icon.json`, without the sky layers and the previews. It needs none of
the last three.

## Changing the app icon

`app_icon` in `just/assets.just` names the candidate that is the app
icon. After you switch it, or change the candidate it names, compile it:

```sh
just app-icon-compile
```

The recipe needs Xcode for `actool` and `ictool`, ImageMagick and
`oxipng`. It rewrites `compiled/`, which goes into the same commit. The
bundle takes `compiled/` as it is, so a build of Torchsnap never runs
`actool` or `ictool`.

`compiled/` holds three files. `Assets.car` and `AppIcon.icns` come from
`actool`: macOS draws the icon from the asset catalog in every
appearance, and the `.icns` is the fallback. `app-icon-1024.png` is the
Default appearance, which `just asset-document-icon` draws the icon of
`.torchsnap` files from. `packaging/macos/resources.manifest` puts the
first two into the bundle, and `packaging/macos/Info.plist.in` names
them.

The icon of `.torchsnap` files carries the app icon. After a compile, draw
it again and commit `assets/document-icon/` too:

```sh
just asset-document-icon
```

The Linux icon comes from the same candidate, from its full-bleed SVG.
After you switch `app_icon` or change that SVG, rebuild it as well:

```sh
just app-icon-linux
```

The recipe needs `rsvg-convert` and rewrites `packaging/linux/icons/`,
which also goes into the commit. A test of the tools checks that the
tracked SVG there is what the tool makes of the candidate `app_icon`
names, so `just test-tools` fails when the two drift apart.

## Tests

`just test-tools` covers `tools/build-app-icons` with the Python standard
library alone and skips the tests of `tools/flatten-emblem`, which need
skia-pathops and fonttools. `just test-tools-all` runs them too.

## Further reading

- The comments in `tools/flatten-emblem` and `tools/build-app-icons`
  explain the two owl forms, how a candidate's layers are put together
  and how the sketch coordinates scale to Icon Composer's canvas.
