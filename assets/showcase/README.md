# Showcase picture

A picture of Torchsnap for project listings such as awesome-gpui: three
launcher windows, each with a costume of Snappy on it, beside the
torchsnap.app slogan. 1640 × 1000.

## Files

| Path | What |
|---|---|
| `showcase.png` | The picture. Rendered from `showcase.html`. |
| `showcase.html` | The picture's layout. It places the window renders and takes the plain Snappy from `assets/mascot/`. |
| `windows/app-launcher.png` | The app search for `app`, with the torch bearer. Gallery scene `showcase-app-launcher`. |
| `windows/dictionary.png` | The Dictionary for `dict werwolf`, with the werewolf. Gallery scene `showcase-dictionary`. |
| `windows/emoji-picker.png` | The Emoji Picker for `:happy`, with the dinosaur. Gallery scene `showcase-emoji-picker`. |
| `Inter-Variable.woff2` | The Inter typeface, the same file torchsnap-web serves. |
| `Inter-LICENSE.txt` | Inter's licence, the SIL Open Font License 1.1. |

## Rebuilding

The windows are rendered on macOS, so the emoji are Apple Color Emoji.
Every emoji the `:happy` search shows has a glyph there on macOS 27.0.1;
another search can hit emoji the system font lacks, which show as a box
with a question mark.

1. On the Mac, render the three scenes into a folder of your choice:

       just stage-bundled-gadgets
       TORCHSNAP_DOCS_GALLERY_DIR=/tmp/showcase tools/nextest run -p torchsnap-app \
           --run-ignored only -E 'test(docs_gallery_showcase)'

2. Copy the dark pictures over the files in `windows/`:
   `showcase-dictionary-dark.png`, `showcase-emoji-picker-dark.png` and
   `site/showcase-app-launcher-dark.png`.
3. If a window's height changed, adjust its `top` in `showcase.html`.
   Its comment says how the value is computed.
4. Render `showcase.html` with a Chromium-based browser at a window of
   1640 × 1000, device scale 1, and write the screenshot to
   `showcase.png`:

       chromium --headless=new --hide-scrollbars --force-device-scale-factor=1 \
           --window-size=1640,1000 --virtual-time-budget=5000 --allow-file-access-from-files \
           --screenshot="$PWD/assets/showcase/showcase.png" \
           "file://$PWD/assets/showcase/showcase.html"

5. Optimise the PNGs losslessly: `oxipng -o 4 --strip safe`.
