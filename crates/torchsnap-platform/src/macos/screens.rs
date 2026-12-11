// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The screens, their work areas and the cursor position, as AppKit
//! reports them on the main thread.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSEvent, NSScreen};
use objc2_foundation::{NSNumber, NSRect, ns_string};

use crate::{Rect, Screen, Screens};

pub struct MacScreens {
    mtm: MainThreadMarker,
}

impl MacScreens {
    pub fn new(mtm: MainThreadMarker) -> Self {
        Self { mtm }
    }
}

fn to_rect(rect: NSRect) -> Rect {
    Rect::new(
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    )
}

/// The CoreGraphics display id of `screen`, which AppKit keeps in the
/// device description under `NSScreenNumber`. 0 when AppKit omits it.
fn display_id(screen: &NSScreen) -> u32 {
    screen
        .deviceDescription()
        .objectForKey(ns_string!("NSScreenNumber"))
        .and_then(|value| value.downcast::<NSNumber>().ok())
        .map_or(0, |number| number.unsignedIntValue())
}

impl Screens for MacScreens {
    fn screens(&self) -> Vec<Screen> {
        NSScreen::screens(self.mtm)
            .into_iter()
            .map(|screen| Screen {
                frame: to_rect(screen.frame()),
                work_area: to_rect(screen.visibleFrame()),
                scale: screen.backingScaleFactor(),
                display_id: display_id(&screen),
            })
            .collect()
    }

    fn cursor(&self) -> (f64, f64) {
        let location = NSEvent::mouseLocation();
        (location.x, location.y)
    }

    fn main_screen_scale(&self) -> f64 {
        NSScreen::mainScreen(self.mtm).map_or(2.0, |screen| screen.backingScaleFactor())
    }
}
