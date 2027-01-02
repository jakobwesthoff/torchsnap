// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What another program does in the open launcher over the control channel
//! in place of the user.
//!
//! An error holds only the reason. The adapter of the control channel puts
//! what was asked for in front of it.

use gpui::{
    AnyWindowHandle, App, Context, KeyUpEvent, Keystroke, Modifiers, PlatformInput, Window,
    WindowHandle,
};
use torchsnap_control::handler::ControlError;
use torchsnap_control::host::EntryTarget;
use torchsnap_ui::released::ignore_released;

use super::lifecycle;
use super::{Launcher, Stop};

/// Why a request about something in the launcher is refused.
const NOT_OPEN: &str = "the launcher is not open";
const NOT_LISTED: &str = "it is not in the launcher";

fn refused(reason: impl Into<String>) -> ControlError {
    ControlError::InvalidState {
        message: reason.into(),
    }
}

fn open_launcher(cx: &App) -> Result<WindowHandle<Launcher>, ControlError> {
    lifecycle::launcher_window(cx).ok_or_else(|| refused(NOT_OPEN))
}

// =========================================================
// Pressing a key
// =========================================================

/// The keystroke `chord` names, such as `cmd-enter`. `None` when its key has
/// no name GPUI knows: GPUI takes any word for a key and types an unknown
/// one as text.
fn keystroke(chord: &str) -> Option<Keystroke> {
    let keystroke = torchsnap_ui::keys::parse_keystroke(chord).ok()?;
    let alone = Keystroke {
        modifiers: Modifiers::none(),
        key: keystroke.key.clone(),
        key_char: None,
    };
    let typed = alone.with_simulated_ime().key_char;
    let known = !keystroke.key.is_empty() && typed.is_none_or(|typed| typed.chars().count() == 1);
    known.then_some(keystroke)
}

/// Presses and releases `chord` in the launcher, which takes it as a press
/// of the user. It returns before the launcher has acted on the key, which
/// happens before the main thread takes the next request.
pub fn press_key(chord: &str, cx: &mut App) -> Result<(), ControlError> {
    let keystroke = keystroke(chord).ok_or_else(|| refused("no key has this name"))?;
    // The listeners of a key update the launcher, so the press goes through
    // the window alone and holds no borrow of its view.
    let window = AnyWindowHandle::from(open_launcher(cx)?);
    ignore_released(window.update(cx, |_, window, cx| {
        // A question that has just opened gets its focus in a call deferred
        // by the first frame that draws it. Drawing here and deferring the
        // press behind that call lets the key reach the question.
        window.draw(cx).clear(cx);
        window.defer(cx, move |window, cx| {
            window.dispatch_keystroke(keystroke.clone(), cx);
            // GPUI clicks a focused button when Return or Space comes up.
            window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        });
    }));
    Ok(())
}

// =========================================================
// Selecting an entry
// =========================================================

/// Runs `act` on the open launcher while it shows results, which a view in
/// their place hides.
fn with_results<T>(
    act: impl FnOnce(&mut Launcher, &mut Window, &mut Context<Launcher>) -> Result<T, ControlError>,
    cx: &mut App,
) -> Result<T, ControlError> {
    open_launcher(cx)?
        .update(cx, |launcher, window, cx| {
            if launcher.view.is_some() {
                return Err(refused("a gadget's view is open"));
            }
            act(launcher, window, cx)
        })
        .unwrap_or_else(|_| Err(refused(NOT_OPEN)))
}

/// Selects `target`, which counts as a move of the user: an inline view that
/// arrives later does not take the selection.
pub fn select(target: &EntryTarget, cx: &mut App) -> Result<(), ControlError> {
    with_results(|launcher, _, cx| launcher.select_target(target, cx), cx)
}

impl Launcher {
    fn select_target(
        &mut self,
        target: &EntryTarget,
        cx: &mut Context<Self>,
    ) -> Result<(), ControlError> {
        // The question is about the selected entry, as the user sees it.
        if self.confirm.is_some() {
            return Err(refused("a question waits for its answer"));
        }
        match target {
            EntryTarget::Row(entry) => {
                let at = self
                    .results
                    .position(&entry.gadget, &entry.item)
                    .ok_or_else(|| refused(NOT_LISTED))?;
                self.stop = Stop::Row;
                self.list.select(at, self.results.len());
            }
            EntryTarget::Inline { owner, key } => {
                self.live_inline()
                    .filter(|view| view.owner == *owner && view.key == *key)
                    .ok_or_else(|| refused(NOT_LISTED))?;
                self.stop = Stop::Inline;
            }
        }
        lifecycle::interaction(cx).bump();
        self.user_moved_selection();
        self.remembered_row = None;
        cx.notify();
        Ok(())
    }
}

#[cfg(test)]
#[path = "remote_tests.rs"]
mod tests;
