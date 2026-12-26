---
title: "Record the pictures a frame drew in one function"
kind: refactor
component: ui
impact: low
origin: review
tags: [cleanup, simplification, rendering]
---
# Record the pictures a frame drew in one function

After each frame of a gadget's view the launcher works out which pictures were drawn, asks for the missing ones and redraws when one was there already. It does this in two places with the same code and the same comment. This comes from the cleanup review of 2026-12-26. Two reviewers found it independently. It was read in the code and not tried.

## What is there now

`Launcher::view_frame` in `crates/torchsnap-app/src/windows/launcher/view.rs` and `inline_frame` in `results_panel.rs` both call `owner::image_requests`, `owner::drawn_by_path` and `owner::drawn_late`, store the drawn pictures, call `images.want(..)` and defer a redraw. Pictures in settings views, a parked todo, would be the third copy.

## Target shape

One method on `ContentImages` in `views/content_images.rs`, about like this:

```rust
/// Takes over what the frame drew, asks for what is missing and returns
/// whether the frame drew a picture as missing that is there already.
fn frame_drawn(&mut self, .., last_drawn: &mut HashMap<SharedString, ImageRequest>, ..) -> bool
```

A small `notify_after_draw(cx)` does the deferred redraw. `card_bounds_recorder` can use it too. This removes about 25 lines.

## What to watch out for

`view_frame` also redraws when the overflow changed, so it combines two answers into one redraw. That is why the method returns a `bool` and does not redraw itself.

## Tests and done

`content_images_tests.rs` and the tests under "Pictures across trees" in `view_session_tests.rs`. It is done when `drawn_late` has one caller outside the tests.

Effort: small.

## Relations

- Relates to: [Queue a view's picture decodes in the launcher instead of submitting all and retrying the refused ones](01M8MJX446KM1Q6S9Y1Q6HCPDY-queue-a-views-picture-decodes-in-the-launcher-instead-of-submitting-all.md). Do this one first, so that the queue is fed from one place.
- Relates to: [Load pictures and picture icons in a gadget settings view](01M8PKC8A115QPBX6HFQ58FYKC-load-pictures-and-picture-icons-in-a-gadget-settings-view.md), which needs the same function.
