---
title: "Run the screenshot tests in the normal test run and drop the visual-tests features"
kind: chore
component: project
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, ci, performance]
---
# Run the screenshot tests in the normal test run and drop the visual-tests features

The screenshot tests of `torchsnap-ui` and `torchsnap-app` sit behind a `visual-tests` cargo feature each, so `just fullcycle` and CI never run them and a full check needs a second build of the app's test executable plus six extra cargo calls. The feature turns on nothing the tests of both crates do not already have. On 2026-11-29 a theme change altered 19 window references without any gate noticing. Compiling the tests always and running them with the others removes the feature, the second build and the blind spot.

## Finding

- `crates/torchsnap-app/Cargo.toml`: `visual-tests = ["test-support"]`, and the crate's dev-dependencies already turn on its own `test-support`, `gpui/test-support` and `gpui_platform/test-support`. `crates/torchsnap-ui/Cargo.toml` is the same, with `required-features = ["visual-tests"]` on the `visual` test target. So the feature is a pure switch for `#[cfg(feature = "visual-tests")] mod screenshots;` in five windows and one test-support module. Both manifests say why: "A feature of their own keeps them out of `cargo test --workspace`".
- `just test-visual` (`just/rewrite.just`) is in no aggregate recipe. `docs/development.md` ("Visual tests") gives the reason "needs a Mac with Metal", and the recipe's comment "stays out of `fullcycle` until the references held on a second machine". Both have been overtaken: the references now exist per platform (`tests/references/` and `tests/references/linux/`, 262 and 139 Linux PNGs), and the Linux lead runs the suites headless on every full gate.
- What the split costs in a full check (`tools/checks/lead-full.sh` of the Linux logbook, gate log `20261129T200459-ar-lead.log`):
  - nextest runs `torchsnap-app` without the feature (2286 tests). Then `cargo test -p torchsnap-app --features visual-tests --lib windows::<window>::screenshots` runs five times against a second test executable of the same crate that holds all 2354 tests and filters out about 2320 of them each time. The app's test executable is the largest link of the workspace and is produced twice.
  - `-p torchsnap-app` resolves the features of one package, which `docs/development.md` ("Lints") itself measures as building much of the dependency graph again (60 s there for clippy).
  - `check-workspace` and `lint-workspace-clippy` carry `--features torchsnap-app/visual-tests,torchsnap-ui/visual-tests`, and the paragraph that explains it.
- Rules that exist only for the feature: the architecture test `modules::every_screenshot_module_of_the_app_sits_behind_the_visual_tests_feature` (0.65 s, it parses every file of the app) with its helper `ungated_screenshot_modules`, and the `--skip a_changed_rendering --skip the_tolerance` in `test-visual-update`.
- The lead's script comment records the price of the gap: "The other windows' screenshots, which no gate ran until 2026-11-29, when a theme change altered 19 of their references unnoticed."

Run time of the suites, same log: ui stories 47.9 s (about 30 s of it the render-twice test of todo `01M8MJD9KGPAWGRG58ZWX49AKK`), launcher 14.9 s, settings 6.3 s, welcome 1.7 s, console 1.3 s, update 0.9 s. All with `--test-threads=1`, and each scene holds a process-wide lock anyway.

## Why it is worth less than it costs

The feature serves a developer or CI machine that cannot render. On macOS every machine that builds the app has Metal. On Linux the harness needs one font file under `/usr/local/share/torchsnap-test-fonts/` and panics with a clear message without it. So the case "cannot render" is a missing font on Linux, and it already ends in an error that says what to install. Against that: about 25 s of tests are kept out of the gate that is supposed to catch a changed pixel, and every full check pays a second link of the biggest executable.

## Proposal

Remove both `visual-tests` features and the `required-features` line. The `screenshots` modules become plain `#[cfg(test)]` modules, and `tests/visual/` a normal test target. `just test-workspace` then runs them. Under nextest each test is a process, so the scenes of different tests no longer share the lock; if a machine cannot take several headless renderers at once, a nextest test group with one thread for `test(screenshots) | binary(visual)` restores the order.

With that go: the feature flags in `check-workspace` and `lint-workspace-clippy`, the architecture rule and its helper, `just test-visual` (the update recipe stays, by test filter), the six visual steps in the lead's script, and the feature paragraphs in `docs/development.md` and the two crate READMEs.

A smaller variant keeps the split but marks the tests `#[ignore = "visual"]` instead of gating them by feature: one executable, and `--run-ignored` selects them. It removes the second build but not the blind spot.

What would be lost: `cargo test --workspace` on a Linux machine without the emoji font fails in about 100 tests instead of passing. `just doctor` could check the font. CI on GitHub's macOS runner has to render with Metal; whether its virtual GPU gives the same pixels is open (todo `01M7MPMVC996MQC4XAK63K65WZ` plans that job, and `01M7MPP9AJ3SEHZ2WE4M3T4RNR` the one-step tolerance that a second machine needs).

## Effort and risk

Small in code: two manifests, six `mod` lines, three recipes, one architecture test, docs. The risk is CI: the first run on the GitHub runner decides whether the references hold there. Until then the test group could be excluded in CI by a nextest profile, which is still one build.

## To assess

- Does Jakob want the pixels in `fullcycle`, at about 25 s after the render-twice test is gone?
- Do the references hold on the GitHub macOS runner with the one-step tolerance? If not, a nextest profile for CI leaves them out there and local runs keep them.
- Can several headless renderers run side by side on the Mac (the lock's comment names a CoreGraphics first-glyph effect between threads of one process, not between processes)?

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small in code; the CI question stays open as the todo says.
- Holds for every repository fact; the timings come from the logbook. Both reviewers agree; Opus's additions (a nextest test group with a small `max-threads` instead of `--test-threads=1`, splitting the story test per group) are the right shape. The `window-screenshot` feature is separate and stays.
- Order: 01M8MJD9KG first (removes 30 s), then this, then 01M8MK5VFP. Touches CLAUDE.md-listed gates only indirectly (`just test` then runs the pixels).

## Relations

- Relates to: [Drop the visual test that renders every story twice](01M8MJD9KGPAWGRG58ZWX49AKK-drop-the-visual-test-that-renders-every-story-twice.md)

Found by Fable in the review of 2026-11-29 (tests).

## Also found by Opus

I reached the same finding independently and agree with the proposal. Three additions.

- **The second build is measured, and it is larger than one link.** In the full gate of 2026-11-29 21:42 (`logs/20261129T214206-image-key-full.log` in the Linux logbook), the workspace test build took 4 min 03 s (line 105). The first app visual step, `cargo test -p torchsnap-app --features visual-tests --lib windows::launcher::screenshots`, then compiled 15 crates again, `torchsnap-gadget-ui` through `torchsnap-core` and `torchsnap-app` (lines 10446 to 10460), in 2 min 35 s. So after a change low in the host stack, the `-p` feature resolution costs two and a half minutes on top of the 25 s the app's screenshots run. The ui visual step needed no rebuild in that run, so the cost depends on where the change lands.
- **The serial order comes from memory, not from correctness.** The Linux logbook (`journal.md`, 2026-11-28 10:52) records why the story runs went to `--test-threads=1`: `every_story_matches_its_references` alone peaks at 2.9 GB, and three story tests rendering every story in one process went past the 8 GB scope. The lock is a macOS CoreGraphics workaround inside one process. Under nextest each app screenshot test is one scene in one process, so the 66 app tests could run four at a time; a test group with a small `max-threads` bounds the memory instead of `--test-threads=1` for the whole executable.
- **The story suite needs splitting to gain from nextest.** `every_story_matches_its_references` is one test that loops over 131 stories in both appearances (about 18 s once the render-twice test of `01M8MJD9KGPAWGRG58ZWX49AKK` is gone). In the nextest run it would be the longest single test by far, and the tail of the run waits for it. One test per story group (22 modules under `tests/visual/stories/`), or per story with a `harness = false` target, lets nextest spread it and also keeps the peak memory per process small, if the 2.9 GB grows with the number of scenes rendered in one process. Whether it does is unmeasured: each `capture` builds and drops its own `HeadlessAppContext` and renderer, so a growth would point at something the renderer keeps per process. The collected failure report across all stories would then come from nextest's summary instead of one panic message.

What I would weigh against it: under nextest, a story test per group starts the process, the text system and the emoji font once per group instead of once per run. That is about 22 process starts against today's one, small next to 18 s of rendering.

Found by Opus in the review of 2026-11-29 (tests).
