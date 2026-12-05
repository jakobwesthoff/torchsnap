# Architecture review, step gallery: shrink the gallery to a render harness

Commit under review: 758b2672 (detached worktree `torchsnap-rw-archreview`). Read only. Nothing built or run.

## 1. Summary

- The gallery serves one consumer: `tests/visual.rs`. It renders all 134 stories in light and dark and compares 268 PNGs. The example window is a second, separate consumer. No other code uses it, and torchsnap-app does not.
- Every story is needed by the visual tests. No gallery file is dead.
- Recommendation: delete the example and the `Gallery` window, move the story files and the visual harness out of `src/` into `crates/torchsnap-ui/tests/visual/`, and keep the PNG references byte-identical. The product crate loses about 2 000 lines of `src`. The repository loses only about 165 lines, since the stories still exist as test code.
- Kit: a render harness needs `capture`, the PNG compare and a scene registry. Kit's scenes need their own registry, because gpui-pre types differ from our Zed `gpui`. Side-by-side views should come from a script that joins two PNGs, not from one window.
- Effort: deleting the window alone is S. The full move is M, mostly visibility fixes and proving the references do not change.

## 2. Inventory

Line counts are production lines from the fact pack (`archreview-gallery-facts.md`). Story counts come from `Story::new(` lines (134 in total, 2 references each).

| item | verdict | effort | evidence | note |
|---|---|---|---|---|
| `gallery/mod.rs` Story type, `DEFAULT_SIZE`, `sample_text`, `SOURCES`, `stories()` (about 100 lines) | move | S | `mod.rs:72-146`; used by `tests/visual.rs:22,30,56,72` | This is the harness contract. It moves with the stories. |
| `gallery/mod.rs` `Gallery` struct and `Render` impl (about 45 lines) | delete | S | `mod.rs:159-220`; used only by `examples/gallery.rs:25` and the window tests | The window the maintainer calls unusable. |
| `gallery/mod.rs` `first_duplicate` (about 10 lines) | delete | S | `mod.rs:150-157`; used by `mod.rs` and `markdown.rs:65` tests only | `test_support/visual.rs:134` `duplicate_stem` already checks the same thing in `check_stories`. |
| `gallery/mod.rs` registry tests (about 60 lines) | move | S | `mod.rs:238-254, 255-287` | Go with the harness. |
| `gallery/mod.rs` window tests (about 45 lines) | delete | S | `mod.rs:304-327` | They test `Gallery`. The capture test covers a story's drawn size. |
| `gallery/base_controls.rs` (281) | move | S | 40 stories: Badge, Button, Checkbox, Switch, Tag, Key cap, and 8 more groups | Visual tests only. |
| `gallery/layout.rs` (286) | move | S | 19 stories: Banner, Card, Row, Sidebar, Window chrome, Split pane, and 4 more | Visual tests only. Uses `crate::layout::*`. |
| `gallery/list.rs` (183) | move | S | 14 stories: List row, Hint bar, Item grid, Search row, and 3 more | Visual tests only. |
| `gallery/text_field.rs` (165) | move | S | 9 stories, including `keyboard focus` with `focus_tab(1)` | Visual tests only. |
| `gallery/select.rs` (112) | move | S | 7 stories; `select.rs:137-141` test opens `Gallery` | Rewrite the one window test on the harness. |
| `gallery/shared_states.rs` (132) | move | S | 3 stories: Shared states | Visual tests only. |
| `gallery/scroll.rs` (82) | move | S | 5 stories: Scroll view, Virtual list, Code view | Visual tests only. |
| `gallery/shortcut_recorder.rs` (95) | move | S | 5 stories; `:31 sample_text()` used by `controls/shortcut_recorder.rs:533` | The controls test cannot import from tests. Copy the sample into it (about 15 lines). Window tests at `:156-164` use `Gallery`: rewrite or delete. |
| `gallery/modal.rs` (60) | move | S | 3 stories: Modal; test at `:85-87` opens `Gallery` | Rewrite the window test. |
| `gallery/containers.rs` (45) | move | S | 6 stories: Disclosure, Drop zone, Tooltip | Visual tests only. |
| `gallery/list_states.rs` (52) | move | S | 5 stories: Empty state, List row, Section header | Visual tests only. |
| `gallery/slider.rs` (52) | move | S | 6 stories: Slider | Visual tests only. |
| `gallery/columns.rs` (53) | move | S | 2 stories: Column header | Visual tests only. |
| `gallery/theme.rs` (66) | move | S | 2 stories: Theme | Visual tests only. |
| `gallery/markdown.rs` (40) | move | S | 4 stories: MarkdownView; test `:65` uses `first_duplicate` | Point the test at `duplicate_stem`. |
| `gallery/loading.rs` (38) | move | S | 4 stories: Loading | Visual tests only. |
| `examples/gallery.rs` (30) | delete | S | `:25` builds `Gallery`; `Cargo.toml` has no `[[example]]` entry | Only consumer of the window. |
| `test_support/visual.rs` (299; about 120 before its tests) | move | S | `tests/visual.rs:12-14` imports `render_story`, `check_stories`, `APPEARANCES`; `:24` imports `gallery::Story` | Only `tests/visual.rs` uses it. Moving it removes harness code from the `test-support` public API. |
| `tests/visual.rs` (75) | keep | S | the four visual tests | Stays. Its imports change to the new module. |
| `test_support/screenshot.rs` (515) | keep | - | `capture`, `Scene`, `compare_to_reference` | Used by the app crate too (`--lib screenshots`). Not gallery code. |
| `controls/shortcut_recorder.rs:533` test import | move (copy) | S | `controls/testing` is `pub(crate)` (`controls/mod.rs:31`) | The test stays in `src`, so it gets its own copy of the sample. |
| `crates/torchsnap-app/tests/architecture.rs:804` `"src/gallery/"` | delete | S | the product-word rule scans `src` only (`:838`) | Once the stories leave `src`, the exemption has no target. Keep `src/test_support/`. |
| `docs/development.md:23, 65, 400-410` | move | S | the gallery section, and the exemption list | Update the text: the stories live in `tests/visual/`. |
| `docs/adr/0098-...md:18, 37, 48` | keep | - | Historical, "gallery behind a feature when a second consumer exists" | Records the earlier choice. Amend by a new ADR if the stories move to `tests/`. |

Totals. Stories move with their scenes. Removed: example 30 lines, `Gallery` and `first_duplicate` about 55 production lines, and the window tests about 90 test lines (rough count from the `Gallery` uses, not measured). Added: about 15 lines (the copied sample). Net repository change: about 165 lines removed. `src/` of `torchsnap-ui` shrinks by about 2 000 lines (1 888 gallery lines plus about 120 of `visual.rs`).

## 3. Answers

### Q1. Who uses the gallery today

- `tests/visual.rs` uses all of it. Four tests: `every_story_matches_its_references` (`:22`), `a_planted_colour_change_fails` (`:30`, uses the "Theme / palette" story), `rendering_twice_gives_the_same_pixels` (`:56`), `no_reference_is_left_without_a_story` (`:72`).
- `examples/gallery.rs` uses `gallery::stories()` and `Gallery` (`:10, :25`). It is the only code that opens a window.
- Three unit-test modules open `Gallery` in a window: `select.rs:137-141`, `modal.rs:83-87`, `shortcut_recorder.rs:130-164`. They check selectors inside a story.
- `controls/shortcut_recorder.rs:533` borrows `sample_text` from the gallery in a test. This is the only production module that names the gallery.
- No file under `torchsnap-app/src` uses it.
- `just test-visual` (`just/rewrite.just:116-118`) runs the gallery visual tests and the app's `screenshots` lib tests. The app tests use `test_support::screenshot` and do not touch the gallery. The app scenes are not in the gallery.

Per file:

- Visual tests (all stories): every `gallery/*.rs` story module (16 files, 134 stories).
- Example only: `Gallery` struct and `Render` (`mod.rs:159-220`) and `examples/gallery.rs`.
- Unused: none. Every story has a reference, and `stale_references` (`visual.rs:117`) fails on references without stories.

### Q2. What a render harness needs

Minimum for the visual tests:

1. `capture(Scene)` and `compare_to_reference` with `Tolerance::EXACT`, `reference_names` and `screenshots_dir` (`screenshot.rs:62-300`). Kept as is.
2. A scene type: `Story { group, name, size, tab_stops, render }` with `focus_tab` and `sized` (`mod.rs:54-117`), and the `StoryWindow` that adds padding and the surface colour (`visual.rs:37-56`).
3. A registry: a list of story slices, one flat `stories()`, and a duplicate check (`duplicate_stem`).
4. Reference naming and the stale check (`visual.rs:105-130`).
5. The theme comes from `capture` (`screenshot.rs:122` calls `theme::set_appearance`). The harness does not need `Theme::sync` or any window.

Not needed by the visual tests: `Gallery` (the window, appearance observer and page layout), `examples/gallery.rs`, and the window-based unit tests.

For Kit later (kit report section 6, render tests 1 to 6):

- The Kit side renders through `HeadlessAppContext`, the same API `capture` uses (kit report section 2). So the capture code is reusable in principle.
- The Kit side cannot share a `Story` type with ours. The kit report names the gpui-pre crates as separate crates from our Zed `gpui` (kit report section 2, table). A `Story` holds `fn(&mut Window, &mut App) -> AnyElement`, so the types of the two trees do not mix in one registry. Whether both trees link into one test binary was not checked.
- Suggested shape: a separate test target for Kit scenes, with its own registry and references under a prefix such as `kit-`. Both sides write PNGs with the same naming. A small script joins a Kit PNG and an our-side PNG into one image for side-by-side review. This script needs no window and no gpui.
- A window showing both sides at once would need both trees in one app. This is the biggest cost, and it is the reason to avoid it.

### Q3. Proposal

1. Delete `examples/gallery.rs`, `Gallery` and its window tests, and `first_duplicate`. No other code depends on them. Gate: `just test-visual` unchanged.
2. Move `src/gallery/` to `crates/torchsnap-ui/tests/visual/` (one module per file, plus `mod.rs` with `Story`, `SOURCES`, `sample_text`). Rewrite `crate::` to `torchsnap_ui::`. Fix visibility where the compiler complains. Gate: every reference PNG unchanged (`git status` shows no change in `tests/references/`).
3. Move `test_support/visual.rs` into the same test module (it is its own harness). Keep `test_support::screenshot` where it is.
4. Rewrite the three window-based unit tests as rendering checks through the harness, or drop them when their story is covered by `tests/visual.rs`. Copy `sample_text` into `controls/shortcut_recorder.rs` tests.
5. Remove `"src/gallery/"` from `UI_WORD_EXEMPT` (`architecture.rs:804`). Update `docs/development.md` lines 23, 65 and 400-410. Amend ADR 0098 with a new ADR.
6. Later, for Kit: a separate test target and a script for side-by-side images (see Q2). Not part of this step.

Effort: step 1 S. Steps 2 to 5 M: the move is mechanical, but the visibility and the proof that the references are unchanged need a full `just test-visual` run on macOS. Step 6 belongs to the Kit spike.

### Example window: keep or drop

Drop. The window is the only thing the maintainer tried, and it is unusable. Reading the code did not find the cause of the missing scroll: the root is `window_root` (`theme/mod.rs:226`, `size_full`) with `overflow_y_scroll` (`mod.rs:188`). Not diagnosed. If Jakob still wants a live look at the stories, the cheapest option is a contact sheet written from the references by a script (S), not a window.

## 4. Open questions for Jakob

1. Drop the example window? Recommendation: yes. The references are the review surface, and a contact sheet covers a quick look. Reason: the window is unusable, and it is the only code that needs `Gallery`.
2. Move the stories and the visual harness out of `src/` into `tests/visual/`? Recommendation: yes. Reason: nothing in `src` needs them, and the move removes the `src/gallery/` exemption from the product-word rule. The cost is that `src/test_support` loses its visual module, which only the tests used.
3. Keep Kit scenes in a separate test target, or put both trees in one binary for side-by-side windows? Recommendation: separate target and a script. Reason: the two gpui trees are different crates, and one binary with both is an untested cost. Decide after the Kit spike builds.

## 5. Not checked

- Nothing built, run or tested. Visibility of each `crate::` import in the story files is read from the import lines only. One `pub(crate)` item would block a move to `tests/`.
- The cause of the non-scrolling window. Not reproduced.
- Whether `gpui-pre` and `gpui` link into one test binary (Q2). Not built.
- Line counts for removed test code are rough, from the `Gallery` uses. The fact pack counts production lines only.
- Whether the story files have any `pub(crate)` dependency. Checked by a grep of imports only.
- The `controls/shortcut_recorder.rs` test: whether its copy of `sample_text` needs more than the 15 lines estimated.
- I did not read the story bodies in full. The verdicts rest on the counts, imports and the test code.
