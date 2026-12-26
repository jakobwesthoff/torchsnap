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

From the repository's root, with a Chromium-based browser and ImageMagick:

    chromium --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1.28 \
        --default-background-color=00000000 --window-size=1600,900 --virtual-time-budget=5000 \
        --allow-file-access-from-files --screenshot=/tmp/readme-banner.png \
        "file://$PWD/assets/readme-banner/readme-banner.html"
    magick /tmp/readme-banner.png -crop 2048x870+0+0 +repage -quality 92 \
        -define webp:method=6 -define webp:alpha-quality=100 assets/readme-banner/readme-banner.webp

Leave `--disable-gpu` in place. Without it, Chromium left out parts of the
picture in our tries.
