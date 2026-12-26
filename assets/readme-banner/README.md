# README banner

This folder holds the banner at the top of the repository's README: six
Snappys around a campfire at night. The fire lights the name, and its
sparks rise past it. You'll end up here when you want other Snappys in
the picture or change its words.

## Files

| Path | What |
|---|---|
| `readme-banner.webp` | The banner, 2048 × 870 with transparent corners. Rendered from `readme-banner.html`. |
| `readme-banner.html` | The layout, 1600 × 680. It takes everything else from its neighbours in `assets/`. |

The night and the campfire are the picture behind the DMG window
(`dmg-background/model-output.png`), the Snappys come from `mascot/`, and
the Inter typeface comes from `showcase/`. After a change to one of these,
render the banner again.

The Snappys are the `crowd` list in the HTML. To add one, copy its
`ground_anchor` from `assets/mascot/mascots.json` into `anchor`, so it
stands on its feet.

## Rebuilding

    just readme-banner

The recipe needs ImageMagick and a Chromium-based browser. It looks for
Chromium and Google Chrome; set `CHROMIUM` to use another one. Look at
the new picture and commit it together with your change.
