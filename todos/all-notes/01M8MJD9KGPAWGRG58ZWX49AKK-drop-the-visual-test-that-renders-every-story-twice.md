---
title: "Drop the visual test that renders every story twice"
kind: refactor
component: ui
status: needs-discussion
origin: review
tags: [gpui-rewrite, review-finding, review-2026-11-29, testing, performance]
---
# Drop the visual test that renders every story twice

The story suite of `torchsnap-ui` renders each of its 131 stories four more times than the reference comparison needs, to prove that two renderings are equal. The comparison with the tracked references is pixel-exact, so it already fails on a story that renders differently from run to run. The extra test is about two thirds of the suite's 48 seconds.

## Finding

`crates/torchsnap-ui/tests/visual/main.rs`:

- `every_story_matches_its_references` (line 22) renders every story in light and dark, 262 renderings, and compares each with its PNG under `Tolerance::EXACT`.
- `rendering_twice_gives_the_same_pixels` (line 58) renders every story in both appearances twice, 524 renderings, and compares each pair. Its comment calls it "the other acceptance check: a reference is only worth tracking when a rerun cannot differ from it".
- `harness::tests::a_story_without_tab_stops_renders_the_same_twice` (`harness_tests.rs` line 45) does the same for one button story.

Every rendering builds a `HeadlessAppContext`, a text system and a headless renderer of its own and holds `CAPTURE_LOCK` (`crates/torchsnap-ui/src/test_support/screenshot.rs`, `capture`), so the renderings run one after another whatever the thread count.

Measured: the whole `visual` test target took 47.86 s for 28 tests in the gate run of 2026-11-29 20:04 (`logs/20261129T200459-ar-lead.log` in the Linux logbook). `cargo test` prints no time per test. By the count of renderings (about 790 in the target, 524 of them here) the test is roughly 30 s of it.

## Why it is worth less than it costs

The case it serves is a story with an animation, a clock or another source of change between two frames. The reference comparison catches the same story: its pixels differ from the tracked PNG as soon as the change shows, and with `EXACT` no tolerance hides it. Both checks take one sample, so the second render has no better chance of landing on a different frame than the first has of differing from the reference. A clock that moves once a minute passes both renders of the twice-test within the same second and still fails the reference tomorrow, so the test does not even cover the slow kind.

What the test adds is the wording of the failure ("differs between two renderings" instead of a changed reference). The window screenshots of `torchsnap-app` (66 tests in `windows/*/screenshots.rs`) have no such test and nobody missed it.

## Proposal

Remove `rendering_twice_gives_the_same_pixels` and `a_story_without_tab_stops_renders_the_same_twice`. `every_story_matches_its_references` keeps the protection. If the diagnosis matters, keep one render pair for a single story that is known to be still, which is what the harness test already is, and drop the loop over all stories.

Alternative: keep the test but run it only under `TORCHSNAP_UPDATE_REFERENCES`, where a reference is about to be recorded and a flaky story would otherwise be stored unnoticed. That keeps the check at the one moment the comparison cannot do its job, and the gate run loses the 30 s.

What breaks: nothing in product code. `docs/development.md` ("Visual tests") names the acceptance checks and needs the sentence changed.

## Effort and risk

Small. Check that the suite's time falls as expected (one run of `just test-visual`), and that a story with a planted frame counter still fails `every_story_matches_its_references`.

## To assess

- Is the clearer failure message worth 30 s of every visual gate run?
- Does the update-only variant appeal more than removal? It is the only place where the comparison is blind.
- Has the test ever failed for a real story? The git history of `tests/references/` and the logbook would show it.

Found by Fable in the review of 2026-11-29 (tests).

## Lead's pre-assessment (2026-11-30)

- Verdict: do. Effort: small.
- Holds. One claim is off: `docs/development.md` does not mention the twice-render check, so only the test's comment changes.
- Of the two variants I prefer removal; the update-only variant is worth it only if a flaky story was ever stored unnoticed, which nobody has seen. Do with 01M8MJPHWK.
