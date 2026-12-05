---
title: "Show the changes of the betas in the notes of the stable release that follows them"
kind: improvement
component: project
status: needs-discussion
horizon: next
origin: request
tags: [tooling, ux]
---
# Show the changes of the betas in the notes of the stable release that follows them

Since 0.17.0-beta.3 (2026-12-05) the CHANGELOG gives every beta its own dated section, and the next release gets only what changed after it. Everything since 0.16.0 sits under `## [0.17.0-beta.3]`, so the 0.17.0 section will hold only the changes after the beta. A user who updates from 0.16 to 0.17.0 would then see almost nothing of what 0.17.0 brings: on GitHub, and in the app's update window.

Jakob, 2026-12-05: putting the changes under the beta is right ("am Ende ist es genauso und die nächsten releases kriegen dann ihre jeweiligen änderungen"), but the notes of the full release may need to include the beta notes. Round 205: file this todo.

## How the notes are made today

- `tools/release-feed` writes `release.json`: `notes` is the release's own CHANGELOG section; `releases` lists every dated section with notes, but leaves out pre-releases (`if not is_prerelease(v)`, a version with a `-`).
- `just release-publish` puts `notes` (plus the installation link and the DMG checksum) into the GitHub release.
- The app's update window (`crates/torchsnap-updates/src/release_notes.rs`, `notes_between`) shows the `releases` entries newer than the installed version and not newer than the offered one, newest first, and cuts each entry at `MAX_NOTES_BYTES` (32 KiB). The beta.3 section is about 106 KB, so it would be cut in the window too.

## Open questions

- For a stable release, which notes: its own section plus every pre-release section since the previous stable release, or one merged section?
- Should `releases` in the feed list pre-releases at all (a 0.16 user would then see "0.17.0" and "0.17.0-beta.3" entries), or should `release-feed` fold them into the stable entry?
- What the update window does with notes as long as 0.17.0's (over 100 KB): raise the cut, or show a summary with a link to the full notes.
- GitHub's release body takes at most 125,000 characters.
