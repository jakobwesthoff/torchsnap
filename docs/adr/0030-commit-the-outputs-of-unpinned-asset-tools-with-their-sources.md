# 30. Commit the outputs of unpinned asset tools with their sources

Date: 2026-10-02

## Status

Accepted

Amended by [24. Assemble, sign, notarize and package the macOS release as one Apple silicon DMG and publish releases locally](0024-assemble-sign-notarize-and-package-the-macos-release-as-one-apple-silicon-dmg-and-publish-releases-locally.md): `tools/build-dmg` puts the committed TIFF into the image with dmgbuild, which is pinned and scripts no Finder.

## Context

The repository pins some tools (`Cargo.lock`) and not others (macOS built-ins,
Xcode, Homebrew tools, image models). The output of an unpinned tool can change
with the machine that runs it. An image model is no tool a script can call
without an API key and money.

## Decision

As a guideline, outputs of tools whose version the repository pins
(`Cargo.lock`) are built during the build and not committed. Outputs of tools
it does not pin are committed together with their sources. It is not a strict
rule: each case is decided with logic and pragmatism.

The app icon stays as ADR 29 has it: the candidates and `compiled/` are
tracked.

The DMG background lives in `assets/dmg-background/`, next to
`assets/app-icon/`:

- a README with the picture's provenance: model, date, prompts, inputs and the
  steps from the model's image to the TIFF;
- the model's raw image (1536 x 1024);
- `inputs/` with the vector scene, the campfire draft and both prompts;
- the TIFF with a 1x (640 x 468) and a 2x (1280 x 936) image, committed as
  `tiffutil` writes it (LZW with predictor);
- a generator script, `tools/build-dmg-background`, for the scene and the TIFF.

The repository has no script that calls the image model: none that reads an
OpenAI key or spends money. The README documents the model, the prompts and
the inputs instead.

The DMG window is 640 x 500 points, with the app at (150, 250) and the
Applications folder at (490, 250), and `tools/build-dmg` uses the committed
TIFF as its background (ADR 24). The other picture candidates are not kept in
the repository.

## Consequences

Every DMG build uses the committed TIFF, whatever the macOS version of the
machine that builds it.

Changing the DMG background means a new picture, a new TIFF from the generator
script, and a commit of both. The model's image is kept as the model returned
it, and its README is the record of how it was made.
