# Launcher click-through on macOS

Date: 2026-12-08. Repository state: `main` at `d46b617c0`. GPUI rev
`2ef6b6b` (from `Cargo.toml:54`).

Goal: a press on the clear part of the launcher window (beside, below and
above the card) reaches the app below on the first click, and the launcher
still closes. macOS only. Other platforms keep today's behaviour and can
fill in the same contract later.

Everything here was read on Linux. Nothing ran on a Mac. Claims about how
AppKit or the window server behave at run time are marked **(unverified)**
and are on the screen check list at the end.

## Short answer

- Mechanism: switch the launcher window's `ignoresMouseEvents` on and off
  as the pointer leaves and enters the card (and the mascot). Two
  `NSEvent` monitors follow the pointer, a local one for moves this app
  gets and a global one for moves other apps get. Mouse monitors need no
  Accessibility permission (Apple restricts only key events) **(unverified
  on screen)**.
- Contract: one new `NativeWindow` method,
  `set_pointer_regions(window, &[ContentRect])`, with a no-op default. The
  app says where the window takes the pointer. Only the macOS file knows
  how. Linux and Windows inherit the no-op and keep the root's dismiss
  handler.
- Size: about 330 lines of production code and 400 lines of tests, in four
  commits after a throwaway spike on the Mac.

## 1. Why the click is swallowed today

The window is larger than the card on purpose. It holds the mascot
headroom (`CARD_TOP_OFFSET`, 181.9 pt), room for the tallest card, and a
64 pt shadow pad left, right and below (`mod.rs:106-113`,
`window_height` at `mod.rs:1533-1538`, ADR 0011). The frame stays fixed
while the window shows, because a resize would move the mascot and the
search row (`mod.rs:1498-1502`). So there is clear area on three sides of
the card at all times, and a tall strip below a short card.

How a press there travels:

1. The window is a GPUI `WindowKind::PopUp` (`launcher/window.rs:51`). GPUI
   builds it as an `NSPanel` with `NonactivatingPanel`
   (`gpui_macos/src/window.rs:1077-1079`) at pop-up level
   (`window.rs:1320-1329`).
2. With `WindowBackgroundAppearance::Transparent`
   (`launcher/window.rs:52`), GPUI sets `opaque = NO` and a background of
   black at alpha 0.0001, "to avoid broken shadow"
   (`gpui_macos/src/window.rs:1958-1973`). The Metal pass clears to alpha
   0 for a non-opaque window (`gpui_apple/src/metal_renderer.rs:710`).
3. Nothing in GPUI touches `ignoresMouseEvents` (no match for
   `ignoresMouseEvents` or `setIgnoresMouseEvents` in `gpui`,
   `gpui_macos` or `gpui_apple` at this rev).
4. The window server hands the press to the launcher window. A clear
   background does not change that. This was measured on 2026-11-16: with
   `setOpaque(false)` and `NSColor::clearColor()` set in `prepare_panel`,
   a probe window below the launcher got 0 clicks (todo
   `01M7J92MXXS7QWVFZ3NP23QS5P-let-a-click-beside-the-launcher-card-reach-the-app-below.md`).
   `prepare_panel` runs after GPUI set its own background: GPUI calls
   `set_background_appearance` in `Window::new` (`gpui/src/window.rs:1971`),
   and the registry's build closure, which calls `prepare_panel`
   (`registry.rs:266-271`), runs after `Window::new`
   (`gpui/src/app.rs:1781-1789`). So the measurement did test a truly
   clear background. Why the window server does not alpha-test this
   window is not known. A guess is that the content is a `CAMetalLayer`
   **(unverified)**. It does not matter for the design: the window takes
   every press inside its frame.
5. AppKit sends the press to the `GPUIView`. GPUI's own `hitTest:`
   override (`gpui_macos/src/window/native_views.rs:770-836`) only routes
   between GPUI and native subviews inside the window.
6. GPUI dispatches it. The card stops it (`mod.rs:1641-1642`). The
   mascot stops it on visible pixels and lets transparent ones go on
   (`launcher_mascot.rs:105-113`). That pass-through stays inside the
   window. Everything else reaches the root, whose handler dismisses
   (`mod.rs:1676-1682`).

So the launcher closes but the app below never sees the press.

## 2. Mechanisms compared

| Option | Behaviour | Verdict |
| --- | --- | --- |
| A. Clear background, let the window server alpha-test | Measured: does not pass the press (todo above). | Ruled out. |
| B. `hitTest:` override on the view | Decides which view in *this* window gets the press. Returning nil drops the press; it does not go to another process. GPUI already owns `hitTest:` on `GPUIView`. | Cannot work. |
| C. Shrink the window to the card | Needs a `setFrame` per card height change. AppKit keeps the bottom edge, and the Metal drawable resizes a frame late, so the card and mascot jump (the reason for `mod.rs:1498-1502`). Still swallows the side pads and the headroom beside the mascot, since the window must hold both. Amends ADR 0011. | Fixes only the strip below the card, at a visual cost. |
| D. Split into a card window and a mascot window | Two windows to place, fade, focus and expose to accessibility together. | Far too much for the gain. |
| E. Catch the press and post a copy (`CGEventPost`, event tap) | Posting or tapping events needs the Accessibility permission. | Rejected: a permission prompt for a cosmetic fix. |
| F. Private window-shape calls of CoreGraphics Services | Would give an input shape like X11's. Private API, undocumented, can break with any macOS release. Exact names not checked. | Rejected. |
| **G. Toggle `ignoresMouseEvents` from the pointer position** | Public API. The window ignores the pointer while it is outside the regions, so the window server hands presses, moves and scrolls to the window below. Keyboard focus is not affected **(unverified)**. Needs the pointer position while the window ignores it, see below. | **Recommended.** |

### Following the pointer for option G

While the window ignores mouse events it gets no moves, so the position
has to come from elsewhere.

- Local monitor (`addLocalMonitorForEventsMatchingMask`): sees the moves
  AppKit hands this app. While the window takes the pointer, its moves
  come here (GPUI adds a tracking area with `MouseMoved` and
  `ActiveAlways` to pop-ups, `gpui_macos/src/window.rs:1320-1321, 2802-2808`).
- Global monitor (`addGlobalMonitorForEventsMatchingMask`): sees copies of
  events sent to other apps. While the window ignores the pointer, the
  moves go to the app below and only this monitor sees them. Apple
  documents a permission requirement for key events only **(unverified
  that moves arrive over every target: desktop, Dock, menu bar, a full
  screen app)**.
- Fallback if the global monitor misses moves: a timer that reads
  `NSEvent::mouseLocation` at display rate while the window is tracked.
  Same contract, same file, about 20 lines changed.
- A tracking area does not help: it belongs to the window that ignores
  the events.

Both monitors are installed only while a window is tracked. A monitor
wakes the main thread on every mouse move system-wide, and the launcher is
closed on every hide (ADR 0002), so the monitors go with it.

## 3. What the app tells the platform

The regions, in window content coordinates (GPUI's: points, origin top
left):

- **The card**, measured every frame. `card_bounds_recorder` already
  records it in its prepaint (`mod.rs:1697-1726`, field at
  `mod.rs:426-430`). The card height follows the content per keystroke,
  so this is the right place: it sees the laid-out card every frame and
  costs nothing new.
- **The mascot**, as the box of its visible pixels. The placement
  (`mascot::place`) is fixed per show. The visible box is computed once
  when the mascot is prepared, with the same alpha threshold as
  `is_visible_at` (`MIN_VISIBLE_ALPHA`, `launcher_mascot.rs`). The plain
  image box would work too but keeps the transparent corners beside the
  figure swallowing presses. Decision for Jakob, see the end.
- **Nothing else today.** Every control the launcher draws lies on the
  card:
  - the host confirmation and a view's overlay take the card as their
    `ModalArea` (`confirm.rs:320`, `view_panel.rs:187`);
  - the footer's overflow list opens within the card
    (`mod.rs:1418`, `list_within`);
  - the mascot info overlay is a child of the card (`mod.rs:1650`);
  - gadget primitives have no select or popover
    (`torchsnap-ui/src/primitive/`).
  A tooltip can hang below the card (the footer message line,
  `hint_bar.rs:696`). It takes no clicks, so it needs no region.

Who owns it: the `Launcher` view. It holds the last regions it sent (an
`Rc<RefCell<Option<Vec<ContentRect>>>>`, like `card_bounds`). The recorder
compares each frame's regions with that and sends only on change. The
platform call runs in `cx.defer`, after the draw, like the deferred notify
the recorder already does. The handle comes from `handle_of(window)` in
the prepaint, and `present::call_native` exists for exactly this: a call
outside the update the handle came from (`present.rs:95-111`).

The macOS side owns the switching. On each `set_pointer_regions` call it
also re-checks the current pointer position, since the card can grow
under a resting pointer and no move would come.

Keeping this in sync later: a control that one day draws beyond the card
(a select in a gadget form without `within`) would let presses through. The
module doc of the launcher's region code says so. A later safeguard could
have popovers report their measured bounds to a per-window collector in
`torchsnap-ui`; not needed now.

## 4. Behaviour after the change

| Case | What happens |
| --- | --- |
| Left press on the clear area | Goes to the window below. The launcher closes through focus loss: GPUI reports `windowDidResignKey` (`gpui_macos/src/window.rs:468-473, 3491`) and the launcher's activation observer dismisses (`mod.rs:495-501`). This is the path that closes it today on a press outside its frame **(unverified for each target, S4)**. |
| Press on the card, its edge within the margin, or the mascot's box | Taken by the window as today. A press on the margin or on a transparent mascot pixel inside the box still reaches the root and dismisses. |
| Fast move onto the card and immediate press | The switch lags by however long the main thread takes to handle the move. A press inside that lag goes to the app below and closes the launcher. A margin around each region (first guess 12 pt) takes the window back early. Main thread stalls widen the window for this. **S5.** |
| Right or middle press on the clear area | Goes to the app below (context menu there). A right press may not make that window key, so the launcher might stay open **(unverified, S4)**. If it does, add a global mouse-down monitor that dismisses; about 30 lines, same file plus a sink. |
| Scroll over the clear area | Scrolls the app below. The launcher stays open, since scrolling takes no focus. Today the scroll goes nowhere. Decision for Jakob. |
| Drag starting on the clear area | The whole drag goes to the app below. The launcher closes on the press. |
| Drag starting on the card and ending outside | Moves are not switched during a drag (the monitors watch `MouseMoved`, which AppKit does not send while a button is held), so the drag stays with the launcher. A check on mouse-up puts the window right. |
| Hover and cursor | Over the clear area, the app below sets the cursor and shows its hover states. The move that leaves the card still reaches GPUI before the switch, so row hover clears. |
| Confirmation or view overlay open | Both cover only the card. A press on the clear area goes through and closes the launcher, which ends the confirmation. Today the same press dismisses through the root handler, so the outcome matches. |
| Fade-in and fade-out | Before the first regions arrive the window takes the pointer everywhere (today's behaviour). During the 100 ms fade-out the regions hold; the clear area passes, the fading card is occluded as today (`motion/window.rs:67-69`). |
| Several displays | Regions are window-local. The macOS side converts the global pointer position through the window, so the display and its scale do not matter. A pointer on another display is outside every region. **S10.** |
| Non-activating panel | `ignoresMouseEvents` is a plain `NSWindow` property. The app is never active, so the app below usually is already, and a press there only gives its window key status back **(unverified, S3, S4)**. A press on an inactive app's window activates it, with that app's first-click rules. |
| Keyboard | Unchanged while the window ignores the pointer **(unverified, S3)**. |
| Platforms without the feature | The default no-op leaves the window taking the pointer everywhere. The root's dismiss handler keeps working. |

## 5. The platform split

### API

In `torchsnap-platform/src/geometry.rs`, a rectangle in the other
coordinate system. `Rect` is AppKit's global one (y up), so it gets its own
type rather than a second meaning:

```rust
/// A rectangle in a window's content: points, origin at the content's top
/// left, y growing downwards. GPUI's window coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContentRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl ContentRect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self { x, y, width, height }
    }

    /// Half-open on the right and bottom, like `Rect::contains`.
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    pub fn grown(&self, margin: f64) -> Self {
        Self::new(
            self.x - margin,
            self.y - margin,
            self.width + 2.0 * margin,
            self.height + 2.0 * margin,
        )
    }
}
```

In `torchsnap-platform/src/lib.rs`, on `NativeWindow`, next to
`set_regular_activation` and the other defaulted methods:

```rust
    /// Limits where `window` takes the pointer to `regions`, in the
    /// window's content coordinates. Outside them a press, a move or a
    /// scroll reaches whatever lies below the window, another app's window
    /// included. The keyboard stays with the window. Each call replaces the
    /// regions of the call before, and an empty slice lets the pointer
    /// through everywhere. The regions hold until the window closes.
    ///
    /// Until the first call a window takes the pointer everywhere, and the
    /// default keeps it so, for platforms that cannot let it through.
    fn set_pointer_regions(
        &self,
        _window: RawWindowHandle,
        _regions: &[ContentRect],
    ) -> PlatformResult<()> {
        Ok(())
    }
```

The name says "pointer", not "input": the keyboard is not affected.
`Unsupported` inherits the default. A failed AppKit call is an error,
which `present::call_native` logs; the window then keeps taking the
pointer everywhere.

### Module structure

```
torchsnap-platform/src/
  geometry.rs                 + ContentRect
  pointer_regions.rs          new, cfg(any(test, target_os = "macos")):
                              the decision (margin, contains, y flip),
                              tested on every platform like hotkey_ledger
  macos/pointer_regions.rs    new: the tracker, monitors, switching
  macos/window.rs             + the trait method, delegating to the tracker
  fake/window.rs              + records the call
torchsnap-platform/tests/panel.rs   + checks on real AppKit

torchsnap-app/src/
  shell/present.rs            + set_pointer_regions wrapper (like place_panel)
  windows/launcher/pointer_regions.rs   new: regions from card and mascot,
                              send-on-change
  windows/launcher/mod.rs     recorder calls it; comments on the clear area
  shared/launcher_parts/launcher_mascot.rs  + visible_box(image)
  windows/launcher/mascot_lifecycle.rs      + PreparedMascot.visible
```

The app names only `ContentRect` and the trait method. Nothing in the app
mentions `ignoresMouseEvents`, monitors or margins. The architecture rule
that the app has no `objc2` dependency (`docs/development.md`, "Platform
services") is untouched.

### Other platforms later

- X11: `XShapeCombineRectangles` with `ShapeInput` sets an input shape
  from the same rectangles. The server routes presses natively; no
  tracking and no margin. The window id comes from the `Xlib` or `Xcb`
  raw handle.
- Wayland: `wl_surface.set_input_region` with a `wl_region` built from the
  rectangles, applied on the next commit. GPUI owns the commits, so this
  may need a hook in `gpui_linux`.
- Windows: no input shape for a composited window. It would switch
  `WS_EX_TRANSPARENT` from the pointer position the way macOS switches
  `ignoresMouseEvents`, and could reuse the shared decision module.
  (`WM_NCHITTEST` with `HTTRANSPARENT` only passes to windows of the same
  thread, so not to other apps.)

## 6. Prototype sketch

Not compiled. The macOS part cannot build on Linux, and the objc2 calls
are written from the `objc2-app-kit` 0.3.2 bindings in the cargo registry
(`NSEvent.rs:1164-1188`, `NSWindow.rs:2131-2136`), not tried.
`objc2-app-kit` already resolves with its `block2` feature in
`Cargo.lock`; `block2` is a direct macOS dependency of the platform crate.

### Shared decision, `torchsnap-platform/src/pointer_regions.rs`

```rust
//! Whether a window takes the pointer at a point, for a platform that
//! switches the whole window between taking and ignoring the pointer as it
//! moves (macOS). Apart from the AppKit code so its tests run everywhere.

use crate::ContentRect;

/// How far beyond its regions a window already takes the pointer. The
/// switch follows a move only once the main thread has handled it, and a
/// press inside that lag would land on the app below. TODO: tune on
/// screen; 12 points is a first guess.
pub(crate) const SWITCH_MARGIN: f64 = 12.0;

pub(crate) fn takes_pointer(regions: &[ContentRect], (x, y): (f64, f64)) -> bool {
    regions
        .iter()
        .any(|region| region.grown(SWITCH_MARGIN).contains(x, y))
}

/// A point in AppKit window coordinates (origin bottom left, y up) in
/// content coordinates for content `height` points high, the way GPUI's
/// `convert_mouse_position` reads a mouse event.
pub(crate) fn content_point((x, y): (f64, f64), height: f64) -> (f64, f64) {
    (x, height - y)
}
```

### macOS, `torchsnap-platform/src/macos/pointer_regions.rs`

```rust
//! Pointer regions on macOS. The window server gives a press to the
//! topmost window whose frame holds the pointer, whatever the window draws
//! there: a clear background does not let it through. AppKit has no input
//! shape either, so a tracked window is switched as a whole. It ignores
//! mouse events while the pointer is outside its regions and takes them
//! again once the pointer is inside.
//!
//! Two monitors follow the pointer. While the window takes the pointer,
//! its moves come to this app and the local monitor sees them. While it
//! ignores the pointer they go to the app below and only the global
//! monitor sees them. Monitoring mouse events needs no Accessibility
//! permission.

use std::cell::RefCell;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSWindow};

use crate::pointer_regions::{content_point, takes_pointer};
use crate::{ContentRect, PlatformError, PlatformResult};

struct Tracked {
    window: Weak<NSWindow>,
    regions: Vec<ContentRect>,
}

/// Both monitors, removed together when dropped.
struct Monitors {
    local: Retained<AnyObject>,
    global: Retained<AnyObject>,
}

impl Drop for Monitors {
    fn drop(&mut self) {
        // SAFETY: both came from NSEvent's add…Monitor calls.
        unsafe {
            NSEvent::removeMonitor(&self.local);
            NSEvent::removeMonitor(&self.global);
        }
    }
}

#[derive(Default)]
struct Tracker {
    windows: Vec<Tracked>,
    /// Present while a window is tracked: a monitor wakes the main thread
    /// on every mouse move anywhere on the system.
    monitors: Option<Monitors>,
}

thread_local! {
    /// AppKit calls the monitors on the main thread, which is also the one
    /// thread that tracks windows.
    static TRACKER: RefCell<Tracker> = RefCell::default();
}

/// Tracks `window` with `regions`, replacing what it was tracked with.
pub(super) fn track(window: &Retained<NSWindow>, regions: &[ContentRect]) -> PlatformResult<()> {
    TRACKER.with_borrow_mut(|tracker| {
        if tracker.monitors.is_none() {
            // Without monitors a window switched off could never switch
            // back on, so it keeps the pointer everywhere instead.
            let Some(monitors) = install_monitors() else {
                window.setIgnoresMouseEvents(false);
                return Err(PlatformError::failed(
                    "NativeWindow::set_pointer_regions",
                    "AppKit refused an event monitor",
                ));
            };
            tracker.monitors = Some(monitors);
        }
        tracker
            .windows
            .retain(|tracked| tracked.window.load().is_some_and(|known| known != *window));
        tracker.windows.push(Tracked {
            window: Weak::from_retained(window),
            regions: regions.to_vec(),
        });
        Ok(())
    })?;
    // The card can grow under a resting pointer, and no move will come.
    follow_pointer();
    Ok(())
}

/// Switches every tracked window to match where the pointer is now, and
/// forgets the windows that are gone.
fn follow_pointer() {
    let location = NSEvent::mouseLocation();
    TRACKER.with(|cell| {
        // A panic in an AppKit callback aborts, so a borrow that is
        // already held skips this move instead.
        let Ok(mut tracker) = cell.try_borrow_mut() else {
            return;
        };
        tracker.windows.retain(|tracked| {
            let Some(window) = tracked.window.load() else {
                return false;
            };
            let in_window = window.convertPointFromScreen(location);
            let height = window
                .contentView()
                .map_or(0.0, |view| view.frame().size.height);
            let point = content_point((in_window.x, in_window.y), height);
            let takes = takes_pointer(&tracked.regions, point);
            if window.ignoresMouseEvents() == takes {
                window.setIgnoresMouseEvents(!takes);
            }
            true
        });
        // GPUI closes and releases the window on removal, which empties
        // the weak reference; the first move after that drops the monitors.
        if tracker.windows.is_empty() {
            tracker.monitors = None;
        }
    });
}

fn install_monitors() -> Option<Monitors> {
    let global = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
        NSEventMask::MouseMoved,
        &RcBlock::new(|_: NonNull<NSEvent>| follow_pointer()),
    );
    // The release of a drag that started on the card counts too: AppKit
    // sends no moves while a button is held, so the window could otherwise
    // stay switched on over the clear area until the next move.
    let local_mask = NSEventMask::MouseMoved
        | NSEventMask::LeftMouseUp
        | NSEventMask::RightMouseUp
        | NSEventMask::OtherMouseUp;
    // SAFETY: the block hands back the event it was given.
    let local = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(
            local_mask,
            &RcBlock::new(|event: NonNull<NSEvent>| {
                follow_pointer();
                event.as_ptr()
            }),
        )
    };
    match (local, global) {
        (Some(local), Some(global)) => Some(Monitors { local, global }),
        (local, global) => {
            for monitor in local.iter().chain(global.iter()) {
                // SAFETY: the monitor came from an add…Monitor call above.
                unsafe { NSEvent::removeMonitor(monitor) };
            }
            None
        }
    }
}
```

Open points in this sketch, all for the spike:

- Dropping `Monitors` inside a monitor's own handler removes the monitor
  that is running. Common in one-shot monitor code, not checked here. The
  alternative is an `NSWindowWillCloseNotification` observer per tracked
  window (the pattern of `macos/appearance.rs`, about 20 lines more),
  which removes the monitors outside any handler.
- The content height: with `FullSizeContentView` the content view fills
  the frame. Check the y flip against a real press (S10).

And in `macos/window.rs`:

```rust
    fn set_pointer_regions(
        &self,
        window: RawWindowHandle,
        regions: &[ContentRect],
    ) -> PlatformResult<()> {
        let window = ns_window(window, "NativeWindow::set_pointer_regions")?;
        pointer_regions::track(&window, regions)
    }
```

The fake, in `fake/window.rs`:

```rust
    fn set_pointer_regions(
        &self,
        _window: RawWindowHandle,
        regions: &[ContentRect],
    ) -> PlatformResult<()> {
        self.record("NativeWindow::set_pointer_regions", format!("{regions:?}"))
    }
```

### App wrapper, `shell/present.rs`

```rust
/// Limits where a panel takes the pointer. Returns whether the platform
/// accepted it; after a refusal the panel takes the pointer everywhere.
pub fn set_pointer_regions(
    platform: &MainThreadPlatform,
    handle: RawWindowHandle,
    regions: &[ContentRect],
) -> bool {
    call_native(platform, handle, |platform, handle| {
        platform.window.set_pointer_regions(handle, regions)
    })
}
```

### Launcher, `windows/launcher/pointer_regions.rs`

```rust
//! Where the launcher window takes the pointer: the card and the visible
//! part of the mascot. The rest of the window is clear. A press there
//! reaches the app below where the platform can let it through, and the
//! root's dismiss handler where it cannot.
//!
//! Every control the launcher draws lies on the card: the confirmation and
//! a view's overlay cover the card (`ModalArea`), and the footer's list
//! opens within it. A control drawn beyond the card needs a region of its
//! own, or a press on it goes to the app below.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, Bounds, Pixels, Window};
use torchsnap_platform::{ContentRect, MainThreadPlatform};

use crate::shell::present;

/// The regions for the card at `card` and the mascot's visible pixels at
/// `mascot`, both in window coordinates.
pub(super) fn regions(card: Bounds<Pixels>, mascot: Option<Bounds<Pixels>>) -> Vec<ContentRect> {
    std::iter::once(card)
        .chain(mascot)
        .map(|bounds| {
            ContentRect::new(
                f64::from(f32::from(bounds.origin.x)),
                f64::from(f32::from(bounds.origin.y)),
                f64::from(f32::from(bounds.size.width)),
                f64::from(f32::from(bounds.size.height)),
            )
        })
        .collect()
}

/// The regions last sent for the window. The card is measured every
/// frame, and most frames leave it where it was.
#[derive(Clone, Default)]
pub(super) struct SentRegions(Rc<RefCell<Option<Vec<ContentRect>>>>);

impl SentRegions {
    /// Sends `wanted` when it differs from what was sent last. Runs while
    /// the frame is laid out, so the platform call waits until the draw is
    /// over. A refused call is not repeated each frame: the platform logs
    /// it once and the window keeps the pointer everywhere.
    pub(super) fn follow(&self, wanted: Vec<ContentRect>, window: &Window, cx: &mut App) {
        if self.0.borrow().as_ref() == Some(&wanted) {
            return;
        }
        let Some(platform) = MainThreadPlatform::current() else {
            return;
        };
        let Some(handle) = platform.window.handle_of(window) else {
            return;
        };
        *self.0.borrow_mut() = Some(wanted.clone());
        cx.defer(move |_| {
            present::set_pointer_regions(&platform, handle, &wanted);
        });
    }
}
```

The call site, in `card_bounds_recorder` (`mod.rs:1703`). `mascot_box` is
the mascot's visible box relative to the card's corner, computed in
`render` from `mascot_placement` and `PreparedMascot::visible`:

```rust
        let sent = self.sent_regions.clone();
        canvas(
            move |bounds, window, cx| {
                let moved = recorded.replace(Some(bounds)) != Some(bounds);
                let mascot = mascot_box.map(|relative| relative + bounds.origin);
                sent.follow(pointer_regions::regions(bounds, mascot), window, cx);
                // ... the existing deferred notify stays as it is
            },
            |_, (), _, _| {},
        )
```

The root's comment (`mod.rs:1681`) changes to say what still reaches it:

```rust
            // A press on the clear area around the card dismisses. Where the
            // platform lets that area through (`pointer_regions`), only the
            // card's edge and the mascot's box still send one here.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.defer(session::dismiss));
```

`window_height`'s doc (`mod.rs:1533-1535`, "a click there dismisses")
gets the same correction.

## 7. Tests

Project rule: the fake gets no tests of its own for recording a call
(`docs/development.md`, "Platform services").

### Platform crate, every platform

- `geometry_tests.rs`: `ContentRect::contains` is half-open on right and
  bottom; `grown` grows every side; a zero margin keeps the rectangle.
- `pointer_regions_tests.rs`: a point inside a region, inside the margin,
  just outside the margin, in the second of two regions; no regions
  never take the pointer; `content_point` flips y and keeps x.

### `tests/panel.rs`, real AppKit, no window shown

- `set_pointer_regions` joins `assert_every_handle_method_fails`, so a
  non-AppKit handle and a view without a window are refused.
- A borderless window framed around the current cursor (from
  `MacWindow::cursor`, as `cursor_lies_on_a_screen` does), never ordered
  in. With the cursor at content point (100, 300) of a 400 by 400 window:
  - a region over the bottom half: `ignoresMouseEvents` is false;
  - a region over the top half: true (this also checks the y flip);
  - a region whose edge lies 6 pt from the cursor: false (margin);
  - an empty slice: true;
  - `assert_offscreen` after every call.
  A mouse move during the check could flip a result. The regions sit at
  least 100 pt from the cursor except the margin case. The cursor check
  above already depends on the cursor not leaving the screen.
- Not covered: the monitors themselves and their removal. They need real
  input. Screen checks S2 and S13.

### App, with the fake

New tests next to the launcher's (`windows/launcher/tests.rs` style,
`open_launcher` helper at `tests.rs:2521-2552`):

- After the first frame the fake recorded
  `NativeWindow::set_pointer_regions` with the card's rect and the
  mascot's visible box.
- Typing a query that changes the card height sends one new call with
  the new card rect. A redraw that changes nothing sends none (count the
  calls).
- With mascots switched off, the call holds the card only.
- Opening a gadget view (the card takes the frame's height,
  `mod.rs:1638-1640`) sends the full card.
- With `Fake::fail("NativeWindow::set_pointer_regions")` the launcher
  opens, types and dismisses as before, and the call is not repeated each
  frame.
- The existing dismiss-on-clear-area behaviour still holds without a
  platform (the default no-op path).
- `launcher_mascot_tests.rs`: `visible_box` of an empty frame is `None`;
  of a single opaque pixel is that pixel; pixels under
  `MIN_VISIBLE_ALPHA` do not count; a figure touching the edges gives the
  whole frame.

## 8. Size

Production lines, comments included, rough:

| File | Lines |
| --- | --- |
| platform `geometry.rs` (`ContentRect`) | 30 |
| platform `pointer_regions.rs` (shared decision) | 30 |
| platform `macos/pointer_regions.rs` | 120 to 150 |
| platform `lib.rs`, `macos/window.rs`, `macos/mod.rs`, `fake/window.rs` | 35 |
| app `windows/launcher/pointer_regions.rs` | 60 |
| app `mod.rs` call site, field, comments | 15 |
| app `shell/present.rs` | 10 |
| app `launcher_mascot.rs` `visible_box`, `mascot_lifecycle.rs` | 30 |
| **Production total** | **about 330 to 360** |

Tests:

| File | Lines |
| --- | --- |
| platform `geometry_tests.rs`, `pointer_regions_tests.rs` | 80 |
| platform `tests/panel.rs` | 80 to 100 |
| app launcher region tests | 150 to 200 |
| app `launcher_mascot_tests.rs`, `mascot_lifecycle_tests.rs` | 50 |
| **Test total** | **about 360 to 430** |

Plus an ADR (about 40 lines), a `CHANGELOG.md` line under `Changed`, and
removing todo `01M7J92MXXS7QWVFZ3NP23QS5P` with its references.

The size sits mostly in one macOS file. The contract itself is one method
and one small type.

## 9. Commit order

0. **Spike on the Mac, not committed.** A hard-coded card rect in
   `prepare_panel`, the two monitors and the switch: about 40 lines. It
   answers S2 to S5 before any test is written. If the global monitor
   misses moves, the spike swaps in the timer.
1. `Add a rectangle in window content coordinates and the pointer region
   decision`: `ContentRect`, shared `pointer_regions.rs`, their tests.
2. `Let a window take the pointer only in given regions`: the trait
   method with its default, the fake, the macOS tracker, the `panel.rs`
   checks. The app does not call it yet, so behaviour is unchanged.
3. `Find the box of the launcher mascot's visible pixels`: `visible_box`,
   `PreparedMascot::visible`, tests. Skip if Jakob picks the plain image
   box.
4. `Let a click beside the launcher card reach the app below`: the
   launcher region code, the call site, the `present` wrapper, the tests,
   the comment fixes, `CHANGELOG.md`, the todo removed, and the ADR
   (amends ADR 0011, which describes the window's clear area, linked both
   ways).

Each commit builds and passes `just fullcycle` on its own (to be run; not
run for this plan).

## 10. Risks

1. **Pointer coverage of the global monitor.** If moves over some targets
   (desktop, Dock, menu bar, a full-screen Space) do not reach it, the
   window stays switched off while the pointer crosses back onto the card,
   and the first press on the card goes through. Fallback: the timer.
2. **Fast move and press.** A press within the switch lag lands on the
   app below and closes the launcher. The margin covers normal hand
   speed; a stalled main thread (a slow gadget view render) does not.
   This failure is worse than today's (a lost press on a row instead of
   an extra click), so S5 needs care.
3. **Closing after a pass-through** depends on the window below taking
   key status. A right press, a press on the menu bar, or a press on a
   panel that refuses key may leave the launcher open. Fix if seen: a
   global mouse-down monitor that dismisses.
4. **Controls beyond the card** in the future would let presses through.
   Documented in the module doc; a collector is the later fix.
5. **GPUI upgrades.** Nothing in GPUI sets `ignoresMouseEvents` today. A
   future GPUI that does, or that adds its own monitors, would conflict.
   The `panel.rs` checks would not notice; S1 would.
6. **Scroll and hover pass through too.** That is consistent but new:
   the app below scrolls and shows its hover states under the launcher.
7. **Accessibility.** VoiceOver's mouse-follow mode hit-tests by
   position; over the clear area it now finds the app below. Over the
   card nothing changes **(unverified)**.

## 11. Screen checks for the Mac

Run with a signed bundle on a fresh profile (hardened runtime, so a
permission prompt would show), TextEdit or a Finder window under the
launcher.

- S1. A left press below a short card, beside the card, and in the
  headroom beside the mascot reaches the window below on the first press.
  The launcher closes.
- S2. The global monitor gets moves over: another app's window, the
  desktop, the Dock, the menu bar, a full-screen app's Space. No
  Accessibility prompt appears.
- S3. With the pointer resting on the clear area (window ignoring),
  typing, arrows, Return and Escape still work in the launcher.
- S4. After a pass-through press the launcher closes, for: the active
  app's window, a background app's window, the desktop, the Dock, the
  menu bar; with left, right and middle buttons. Scroll alone: note
  whether it stays open.
- S5. Move fast from the clear area onto a row and press at once: the row
  runs. Repeat while a heavy gadget view loads. Tune `SWITCH_MARGIN`.
- S6. Row hover clears when the pointer leaves the card. The cursor over
  the clear area is the app below's (an I-beam over TextEdit).
- S7. A text selection drag from the search field out into the clear area
  keeps selecting and ends cleanly. A drag that starts on the clear area
  selects text in TextEdit.
- S8. Mascot: a double press on the figure opens the info. A press on a
  transparent pixel inside the visible box dismisses. A press outside the
  box passes through.
- S9. With the host confirmation and with a gadget view's overlay open:
  presses inside the card reach the dialog; a press on the clear area
  passes and the launcher closes.
- S10. Two displays with different scales, the launcher on the secondary
  one: the switch follows the card edges exactly (checks the y flip and
  the conversion).
- S11. A press on the clear area during the fade-out passes through.
- S12. The footer's overflow list and the message tooltip near the card's
  bottom: the list stays clickable.
- S13. After the launcher hides, moving the mouse costs no CPU in
  Torchsnap (the monitors are gone). A debug log line on install and
  removal makes this visible.
- S14. Opened by hotkey with the pointer resting where the card appears:
  the first press on the card works without a move.
- S15. Typing grows the card under a resting pointer just below it: a
  press there hits the card.
- S16. VoiceOver: the card stays reachable; note what mouse-follow does
  over the clear area.
- S17. Switching Spaces or Mission Control while the launcher shows:
  nothing sticks in the ignoring state.

## 12. Decisions for Jakob

1. Mascot region: the box of its visible pixels (commit 3, about 80
   lines with tests) or the plain image box (no commit 3; the corners
   beside the figure keep dismissing without passing).
2. Scroll over the clear area: let it scroll the app below (falls out of
   the mechanism) or not. Keeping it would need the window to take the
   pointer, which defeats the feature, so the real choice is accept or
   drop the feature.
3. Pointer source: monitors first with the timer as fallback (this
   plan), or the timer from the start (no unknowns about monitor
   coverage, a wake-up per frame while the launcher shows).
4. Whether a right or middle press on the clear area should close the
   launcher if S4 shows it does not.
