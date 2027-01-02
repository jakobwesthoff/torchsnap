---
title: "A closed settings window often keeps its Metal layer and its graphics memory"
kind: bug
component: ui
status: needs-discussion
origin: review
tags: [memory, rendering, macos]
---
# A closed settings window often keeps its Metal layer and its graphics memory

After the settings window closes on macOS, the app keeps its `CAMetalLayer` with 60 to 111 MB of IOSurfaces in a third to a half of the closes. Left alone it stays for at least 10 minutes, and a second stuck window adds to it. Opening the settings again frees it in most cases. The cause is a bug in how GPUI presents a frame, found on 2027-01-01 on a Mac (Apple M4 Pro, macOS 27.0.1) with GPUI 0.3.0. A change of a few lines in GPUI removed it in every measured close. Nothing is sent to GPUI and nothing is changed in Torchsnap until Jakob has gone through all of it, see "Decisions".

## Cause

GPUI presents a normal frame with `command_buffer.presentDrawable(drawable)` (`gpui_platform_apple` 0.3.0, `src/metal_renderer.rs:506`). Metal then calls `-[CAMetalDrawable present]` on one of its own dispatch worker threads once the GPU has the frame.

That call marks the layer as changed (`layer_private_present_impl`, `CA::Layer::set_commit_needed`), and Core Animation opens an implicit transaction for it on the worker thread (`CA::Transaction::ensure_implicit`). Such a transaction is committed by the run loop of its thread. A dispatch worker has no run loop, so nothing commits the transaction, and it keeps the layer.

The transaction ends only with its thread. macOS ends an idle dispatch worker after about 5 seconds, and `CA::Transaction::release_thread` then commits and frees the layer. A worker that gets new work before that lives on, and the layer with it.

## How it was established

Measured with a probe object attached to the layer (`objc_setAssociatedObject`), which writes the thread and the stack when the layer is freed. A close counts as stuck when the IOSurface total of `footprint -f bytes -p <pid>` is above 0 after 12 s. The window was open for 4 s each time.

| Build | Stuck |
|---|---|
| unchanged | 9 of 18 |
| no AppKit window animation (`NSWindowAnimationBehavior::None`) | 7 of 16 |
| 16 busy worker threads 8 s after the close, without a flush | 1 of 8 |
| the same threads, each calling `CATransaction.flush()` | 0 of 16 |
| every frame presented on the main thread (`commit`, `waitUntilScheduled`, `present`) | 0 of 20 |
| presented on the worker, followed by `CATransaction.flush()` there | 0 of 20 |

- In the unchanged build, every clean close freed its layer on a worker thread that was ending, in `_pthread_tsd_cleanup` and `CA::Transaction::release_thread`, about 5 s after the close. With either way of presenting from the last two rows, the main thread frees the layer within 0.02 s of the close.
- `CA_ASSERT_MAIN_THREAD_TRANSACTIONS=1` aborts the app in the call path described under "Cause".
- On the main thread, the commit and the present of a frame took 0.01 ms (median) unchanged and with the flush on the worker, and 0.14 ms (median, up to 3.1 ms) when the main thread presents.
- An earlier series on the same day without the probe had 12 of 32 closes stuck.

## Fix

`MetalRenderer::draw` presents from a scheduled handler, the same moment at which `presentDrawable` does it, and then commits the transaction of that thread:

```rust
let present = RcBlock::new(
    move |_: ptr::NonNull<ProtocolObject<dyn MTLCommandBuffer>>| {
        drawable.present();
        CATransaction::flush();
    },
);
unsafe {
    command_buffer.addScheduledHandler(RcBlock::as_ptr(&present));
}
command_buffer.commit();
```

One place in one file changes, plus the feature `CATransaction` of `objc2-quartz-core` in the crate's `Cargo.toml`. The public API stays as it is. Two versions are attached:

- [gpui_platform_apple-0.3.0.patch](_assets/01M965Z8C9DBWMFZ3NVVR0F3T8-a-closed-settings-window-often-keeps-its-metal-layer-and-its-graphics/gpui_platform_apple-0.3.0.patch) for the published crate Torchsnap uses. Apply it in the crate's folder with `git apply`.
- [gpui-main-e7aeb804.patch](_assets/01M965Z8C9DBWMFZ3NVVR0F3T8-a-closed-settings-window-often-keeps-its-metal-layer-and-its-graphics/gpui-main-e7aeb804.patch) for GPUI's `main` at `e7aeb804` (2027-01-01), where the renderer is now the crate `gpui_renderer_metal`. It contains the release note GPUI asks for.

Both type-check for macOS, and clippy is clean on the one for `main`. Neither has run yet: the measured build did the same through `msg_send!` and an environment variable. GPUI's `main` also fetches its drawables on another thread by now (`drawable_request.rs` in `gpui_platform_macos`), and nothing was measured there.

## Ways to get it into Torchsnap

GPUI had not fixed this on 2027-01-01. A search of its issue tracker for `CAMetalLayer`, `CATransaction` and `presentDrawable` found no report. Between GPUI 0.2.2 and 0.3.0 lay almost 14 months, so waiting for a release can take long.

- **Report it with a pull request and wait.** Once the fix is merged, ADR 0033 allows taking GPUI's `main` through `[patch.crates-io]`, for all GPUI crates together.
- **Use a fork until then.** A public fork of GPUI has a branch with the published 0.3.0 plus this fix, and the root `Cargo.toml` names its commit in `[patch.crates-io]`. That costs one line here. It needs an ADR, as ADR 0033 provides only for fixes that GPUI's `main` has. This was the recommendation on 2027-01-01, together with the report.
- **Keep a copy of the crate in this repository.** It works, as the measured builds did it that way, but adds about 7000 lines of foreign code.
- **Apply a patch file at build time.** Cargo cannot do it ([rust-lang/cargo#4648](https://github.com/rust-lang/cargo/issues/4648)), so a tool such as `patch-crate` would have to run before every build, in the CI and for everybody who builds Torchsnap.
- **Work around it in Torchsnap.** Tasks that flush the worker threads after a close left nothing behind in 16 closes. Torchsnap cannot choose which threads get them, so a stuck layer stays possible.

## GPUI's rules for contributions

Read on 2027-01-01 in `CONTRIBUTING.md`, `AGENTS.md`, the pull request template and `release_notes/README.md` of `https://github.com/zed-industries/gpui`.

On AI and agents:

- AI may help with the code, but GPUI expects a person who understands the work. It typically does not merge "LLM-generated work the author doesn't understand".
- An agent may work on the code, write the description, open the pull request and push fixes until the CI passes.
- An agent may not hold the conversation. Jakob answers the reviewers in person, and no review comment goes into an agent to post its answer back. GPUI may close a pull request without notice when its discussion appears to come from an agent.
- A quote from a chat with an AI goes into a quote block, is disclosed as such and gets a comment of one's own. The rules name no general duty to disclose help with the code.

On every contribution:

- Bug fixes are welcome, above all with confirmed steps to reproduce. Changes to the public API need a discussion first, which this fix does not touch.
- Changes that are not trivial need a test. For a bug, the test comes first and has to fail without the fix. Tests must not sleep or assert durations.
- The author builds GPUI, runs an example that exercises the change and tests by hand before opening the pull request. It is about one thing.
- A bug fix with an observable effect adds a file under `release_notes/fixed/`. `./script/release-notes check` validates it.
- The title names the crate first, such as `gpui_renderer_metal: ...`. The template has the sections Summary, Testing and Self-review.
- The contributor signs the license agreement at `https://zed.dev/cla`.

## Prepared pull request

[pull-request.md](_assets/01M965Z8C9DBWMFZ3NVVR0F3T8-a-closed-settings-window-often-keeps-its-metal-layer-and-its-graphics/pull-request.md) holds a title and a description in GPUI's template. Places in angle brackets are open.

Missing before it could be sent:

1. An example in GPUI itself that shows the fault. A bare GPUI window did not (0 of 8), so the window probably has to present more frames, such as with an animation. That is a guess.
2. A regression test. One idea: a case in `crates/gpui_platform_macos/tests/native/` that keeps a weak reference to the layer, closes the window and checks that the layer goes without waiting for a thread to end. Not tried.
3. A run of the patched `main` on a Mac, with the measurement repeated, and a look at resizing and scrolling. iOS uses the same renderer and was not tested.

## Measuring again

[layer-probe.patch](_assets/01M965Z8C9DBWMFZ3NVVR0F3T8-a-closed-settings-window-often-keeps-its-metal-layer-and-its-graphics/layer-probe.patch) adds the probe to `gpui_platform_apple` 0.3.0. With `TS_PROBE=1` it writes the time, the thread and the stack to stderr when a layer is freed. [measure-closes.py](_assets/01M965Z8C9DBWMFZ3NVVR0F3T8-a-closed-settings-window-often-keeps-its-metal-layer-and-its-graphics/measure-closes.py) opens and closes the window, reads `footprint` and counts the stuck closes. It was put together from the scripts of the measurement and has not run in this form.

To build with a patched crate, copy it from Cargo's registry into the checkout, apply the patches, and add `gpui_platform_apple = { path = "<folder>" }` under `[patch.crates-io]` in the root `Cargo.toml`. Exclude the folder from the workspace.

Load on the machine hides the fault, so nothing else may run meanwhile. The rate swings between instances, so use at least 16 closes per variant.

## Not explained

- The update window (0 of 12 stuck) and a bare GPUI window of the same size (0 of 8) are clean. The update window presents 1 or 2 frames through Metal and the last one on the main thread, the settings window 11 or 12 through Metal. Whether that is the reason was not tested.
- The launcher was clean in 8 of 8 closes in December, although it presents through Metal too. Its layer is transparent. It was not measured with the probe.
- Only this Mac and this macOS version were measured.

## Decisions

- 2027-01-01, Jakob: no pull request to GPUI for now. Jakob first wants to look at the cause, the code, the change and the wording in person and at leisure, as an agent found and wrote all of it. A project like GPUI gets no pull request before that.
- 2027-01-01, Jakob: we go through this todo together later. On that basis we decide whether to open a pull request and how the fix gets into Torchsnap.

## Relations

- Relates to: [Draw the launcher with two Metal drawables instead of three](01M95CHXJVD083AGD9HVN8T1AS-draw-the-launcher-with-two-metal-drawables-instead-of-three.md)
