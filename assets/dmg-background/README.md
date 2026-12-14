# DMG background

This folder holds the picture behind the two icons in Torchsnap's DMG
window: a winter night with an aurora over a snowfield and a campfire
between the icons. An image model drew it, and nothing in the repository
can draw it again. So the folder keeps the picture as the model returned
it, the inputs it was made from, and the TIFF the DMG uses. You'll end up
here when you change the DMG window's picture or its layout.

## The window the picture fills

The DMG window is 640 × 500 points (`window_rect` in
`packaging/macos/dmg-settings.py`). Finder's title bar takes the top 32
points, and the picture fills the content below it, 640 × 468, at one
image pixel per point. The TIFF holds the picture twice, at 1x and at 2x,
and Finder picks the one that fits the display.

The app and the Applications folder are centred at (150, 250) and
(490, 250) in the content's coordinates. Finder writes their labels in
black, 84 points below the icon centres, so the picture is light snow
there. When a user turns on Finder's path bar, it covers a strip at the
bottom of the picture.

dmgbuild writes the window and the icon positions straight into the
image's `.DS_Store`, so building the DMG needs no Finder and no screen.

## What the folder holds

`dmg-background.tiff` is the background as the DMG uses it, and
`tools/build-dmg` takes it by default. It holds a 1x image (640 × 468)
and a 2x image (1280 × 936) of the window's content.

`model-output.png` is the model's picture at 1536 × 1024, as the model
returned it. The TIFF is made from it.

`inputs/` holds what the model was given: `scene.svg`, the night sky,
aurora and snowfield to draw into, and `campfire-draft.png`, a campfire
draft at 1024 × 1024 with a transparent background. The prompts of the
picture and of the draft are next to them, in `prompt-picture.txt` and
`prompt-campfire-draft.txt`.

## Rebuilding the TIFF

`just dmg-background` writes `inputs/scene.svg` and
`dmg-background.tiff`. It runs on macOS only, because the TIFF step needs
`sips` and `tiffutil`:

```sh
just dmg-background
```

The TIFF step scales `model-output.png` to 1404 × 936, keeps the middle
1280 × 936 for the 2x image, scales that to 640 × 468 for the 1x image,
and joins both with `tiffutil`. `sips` and `tiffutil` come with macOS, and
their output may differ between macOS versions. That's why the TIFF is
tracked: every DMG build uses the same file. After a rebuild, both files
go into the commit.

The scene stays the one the model was given. It was laid out for icons at
(170, 260) and (470, 260), where they stood when the picture was made,
and `tools/build-dmg-background` doesn't follow later moves of the icons.

## How the picture was made

The repository has no script that calls an image model. To make a new
picture, you repeat these steps by hand, and the same picture isn't
guaranteed.

The picture was made on 2026-10-02 with `gpt-image-2.5-sunburst` through
OpenAI's Images API, with quality `high` and PNG output.

1. The campfire draft is a generation from
   `inputs/prompt-campfire-draft.txt`, 1024 × 1024, with a transparent
   background. It was picked from four drafts.
2. The scene is `inputs/scene.svg` rendered with `rsvg-convert` at
   1680 × 1336 and cropped to its middle 1280 × 936, since the scene
   reaches 100 points past the window on each side. The model draws on a 3:2 canvas, so the render
   was widened to 1404 × 936 by stretching its outermost column 62 px out
   on each side, and scaled to 1536 × 1024.
3. The picture is an edit with the scene and the campfire draft as the
   two input images and `inputs/prompt-picture.txt` as the prompt, at
   1536 × 1024 with an opaque background. Its result is
   `model-output.png`.

The prompt names the icons' places of that time in the model's
1536 × 1024 frame. The TIFF step undoes the widening of step 2.

## Tests

`just test-tools` runs the tests of `tools/build-dmg-background`. The
tests of the TIFF step need `sips` and `tiffutil`, so they're skipped
outside macOS.
