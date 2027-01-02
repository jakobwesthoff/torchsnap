# Draft of the pull request to zed-industries/gpui

Not sent. The todo says what has to happen before. Everything in angle brackets is still open.

**Title**

```
gpui_renderer_metal: Release a closed window's layer right away
```

**Description**, in GPUI's template:

```markdown
## Summary

On macOS a closed window can keep its `CAMetalLayer` and all of its IOSurfaces alive, in my case 60 to 111 MB per window. I noticed it with the settings window of my app, where about half of the closes left the memory behind, for at least 10 minutes.

`MetalRenderer::draw` hands the frame to `presentDrawable`, so Metal presents it from one of its dispatch workers. Presenting marks the layer as changed, and Core Animation opens an implicit transaction for that on the worker. Nothing commits it there, as a dispatch worker has no run loop. The transaction keeps the layer until the thread exits. That takes about 5 seconds if the thread stays idle, and much longer if it keeps getting work.

This presents the drawable from a scheduled handler, which is when `presentDrawable` does it too, and commits the transaction on the same thread. The main thread does not wait for anything.

I measured opening and closing the window on an M4 Pro with macOS 27.0.1 and GPUI 0.3.0, and looked at the IOSurface memory 12 seconds after each close:

| | memory still there |
| --- | --- |
| before | 9 of 18 closes |
| after | 0 of 20 closes |

With the change the layer is gone within 20 ms of the close. Starting the app with `CA_ASSERT_MAIN_THREAD_TRANSACTIONS=1` shows where the transaction begins:

    CA::Transaction::ensure_implicit
    CA::Layer::set_commit_needed
    layer_private_present_impl
    -[CAMetalDrawable present]
    -[_MTLCommandBuffer presentDrawable:options:]_block_invoke
    -[_MTLCommandBuffer didScheduleWithStartTime:endTime:error:]

Not every window is affected. A window that only drew a few frames was always released, and I don't know exactly why.

## Testing

<Steps with a GPUI example, once there is one that shows the problem. Check the memory with `footprint -p <pid>` and look at the IOSurface line.>

- Tested on: <macOS version and machine, with this branch>
- Not tested on: iOS, which shares the renderer <unless it was tested>
- Automated tests run: <commands>
- Not covered by a test: <what is left>
- Failures that also occur on an unmodified `main`, if any: <none, or which>

## Self-review

- [ ] I've reviewed my diff for quality, security, reliability, and performance.
- [ ] Tests cover the new or changed behavior.
- [ ] I've added a [release note fragment](https://github.com/zed-industries/gpui/blob/main/release_notes/README.md), or none is needed.
- [ ] The fragment includes migration steps for nontrivial upgrades, or none are needed.
```
