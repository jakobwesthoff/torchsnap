---
title: "Cut AGENTS.md down to rules and leave descriptions to the documents that hold them"
kind: docs
component: project
status: needs-discussion
origin: review
tags: [cleanup, simplification]
---
# Cut AGENTS.md down to rules and leave descriptions to the documents that hold them

From the cleanup review of 2026-12-26, found by one reviewer. AGENTS.md has 249 lines and every session reads all of them. The sections "Mascots", "App icon", "Asset files" and "Releases and signing" mostly describe how things work, which other documents do as well. The copies have drifted apart. Compared text by text.

## Changes a rule

AGENTS.md, the four sections named above. "Mascots" has 28 lines, "Releases and signing" 66.

- **What they wanted.** An agent should know the setup without opening another file.
- **What it costs today.** The release section speaks of one DMG and leaves out the Linux files and a step of the release order. The lines that prevent damage (never read the updater key, change nothing between `release-build` and `release-publish`) stand among descriptions of file layouts.
- **Why change it.** Somebody who makes a release has to open `docs/releasing.md` anyway, and everybody else needs only the few prohibitions.
- **What would be lost.** An agent that never opens the linked document knows less. The recipes refuse most wrong orders themselves.
- **The new text**, in place of the four sections:

      ## Generated assets

      - The mascot set is made in the torchsnap-mascot repository. Never
        edit `assets/mascot/*.webp`, `mascots.json` or
        `mascot-groups.json` by hand; change them there and export again
        (ADR 0027, 0028).
      - A new mascot file type that the app reads must be added to
        `tools/build-mascot-pack` and to the pack check in
        `tools/verify-bundle`.
      - Never edit `assets/app-icon/compiled/` or the candidates' generated
        files by hand. After a change of the app icon, the DMG background
        or the README banner, follow the README in its folder under
        `assets/` and commit what the recipe writes.
      - Outputs of tools whose version the repository pins are built, not
        tracked. Outputs of unpinned tools are tracked with their sources.
        A guideline, decided per case (ADR 0030).
      - The repository has no script that calls an image model.
      - Provenance in tracked files carries dates only, no times of day.

      ## Releases

      Follow `docs/releasing.md`, "Making a release", step by step. On top
      of it:

      - Releases are made locally on the maintainer's Mac, never from CI.
        No signing secret goes to GitHub (ADR 0024).
      - Never print or read the updater key or its password
        (`TORCHSNAP_UPDATER_KEY_PATH` and `TORCHSNAP_UPDATER_KEY_PASSWORD`
        in `release.env`).
      - Run `release-build` with the sandbox disabled. Notarization and
        signing timestamps need Apple's servers.
      - From `release-build` until `release-publish` has finished, change
        nothing in the main checkout. Prepare other changes in a worktree.
      - Docs and website changes for unreleased work go to the `next`
        branch of torchsnap-docs or torchsnap-web, never to their `main`
        (torchsnap-docs ADR 0003, torchsnap-web ADR 0007).

That is about 70 lines less.

## Where the dropped facts are

| Dropped from AGENTS.md | Already in |
|---|---|
| mascot pack, pools, selection, placement, the time zone file | ADR 0027 and 0028 |
| choosing and compiling the app icon | `assets/app-icon/README.md` |
| bundle, signing, notarization, DMG, API copy, version, release files, order, update archive, `update-rehearsal`, `TORCHSNAP_UPDATE_INTERVAL` | `docs/releasing.md` |
| `packaging/macos/min-macos` | `docs/development.md`, "The minimum macOS version" |

One fact stands only in AGENTS.md. Move it into the row of `TORCHSNAP_UPDATE_FEED` in `docs/development.md`, "Environment variables":

    Start an installed app with `open --env TORCHSNAP_UPDATE_FEED=<url>`,
    since `launchctl setenv` does not reach apps opened from Finder.

## To decide

Take the text above, or keep the sections and only correct them. I recommend the text above. A correction has to be repeated at the next change of the release recipes, and it was missed at the last one. Go bullet by bullet when doing it, as the table was made by reading and not by a tool.

Effort: small.

## Relations

- Relates to: [Correct outdated statements in AGENTS.md, Cargo.toml and quality.just and write down where a module's tests live](01MAT2964ZDCT0BAJFHW981XSP-correct-outdated-statements-in-agents-md-cargo-toml-and-quality-just.md), the small repair that does not wait for this
