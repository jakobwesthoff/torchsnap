---
title: "A closed settings window often keeps its Metal layer and its graphics memory"
kind: bug
component: ui
status: needs-discussion
origin: review
tags: [memory, rendering, macos]
---
# A closed settings window often keeps its Metal layer and its graphics memory

After the settings window closes on macOS, the app keeps its `CAMetalLayer` with 60 to 111 MB of IOSurfaces in a third to a half of the closes. Left alone it stays for at least 10 minutes, and a second stuck window adds to it. Opening the settings again frees it in most cases. The cause is a bug in how GPUI presents a frame, found on 2027-01-01 on a Mac (Apple M4 Pro, macOS 27.0.1) with GPUI 0.3.0. A change of a few lines in GPUI removed it in every measured close. What is open is how that change gets into Torchsnap.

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

In `MetalRenderer::draw`, replace `presentDrawable` by a scheduled handler that does the same and then commits the thread's transaction:

```rust
let drawable = drawable.clone();
let block = RcBlock::new(move |_: NonNull<ProtocolObject<dyn MTLCommandBuffer>>| {
    drawable.present();
    CATransaction::flush();
});
// SAFETY: Metal copies the block.
unsafe { command_buffer.addScheduledHandler(RcBlock::as_ptr(&block)) };
command_buffer.commit();
```

The measured version called `+[CATransaction flush]` through `msg_send!`. GPUI's `main` branch had the same `presentDrawable` call on 2027-01-01, now in `crates/gpui_renderer_metal/src/metal_renderer.rs`. A search of the issue tracker of `https://github.com/zed-industries/gpui` for `CAMetalLayer`, `CATransaction` and `presentDrawable` found no report of this.

## Ways to get it into Torchsnap

- Report it to GPUI with a pull request and take the release that has it. ADR 0033 also allows taking GPUI's `main` through `[patch.crates-io]` once the fix is merged there.
  GPUI's contribution rules ask for a test with a fix, and for a person who answers the reviewers in their own words.
- Carry a patched copy of `gpui_platform_apple` until then. It works as a path dependency, which is how the series above were built. ADR 0033 does not provide for a copy of our own, so this needs an ADR.
- Flush the worker threads from Torchsnap after a close. It was clean in 16 closes, but it hopes that the right thread picks up one of the tasks.

## Not explained

- The update window (0 of 12 stuck) and a bare GPUI window of the same size (0 of 8) are clean. The update window presents 1 or 2 frames through Metal and the last one on the main thread, the settings window 11 or 12 through Metal. Whether that is the reason was not tested.
- The launcher was clean in 8 of 8 closes in December, although it presents through Metal too. Its layer is transparent. It was not measured with the probe.
- Only this Mac and this macOS version were measured.

## Relations

- Relates to: [Draw the launcher with two Metal drawables instead of three](01M95CHXJVD083AGD9HVN8T1AS-draw-the-launcher-with-two-metal-drawables-instead-of-three.md)
